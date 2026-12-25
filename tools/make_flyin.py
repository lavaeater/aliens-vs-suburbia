#!/usr/bin/env python3
"""Bake the GIS intro scenery and flight path. Run from repo root with numpy and Pillow.
See docs/intro.md for the two public GeoTIFFs. No network or logins at runtime.
"""

import io
import json
import math
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
import zlib

import numpy as np
from PIL import Image, ImageDraw

from make_birches import write_glb

WORLD = Path("assets/campaigns/gis/world")
# Match the 236-square Salem import (map-01.osm.ron), including the half-tile
# difference between the map frame and the padded world.
CENTRE = 118.5
SCALE = math.radians(6371008.8) / 3
LAT, LON = 59.199295, 17.753444
EAST = SCALE * math.cos(math.radians(LAT))
C, S = math.cos(math.radians(-0.5)), math.sin(math.radians(-0.5))
WEST, NORTH, WIDTH, HEIGHT = -2223.5, -1007.5, 3072, 1536
STEP = 8
PIXEL = 0.75


def project(lon, lat):
    e, n = (lon - LON) * EAST, (lat - LAT) * SCALE
    return CENTRE + C * e - S * n, CENTRE - S * e - C * n


def degrees(x, z):
    e, n = x - CENTRE, CENTRE - z
    return LON + (C * e + S * n) / EAST, LAT + (C * n - S * e) / SCALE


def cover_crop(filename):
    """Read only the required deflated blocks of the 36,000-square ESA map."""
    with Image.open(filename) as im, open(filename, "rb") as src:
        tags = im.tag_v2
        assert im.size == (36000, 36000) and tags[33922][3:5] == (15, 60)
        assert tags[259] == 8 and tags[317] == 1 and tags[322] == tags[323] == 1024

        def block(i, j):
            idx = j * 36 + i
            src.seek(tags[324][idx])
            raw = zlib.decompress(src.read(tags[325][idx]))
            return np.frombuffer(raw, np.uint8).reshape(1024, 1024)

        return np.block([[block(i, j) for i in range(30, 34)] for j in range(8, 11)])


def sample(a, x, z):
    x, z = np.clip(x, 0, a.shape[1] - 1.001), np.clip(z, 0, a.shape[0] - 1.001)
    i, j = np.int32(x), np.int32(z)

    def row(k):
        return a[k, i] + (a[k, i + 1] - a[k, i]) * (x - i)

    return row(j) * (1 - (z - j)) + row(j + 1) * (z - j)


def heights(filename):
    with Image.open(filename) as im:
        assert im.size == (2400, 3600) and im.tag_v2[33922][3:5] == (17, 60)
        dem = np.asarray(im)
    x, z = np.meshgrid(
        np.arange(WIDTH // STEP + 1) * STEP + WEST,
        np.arange(HEIGHT // STEP + 1) * STEP + NORTH,
    )
    lon, lat = degrees(x, z)
    metres = sample(dem, (lon - 17) * 2400, (60 - lat) * 3600)
    # Smooth canopy and rooftop noise in the surface model.
    for _ in range(3):
        p = np.pad(metres, 1, mode="edge")
        metres = (
            4 * metres + p[:-2, 1:-1] + p[2:, 1:-1] + p[1:-1, :-2] + p[1:-1, 2:]
        ) / 8
    # Match the locally surveyed relief at the join and tuck the apron
    # underneath the edge of the detailed terrain to avoid a crack.
    lattice = (
        (WORLD / "world.map").read_text().split("[elevation]\n")[1].split("\n\n")[0]
    )
    town = np.loadtxt(io.StringIO(lattice)) / 100
    local = sample(town, (x - 1) / 2, (z - 1) / 2)
    datum = (
        np.loadtxt("assets/osm/map-01.heights.asc", skiprows=6)[240, 240]
        - town[59, 59] / 0.8
    )
    border = np.maximum(abs(x - CENTRE), abs(z - CENTRE)) - 118
    k = np.clip(border / 52, 0, 1)
    y = (metres - datum) * 0.8 * k + (local - np.clip(-border / 3, 0, 1) * 5) * (1 - k)
    return x, z, y


def ways():
    root = ET.parse("assets/maps/larger-map.osm")
    nodes = {
        a.get("id"): project(float(a.get("lon")), float(a.get("lat")))
        for a in root.iter("node")
    }
    for way in root.iter("way"):
        tags = {t.get("k"): t.get("v") for t in way.iter("tag")}
        points = [nodes[n.get("ref")] for n in way.iter("nd")]
        if len(points) > 1:
            yield tags, points


def route(roads, height):
    # The eastbound E4/E20, then peel south over the town towards the LZ.
    motorway = sorted(
        set(
            p
            for tags, line in roads
            if tags.get("highway") == "motorway"
            and tags.get("ref") == "E 4;E 20"
            and line[0][0] < line[-1][0]
            for p in line
        )
    )
    x, z = np.array(motorway).T
    assert x[0] < -1620 and x[-1] > 0
    run = np.r_[0, np.cumsum(np.hypot(np.diff(x), np.diff(z)))]
    dist = np.arange(np.interp(-1620, x, run), np.interp(-115, x, run), 88.0)
    points = list(zip(np.interp(dist, run, x), np.interp(dist, run, z)))
    # Smooth arc into Salem. The two last points align with the final approach.
    points += [(-68, -352), (14, -317), (78, -246), (110, -160), (120, -74), (120, 0)]
    points = np.array(points)
    x, z = points.T
    h = height(x, z)
    # High crossing over the western interchange, then follow the ridges.
    y = np.interp(
        np.arange(len(x)), [0, 4, 10, len(x) - 4, len(x) - 1], [159, 110, 86, 74, 52]
    )
    y = np.maximum(y, h + 45)
    return np.round(np.stack((x, y, z), axis=-1), 2)


def pixel(point):
    x, z = point
    return round((x - WEST) / PIXEL), round((z - NORTH) / PIXEL)


def surface(cover, roads):
    # ESA land cover classes. Urban blocks, meadows, arable fields, open
    # water and evergreen stands are visible even beyond the OSM export.
    colors = {
        10: (35, 76, 59),
        20: (80, 113, 69),
        30: (105, 140, 75),
        40: (181, 161, 93),
        50: (108, 108, 103),
        60: (144, 138, 121),
        80: (33, 102, 133),
        90: (65, 119, 107),
    }
    palette = np.full((256, 3), (83, 120, 72), np.uint8)
    for k, color in colors.items():
        palette[k] = color
    lon, lat = degrees(
        np.arange(WIDTH / 3)[None, :] * 3 + WEST,
        np.arange(HEIGHT / 3)[:, None] * 3 + NORTH,
    )
    ix = np.int32((lon - 15) * 12000) - 30 * 1024
    iz = np.int32((60 - lat) * 12000) - 8 * 1024
    assert (
        ix.min() >= 0
        and ix.max() < cover.shape[1]
        and iz.min() >= 0
        and iz.max() < cover.shape[0]
    )
    classes = cover[iz, ix]
    tex = Image.fromarray(palette[classes]).resize(
        (4096, 2048), Image.Resampling.BILINEAR
    )
    draw = ImageDraw.Draw(tex)
    # Paint flags for tracks, suburban streets, ramps and the divided road.
    widths = {
        "service": 2,
        "residential": 3,
        "unclassified": 3,
        "tertiary": 4,
        "secondary": 4,
        "primary": 5,
        "trunk": 5,
        "motorway_link": 4,
        "motorway": 6,
    }
    lines = []
    for tags, points in roads:
        kind = tags.get("highway")
        if tags.get("railway") == "rail":
            draw.line(list(map(pixel, points)), (62, 54, 49), 2)
        if kind in widths and tags.get("tunnel") != "yes":
            lines.append((widths[kind], list(map(pixel, points))))
    for width, line in sorted(lines):
        draw.line(
            line,
            (167, 168, 152) if width >= 5 else (109, 124, 111),
            width + 2,
            joint="curve",
        )
        draw.line(
            line, (54, 59, 68) if width >= 5 else (78, 81, 84), width, joint="curve"
        )
        if width == 6:
            for a, b in zip(line, line[1:]):
                length = math.dist(a, b)
                for d in np.arange(0, length, 8):
                    dash = [
                        tuple(u + (v - u) * t / length for u, v in zip(a, b))
                        for t in (d, min(d + 3, length))
                    ]
                    draw.line(dash, (206, 205, 179))
    return tex, classes


def scenery(tex, classes, roads, flight, height):
    """Batch low-poly rooftops and pine stands into a single coloured mesh."""
    rng = np.random.default_rng(42)
    verts, colors, triangles = [], [], []

    def ring(poly, y, color):
        start = len(verts)
        verts.extend((x, y, z) for x, z in poly)
        colors.extend([color] * len(poly))
        return start

    def sides(a, b, n, cap=False):
        for i in range(n):
            j = (i + 1) % n
            triangles.append((a + i, a + j, b if cap else b + j))
            if not cap:
                triangles.append((a + i, b + j, b + i))

    draw = ImageDraw.Draw(tex)
    roof = [(144, 70, 53), (180, 93, 64), (84, 91, 97), (104, 94, 83), (193, 173, 140)]
    for tags, poly in roads:
        if "building" not in tags or len(poly) < 4 or poly[0] != poly[-1]:
            continue
        poly = poly[:-1]
        x, z = np.mean(poly, axis=0)
        if max(abs(x - CENTRE), abs(z - CENTRE)) < 121 or not (
            WEST < x < WEST + WIDTH and NORTH < z < NORTH + HEIGHT
        ):
            continue
        y = height(x, z)
        levels = tags.get("building:levels", "")
        h = min(int(levels), 9) if levels.isdigit() else rng.choice([1, 2, 2, 3])
        top = y + 1.25 * h + 0.6
        tint = roof[rng.integers(len(roof))]
        a = ring(poly, y - 2, (109, 97, 88))
        b = ring(poly, top, (193, 183, 155))
        sides(a, b, len(poly))
        c = ring(poly, top, tint)
        d = ring([(x, z)], top + 0.7, tint)
        sides(c, d, len(poly), True)
        draw.polygon([pixel((px + 1, pz + 1)) for px, pz in poly], (54, 63, 59))
    houses = len(verts)
    # Scatter only near the flight, on wooded land and away from the roads.
    xs = rng.uniform(WEST, WEST + WIDTH, 78000)
    zs = rng.uniform(NORTH, NORTH + HEIGHT, 78000)
    near = abs(zs - np.interp(xs, flight[:, 0], flight[:, 2])) < 365
    wooded = classes[np.int32((zs - NORTH) / 3), np.int32((xs - WEST) / 3)] == 10
    for x, z, y in zip(
        xs[near & wooded],
        zs[near & wooded],
        height(xs[near & wooded], zs[near & wooded]),
    ):
        if max(abs(x - CENTRE), abs(z - CENTRE)) < 121:
            continue
        px, pz = pixel((x, z))
        if not (4 < px < 4092 and 4 < pz < 2044):
            continue
        if any(
            tex.getpixel((px + i, pz + j))[0] > 50
            for i in [-3, 0, 3]
            for j in [-3, 0, 3]
        ):
            continue
        r = rng.uniform(1.3, 3.3)
        tone = rng.uniform(0.73, 1.3)
        a = ring([(x - r, z), (x, z - r), (x + r, z), (x, z + r)], y - 1, (21, 53, 43))
        b = ring([(x, z)], y + r * 2, tuple(np.uint8(np.array([68, 128, 76]) * tone)))
        sides(a, b, 4, True)
        draw.ellipse((px - 1, pz - 1, px + 5, pz + 5), (22, 49, 46))
    print("Building vertices", houses, "trees", (len(verts) - houses) // 5)
    return np.array(verts), np.array(colors), np.array(triangles)


def bake(dem, land):
    x, z, y = heights(dem)

    def height(e, n):
        return sample(y, (e - WEST) / STEP, (n - NORTH) / STEP)

    roads = list(ways())
    flight = route(roads, height)
    tex, classes = surface(cover_crop(land), roads)
    props, tint, faces = scenery(tex, classes, roads, flight, height)
    # Hill shading from the survey, baked so the distant ground stays legible at night.
    dz, dx = np.gradient(y, STEP)
    shade = np.clip(1.05 - dx * 0.36 - dz * 0.20, 0.65, 1.35)
    rgb = np.asarray(tex).astype(np.float32)
    rgb *= np.asarray(Image.fromarray(shade.astype("f")).resize(tex.size))[:, :, None]
    png = io.BytesIO()
    Image.fromarray(np.uint8(np.clip(rgb, 0, 255))).quantize(192).save(
        png, format="PNG"
    )

    points = np.stack((x, y, z), axis=-1).reshape(-1, 3)
    uv = np.stack(((x - WEST) / WIDTH, (z - NORTH) / HEIGHT), axis=-1).reshape(-1, 2)
    w = x.shape[1]
    i = np.arange(x.size).reshape(x.shape)[:-1, :-1]
    # The detailed base map occupies the centre of Salem.
    i = i[
        np.maximum(
            abs(x[:-1, :-1] + STEP / 2 - CENTRE), abs(z[:-1, :-1] + STEP / 2 - CENTRE)
        )
        > 110
    ]
    ground = np.stack((i, i + w, i + 1, i + 1, i + w, i + w + 1), axis=-1)
    write_scene(points, uv, ground, props, tint, faces, png.getvalue())
    (WORLD / "approach.json").write_text(json.dumps(flight.tolist(), indent=1) + "\n")
    print(
        "Route",
        len(flight),
        "samples,",
        round(np.linalg.norm(np.diff(flight, axis=0), axis=1).sum() * 3),
        "metres before final approach",
    )


def write_scene(points, uv, ground, props, tint, faces, png):
    views, data, accessors = [], [], []

    def store(raw):
        views.append({"buffer": 0})
        data.append(raw)
        return len(views) - 1

    def accessor(values, kind):
        desc = {
            "bufferView": store(values.tobytes()),
            "componentType": {"f": 5126, "I": 5125, "B": 5121}[values.dtype.char],
            "count": len(values),
            "type": kind,
        }
        if kind == "VEC3":
            desc.update(
                min=values.min(axis=0).tolist(), max=values.max(axis=0).tolist()
            )
        if kind == "VEC4":
            desc["normalized"] = True
        accessors.append(desc)
        return len(accessors) - 1

    def primitive(vertices, indices, material):
        return {
            "attributes": {"POSITION": accessor(vertices.astype("<f4"), "VEC3")},
            "indices": accessor(indices.flatten().astype("<u4"), "SCALAR"),
            "material": material,
        }

    land = primitive(points, ground, 0)
    land["attributes"]["TEXCOORD_0"] = accessor(uv.astype("<f4"), "VEC2")
    details = primitive(props, faces, 1)
    rgba = np.c_[np.round((tint / 255.0) ** 2.2 * 255), np.full(len(tint), 255)]
    details["attributes"]["COLOR_0"] = accessor(rgba.astype("u1"), "VEC4")
    unlit = {"extensions": {"KHR_materials_unlit": {}}}
    gltf = {
        "asset": {"version": "2.0", "generator": "tools/make_flyin.py"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "Södertälje to Salem"}],
        "meshes": [{"primitives": [land, details]}],
        "materials": [
            dict(unlit, pbrMetallicRoughness={"baseColorTexture": {"index": 0}}),
            dict(unlit, doubleSided=True),
        ],
        "extensionsUsed": ["KHR_materials_unlit"],
        "textures": [{"source": 0}],
        "images": [{"bufferView": store(png), "mimeType": "image/png"}],
        "accessors": accessors,
        "bufferViews": views,
    }
    write_glb(WORLD / "approach.glb", gltf, data)


if __name__ == "__main__":
    # Only use known, local ESA tiles. The full TIFF exceeds Pillow's pixel limit.
    Image.MAX_IMAGE_PIXELS = 36000**2
    bake(*sys.argv[1:])
