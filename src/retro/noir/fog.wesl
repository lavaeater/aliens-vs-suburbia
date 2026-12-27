// Uniform mist. Cluster depth is monotone along a pixel ray. When its
// endpoints share a cluster, integrate each light over the same samples
// instead of decoding the same list of lights at every step.
@if(!DENSITY_TEXTURE) {
    let first = clustering::view_fragment_cluster_index(frag_coord.xy, start_pos_view.z, is_orthographic);
    let last_z = start_pos_view.z + Rd_view.z * f32(step_count - 1u) * step_size_world;
    let last = clustering::view_fragment_cluster_index(frag_coord.xy, last_z, is_orthographic);
    if (first == last) {
        let ranges = clustering::unpack_clusterable_object_index_ranges(first);
        let extinction = absorption + scattering;
        let transmission = exp(-step_size_world * density_factor * extinction);
        let incident = exp(-density_factor * bounding_radius * extinction);
        let factors = fog_color * light_tint * incident * scattering *
            density_factor * step_size_world * light_intensity * exposure;

        // Preserve the original low-transmittance stop and alpha even for
        // empty clusters. Each light uses exactly this many samples.
        var count = 0u;
        var alpha = 1.0;
        while (count < step_count && alpha >= 0.001) {
            alpha *= transmission;
            count += 1u;
        }
        for (var index = ranges.first_point_light_index_offset;
             index < ranges.first_rect_light_index_offset; index += 1u) {
            let id = clustering::get_clusterable_object_id(index);
            let lamp = &clustered_lights.data[id];
            let flags = (*lamp).flags;
            if ((flags & POINT_LIGHT_FLAGS_VOLUMETRIC_BIT) == 0u) {
                continue;
            }
            let spot = index >= ranges.first_spot_light_index_offset;
            let shadowed = (flags & POINT_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u;
            let data = (*lamp).light_custom_data;
            let y = sqrt(max(0.0, 1.0 - data.x * data.x - data.y * data.y));
            let axis = vec3(data.x, select(y, -y, (flags & POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE) != 0u), data.y);
            let color_range = (*lamp).color_inverse_square_range;
            var weight = 1.0;
            var integral = 0.0;
            for (var j = 0u; j < count; j += 1u) {
                weight *= transmission;
                let pos = Ro_world + Rd_world * f32(j) * step_size_world;
                let delta = (*lamp).position_radius.xyz - pos;
                var gain = getDistanceAttenuation(dot(delta, delta), color_range.w);
                if (spot) {
                    let cone = saturate(dot(-axis, normalize(delta)) * data.z + data.w);
                    gain *= cone * cone;
                }
                if (gain == 0.0) {
                    continue;
                }
                if (shadowed) {
                    if (spot) {
                        gain *= fetch_spot_shadow_without_normal(id, vec4(pos, 1.0), position.xy);
                    } else {
                        gain *= fetch_point_shadow_without_normal(id, vec4(pos, 1.0), position.xy);
                    }
                }
                integral += gain * weight;
            }
            accumulated_color += color_range.rgb * factors * integral;
        }
        return vec4(accumulated_color, 1.0 - alpha);
    }
}
