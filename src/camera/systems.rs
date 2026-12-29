use crate::camera::components::{
    CameraFocus, CameraOffset, CameraShake, CameraTarget, GameCamera, PixelCanvas,
};
use crate::physics::prelude::TransformInterpolation;
use crate::player::components::PlayerDead;
use crate::settings::resources::{GameSettings, ProjectionMode};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, Projection, RenderTarget, ScalingMode};
use bevy::image::ImageSampler;
use bevy::math::{Quat, Rect, Vec2, Vec3};
use bevy::prelude::{
    Assets, Camera, Camera2d, Camera3d, Commands, Has, Image, Name, OrthographicProjection,
    PerspectiveProjection, Query, Res, ResMut, Sprite, Time, Transform, Window, With, Without,
    default,
};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::window::PrimaryWindow;
use std::f32::consts::PI;

#[allow(dead_code)]
const PIXEL_WIDTH: u32 = 480;
#[allow(dead_code)]
const PIXEL_HEIGHT: u32 = 360;
#[allow(dead_code)]
const CANVAS_LAYER: usize = 1;

pub fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Name::from("Camera"),
        CameraOffset(Vec3::new(2.0, 1.5, 2.0)),
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: -1000.0,
            far: 1000.0,
            viewport_origin: Vec2::new(0.5, 0.5),
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 2.0,
            },
            area: Rect::new(-1.0, -1.0, 1.0, 1.0),
            scale: 2.0,
        }),
        Transform {
            rotation: Quat::from_rotation_x(-PI / 4.),
            ..default()
        },
        // TransformInterpolation,
        GameCamera {},
    ));
}

#[allow(dead_code)]
pub fn spawn_pixelated_camera(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
) {
    let size = Extent3d {
        width: PIXEL_WIDTH,
        height: PIXEL_HEIGHT,
        depth_or_array_layers: 1,
    };

    let mut render_texture = Image {
        texture_descriptor: bevy::render::render_resource::TextureDescriptor {
            label: None,
            size,
            dimension: TextureDimension::D2,
            format: TextureFormat::Bgra8UnormSrgb,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST
                | TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        },
        sampler: ImageSampler::nearest(),
        ..default()
    };
    render_texture.resize(size);

    let render_texture_handle = images.add(render_texture);

    // 3D game camera — renders to the low-res texture
    commands.spawn((
        Name::from("Camera"),
        CameraOffset(Vec3::new(2.0, 1.5, 2.0)),
        Camera3d::default(),
        Camera {
            order: -1,
            ..default()
        },
        RenderTarget::Image(ImageRenderTarget {
            handle: render_texture_handle.clone(),
            scale_factor: 1.0,
        }),
        Projection::Orthographic(OrthographicProjection {
            near: -1000.0,
            far: 1000.0,
            viewport_origin: Vec2::new(0.5, 0.5),
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 2.0,
            },
            area: Rect::new(-1.0, -1.0, 1.0, 1.0),
            scale: 2.0,
        }),
        TransformInterpolation,
        Transform {
            rotation: Quat::from_rotation_x(-PI / 4.),
            ..default()
        },
        GameCamera {},
    ));

    let window_size = window_q.single().map_or(Vec2::new(1280.0, 720.0), |w| {
        Vec2::new(w.width(), w.height())
    });

    // 2D canvas camera — upscales the pixel texture to screen
    commands.spawn((
        Name::from("PixelCanvasCamera"),
        Camera2d,
        Camera {
            order: 0,
            ..default()
        },
        RenderLayers::layer(CANVAS_LAYER),
    ));

    // Fullscreen sprite showing the low-res render texture
    commands.spawn((
        Name::from("PixelCanvas"),
        Sprite {
            image: render_texture_handle,
            custom_size: Some(window_size),
            ..default()
        },
        Transform::default(),
        PixelCanvas {},
        RenderLayers::layer(CANVAS_LAYER),
    ));
}

#[allow(dead_code)]
pub fn resize_pixel_canvas(
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut canvas_q: Query<&mut Sprite, With<PixelCanvas>>,
) {
    let Ok(window) = window_q.single() else {
        return;
    };
    let Ok(mut sprite) = canvas_q.single_mut() else {
        return;
    };
    sprite.custom_size = Some(Vec2::new(window.width(), window.height()));
}

use crate::control::components::InputKeyboard;
use crate::player::components::PlayerSlot;
use bevy::camera::Viewport;
use bevy::prelude::{Component, Entity, UVec2};

#[derive(Component)]
pub struct SecondaryView(usize);

fn pane(size: UVec2, count: usize, index: usize) -> Viewport {
    let half = size / 2;
    let right_column = index % 2 == 1 || (count == 3 && index == 2);
    let x = if right_column { half.x } else { 0 };
    let y = if index >= 2 { half.y } else { 0 };
    let right = if right_column { size.x } else { half.x };
    let stacked = count == 4 || (count == 3 && right_column);
    let bottom = if stacked && index < 2 { half.y } else { size.y };
    Viewport {
        physical_position: UVec2::new(x, y),
        physical_size: UVec2::new(right - x, bottom - y),
        ..default()
    }
}

fn should_split(required: f32, limit: f32, split: bool) -> bool {
    let limit = limit.max(1.);
    required
        > if split {
            1. + (limit - 1.) * 0.8
        } else {
            limit
        }
}

/// Aim the camera at the weighted centroid of every [`CameraTarget`] and pull back until
/// they all fit. Writes the smoothed result into [`CameraFocus`] for other systems.
///
/// Follows the targets' `Transform`, not `Position`: physics ticks at 20 Hz, and only the
/// interpolated `Transform` (eased before `Update`) moves every frame. Tracking `Position`
/// steps the camera with the physics and makes the player jitter against it.
///
/// The centroid and the fit factor are both exponentially smoothed so a player joining,
/// dying or sprinting off does not snap the view.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn camera_follow(
    time: Res<Time>,
    settings: Res<GameSettings>,
    mut focus: ResMut<CameraFocus>,
    mut shake: ResMut<CameraShake>,
    mut commands: Commands,
    windows: Query<&Window, With<PrimaryWindow>>,
    images: Option<Res<Assets<Image>>>,
    mut camera_query: Query<
        (
            Entity,
            &mut Camera,
            &RenderTarget,
            &mut Transform,
            &mut Projection,
            &CameraOffset,
            Option<&SecondaryView>,
        ),
        With<GameCamera>,
    >,
    targets: Query<
        (
            &Transform,
            &CameraTarget,
            Has<PlayerDead>,
            Option<&PlayerSlot>,
            Has<InputKeyboard>,
        ),
        Without<GameCamera>,
    >,
) {
    let mut players: Vec<_> = targets
        .iter()
        .filter_map(|(p, _, _, slot, key)| Some((!key, slot?.0, p.translation)))
        .collect();
    // Keep mouse projection on the primary camera even when the keyboard joined last.
    players.sort_by_key(|p| (p.0, p.1));
    let Some((raw_center, radius)) =
        focus_of(targets.iter().map(|(p, t, dead, _, _)| {
            (p.translation, if dead { t.weight * 0.5 } else { t.weight })
        }))
    else {
        return;
    };
    let Some((_, _, target, _, _, _, _)) = camera_query.iter().find(|c| c.6.is_none()) else {
        return;
    };
    let target = target.clone();
    let size = match &target {
        RenderTarget::Image(t) => images
            .as_ref()
            .and_then(|a| a.get(&t.handle))
            .map_or(UVec2::ZERO, Image::size),
        _ => windows.single().map_or(UVec2::ZERO, Window::physical_size),
    };
    // At close zoom the configured padding alone can exceed the split threshold.
    // In co-op reserve at most the base view's half-height for padding.
    let margin = if players.len() > 1 {
        let half_height = settings.zoom
            * settings.ortho_viewport_height
            * 0.5
            * settings.pitch_degrees.to_radians().sin().abs();
        settings.fit_margin.min(half_height)
    } else {
        settings.fit_margin
    };
    let required = fit_factor(
        radius,
        margin,
        settings.zoom,
        settings.ortho_viewport_height,
        settings.pitch_degrees,
        f32::MAX,
    );
    let was_split = camera_query.iter().any(|c| c.6.is_some());
    let split = players.len() > 1
        && size.min_element() >= 2
        && should_split(required, settings.fit_zoom_max, was_split);
    let wanted_fit = if split {
        1.
    } else {
        required.min(settings.fit_zoom_max.max(1.))
    };
    if focus.primed && split == was_split {
        let t = 1.0 - (-settings.focus_smoothing * time.delta_secs()).exp();
        focus.center = focus.center.lerp(raw_center, t);
        focus.fit += (wanted_fit - focus.fit) * t;
    } else {
        focus.center = raw_center;
        focus.fit = wanted_fit;
        focus.primed = true;
    }
    focus.radius = radius;
    let jitter = shake.tick(time.delta_secs(), time.elapsed_secs());

    let base_order = if matches!(target, RenderTarget::Image(_)) {
        -1
    } else {
        0
    };
    let mut present = vec![false; players.len()];
    for (entity, mut camera, _, mut transform, mut projection, offset, secondary) in
        &mut camera_query
    {
        let index = secondary.map_or(0, |v| v.0);
        if secondary.is_some() && (!split || index >= players.len()) {
            commands.entity(entity).despawn();
            continue;
        }
        let (center, fit) = if split {
            present[index] = true;
            camera.viewport = Some(pane(size, players.len(), index));
            camera.order = base_order - 3 + index as isize;
            (players[index].2, 1.)
        } else {
            camera.viewport = None;
            camera.order = base_order;
            (focus.center, focus.fit)
        };
        transform.translation = center + offset.0 * fit;
        transform.look_at(center, Vec3::Y);
        transform.translation += jitter;
        if let Projection::Orthographic(ortho) = &mut *projection {
            ortho.scale = settings.zoom * fit;
        }
    }
    if split {
        for (index, (_, _, center)) in players.iter().enumerate().skip(1) {
            if present[index] {
                continue;
            }
            let offset = camera_offset(&settings);
            commands.spawn((
                GameCamera {},
                SecondaryView(index),
                CameraOffset(offset),
                Camera3d::default(),
                Camera {
                    viewport: Some(pane(size, players.len(), index)),
                    order: base_order - 3 + index as isize,
                    ..default()
                },
                target.clone(),
                projection_for(&settings),
                Transform::from_translation(*center + offset).looking_at(*center, Vec3::Y),
            ));
        }
    }
}

/// Weighted centroid of the targets and the distance from it to the furthest one.
/// `None` when there are no targets (or all weights are zero).
pub fn focus_of(targets: impl IntoIterator<Item = (Vec3, f32)>) -> Option<(Vec3, f32)> {
    let targets: Vec<(Vec3, f32)> = targets.into_iter().filter(|(_, w)| *w > 0.0).collect();
    let total: f32 = targets.iter().map(|(_, w)| w).sum();
    if total <= 0.0 {
        return None;
    }
    let center = targets.iter().map(|(p, w)| *p * *w).sum::<Vec3>() / total;
    let radius = targets
        .iter()
        .map(|(p, _)| p.distance(center))
        .fold(0.0_f32, f32::max);
    Some((center, radius))
}

/// How far to pull the camera back (multiplier on `zoom`, >= 1) so a circle of `radius`
/// plus `margin` on the ground fits vertically on screen.
///
/// The ground's depth axis is foreshortened by `sin(pitch)` at the isometric angle, so
/// that is the tight direction; landscape windows are wider than tall, so horizontal is
/// never the limit.
pub fn fit_factor(
    radius: f32,
    margin: f32,
    zoom: f32,
    viewport_height: f32,
    pitch_degrees: f32,
    max: f32,
) -> f32 {
    let foreshorten = pitch_degrees.to_radians().sin().abs().max(0.1);
    let needed_scale = 2.0 * (radius + margin) / (viewport_height.max(0.01) * foreshorten);
    (needed_scale / zoom.max(0.01)).clamp(1.0, max.max(1.0))
}

/// Where the camera sits relative to what it looks at, at fit 1 (`camera_follow` scales
/// it by the fit): from the settings' pitch, yaw and zoom.
pub fn camera_offset(settings: &GameSettings) -> Vec3 {
    let pitch_rad = settings.pitch_degrees.to_radians();
    let yaw_rad = settings.yaw_degrees.to_radians();
    let offset_dist = settings.zoom * 0.75;
    let offset_y = -pitch_rad.sin() * offset_dist;
    let offset_xz = pitch_rad.cos() * offset_dist;
    Vec3::new(
        yaw_rad.sin() * offset_xz,
        offset_y,
        yaw_rad.cos() * offset_xz,
    )
}

/// The game camera's projection under the settings.
pub fn projection_for(settings: &GameSettings) -> Projection {
    match settings.projection {
        ProjectionMode::Orthographic => Projection::Orthographic(OrthographicProjection {
            near: settings.ortho_near,
            far: settings.ortho_far,
            viewport_origin: Vec2::new(0.5, 0.5),
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: settings.ortho_viewport_height,
            },
            area: Rect::new(-1.0, -1.0, 1.0, 1.0),
            scale: settings.zoom,
        }),
        ProjectionMode::Perspective => Projection::Perspective(PerspectiveProjection {
            fov: settings.persp_fov.clamp(10.0, 170.0).to_radians(),
            near: settings.persp_near,
            far: settings.persp_far,
            ..default()
        }),
    }
}

pub fn apply_camera_settings(
    settings: Res<GameSettings>,
    mut camera_query: Query<(&mut Projection, &mut Transform, &mut CameraOffset), With<GameCamera>>,
) {
    for (mut proj, mut _transform, mut offset) in &mut camera_query {
        offset.0 = camera_offset(&settings);
        *proj = projection_for(&settings);
    }
}

#[cfg(test)]
mod tests {
    use super::{fit_factor, focus_of};
    use bevy::math::Vec3;

    #[test]
    fn split_and_rejoin_with_hysteresis() {
        use super::*;
        use bevy::prelude::{App, Update};
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<CameraFocus>()
            .init_resource::<CameraShake>()
            .init_resource::<GameSettings>()
            .add_systems(Update, camera_follow);
        let world = app.world_mut();
        world.spawn((Window::default(), PrimaryWindow));
        let settings = GameSettings::default();
        let main = world
            .spawn((
                Camera3d::default(),
                GameCamera {},
                CameraOffset(camera_offset(&settings)),
                projection_for(&settings),
            ))
            .id();
        for index in 0..4 {
            world.spawn((
                PlayerSlot(index),
                CameraTarget::default(),
                Transform::from_xyz(index as f32 * 50., 0., 0.),
            ));
        }
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&SecondaryView>().iter(world).count(), 3);
        assert!(world.get::<Camera>(main).unwrap().viewport.is_some());
        for mut t in world
            .query_filtered::<&mut Transform, With<PlayerSlot>>()
            .iter_mut(world)
        {
            t.translation = Vec3::ZERO;
        }
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&SecondaryView>().iter(world).count(), 0);
        assert!(world.get::<Camera>(main).unwrap().viewport.is_none());
        assert!(should_split(2.9, 3., true));
        assert!(!should_split(2.9, 3., false));
    }

    #[test]
    fn panes_cover_odd_sized_targets_once() {
        use super::*;
        let size = UVec2::new(17, 11);
        for count in 2..=4 {
            for x in 0..size.x {
                for y in 0..size.y {
                    let p = UVec2::new(x, y);
                    assert_eq!(
                        (0..count)
                            .filter(|&i| {
                                let v = pane(size, count, i);
                                p.cmpge(v.physical_position).all()
                                    && p.cmplt(v.physical_position + v.physical_size).all()
                            })
                            .count(),
                        1
                    );
                }
            }
        }
    }

    #[test]
    fn one_target_is_the_focus_with_zero_radius() {
        let (c, r) = focus_of([(Vec3::new(3.0, 0.0, -2.0), 1.0)]).unwrap();
        assert_eq!(c, Vec3::new(3.0, 0.0, -2.0));
        assert_eq!(r, 0.0);
    }

    #[test]
    fn equal_weights_average_and_radius_reaches_the_furthest() {
        let (c, r) = focus_of([(Vec3::ZERO, 1.0), (Vec3::new(4.0, 0.0, 0.0), 1.0)]).unwrap();
        assert_eq!(c, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(r, 2.0);
    }

    #[test]
    fn a_heavier_target_pulls_the_centre_towards_it() {
        let (c, _) = focus_of([(Vec3::ZERO, 3.0), (Vec3::new(4.0, 0.0, 0.0), 1.0)]).unwrap();
        assert_eq!(c, Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn no_targets_or_zero_weight_gives_nothing() {
        assert!(focus_of([]).is_none());
        assert!(focus_of([(Vec3::ONE, 0.0)]).is_none());
    }

    #[test]
    fn fit_never_zooms_in_and_is_capped() {
        assert_eq!(fit_factor(0.0, 3.0, 8.0, 2.0, -45.0, 3.0), 1.0);
        assert_eq!(fit_factor(1000.0, 3.0, 8.0, 2.0, -45.0, 3.0), 3.0);
    }

    #[test]
    fn fit_grows_with_spread() {
        let near = fit_factor(4.0, 3.0, 8.0, 2.0, -45.0, 10.0);
        let far = fit_factor(12.0, 3.0, 8.0, 2.0, -45.0, 10.0);
        assert!(far > near, "{far} should exceed {near}");
    }
}
