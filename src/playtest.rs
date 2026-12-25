//! The game's side of a bevy_playtest run (`docs/bevy-playtest.md`, `tests/playtest.rs`), only
//! built with the `playtest` feature.
//!
//! The harness launches the binary with no arguments, in a throwaway folder whose top level
//! links back to the project (on Windows without developer mode it can't make the links, and
//! the folder starts empty). A link would let the bot's edits through to the real tree: it
//! finds the campaign editor, types into a level's name and saves it, imports models as
//! defs. So the run gets copies of everything it could write and links only to the media.

use std::path::Path;

use crate::player::components::{Player, PlayerDead, PlayerSlot};
use crate::player_setup::state::MAX_PLAYERS;
use bevy::prelude::{Query, Reflect, ReflectResource, ResMut, Resource, Transform, With};

/// The approach can have no spawns or kills for a long time. Observe actual
/// movement and turns, even when the bot aims from cover. Half-unit steps
/// and eight facing directions keep contact and animation jitter out.
#[derive(Resource, Reflect, Default)]
#[reflect(Resource)]
#[type_path = "avs"]
struct PlayerProgress([Option<PlayerActivity>; MAX_PLAYERS]);

#[derive(Reflect)]
enum PlayerActivity {
    Standing { x: i32, z: i32, heading: i32 },
    // The ten-second revive window outlasts the eight-second stall check.
    // Use the actual remaining time so a stuck bleed-out is still detected.
    Downed { seconds_left: u32 },
}

fn observe_progress(
    players: Query<(&PlayerSlot, &Transform, Option<&PlayerDead>), With<Player>>,
    mut progress: ResMut<PlayerProgress>,
) {
    *progress = PlayerProgress::default();
    for (slot, transform, downed) in &players {
        let Some(sample) = progress.0.get_mut(slot.0) else {
            continue;
        };
        *sample = Some(if let Some(dead) = downed {
            PlayerActivity::Downed {
                seconds_left: dead.bleed_out.ceil() as u32,
            }
        } else {
            let at = transform.translation * 2.;
            let yaw = transform.rotation.to_euler(bevy::prelude::EulerRot::YXZ).0;
            let heading = (yaw / std::f32::consts::FRAC_PI_4).round() as i32;
            PlayerActivity::Standing {
                x: at.x.round() as i32,
                z: at.z.round() as i32,
                heading: heading.rem_euclid(8),
            }
        });
    }
}

/// Folders under `assets/` holding models, sounds and shaders: linked, not copied (hundreds of
/// MB, and nothing in the game writes there). Everything else under `assets/` is copied.
const MEDIA: &[&str] = &[
    "packs",
    "monsters",
    "npcs",
    "people",
    "new-models",
    "quaternius",
    "cc5",
    "instruments",
    "music",
    "sfx",
    "fonts",
    "shaders",
    "synths",
    "palettes",
];

/// The settings files at the project root, copied so the run's changes stay in the run.
const SETTINGS: &[&str] = &[
    "campaign-save.ron",
    "editor-prefs.ron",
    "game-settings.ron",
    "player-settings.ron",
    "input-bindings.ron",
    "retro-settings.ron",
    "gait-settings.ron",
];

/// Under a playtest scenario: sets up the working folder and returns the game's arguments.
/// Outside one, does nothing and returns none.
pub fn prepare() -> Vec<String> {
    let Some(scenario) = std::env::var_os("BEVY_PLAYTEST_SCENARIO") else {
        return Vec::new();
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    if std::env::current_dir().is_ok_and(|dir| dir != root)
        && let Err(e) = workdir(root)
    {
        eprintln!("playtest: could not set up the working folder: {e}");
    }
    args(&scenario)
}

/// The arguments: `AVS_PLAYTEST_ARGS`, or else the `<scenario>.args` file next to the
/// scenario's `.json` (`tests/playtest/smoke.args`), split on whitespace.
fn args(scenario: &std::ffi::OsStr) -> Vec<String> {
    let text = std::env::var("AVS_PLAYTEST_ARGS")
        .ok()
        .or_else(|| std::fs::read_to_string(Path::new(scenario).with_extension("args")).ok());
    text.map_or_else(Vec::new, |text| {
        text.split_whitespace().map(str::to_string).collect()
    })
}

/// Replaces whatever the harness put in the working folder for `assets/` and the settings
/// files with copies, and media links.
fn workdir(root: &Path) -> std::io::Result<()> {
    unlink(Path::new("assets"))?;
    std::fs::create_dir("assets")?;
    for entry in std::fs::read_dir(root.join("assets"))? {
        let entry = entry?;
        let name = entry.file_name();
        let to = Path::new("assets").join(&name);
        if MEDIA.iter().any(|m| name == *m) {
            link_dir(&entry.path(), &to)?;
        } else {
            copy(&entry.path(), &to)?;
        }
    }
    for name in SETTINGS {
        let to = Path::new(name);
        unlink(to)?;
        if root.join(name).is_file() {
            std::fs::copy(root.join(name), to)?;
        }
    }
    Ok(())
}

/// Removes a link (or a junction) the harness left, never a real file or folder.
fn unlink(path: &Path) -> std::io::Result<()> {
    let Ok(meta) = path.symlink_metadata() else {
        return Ok(());
    };
    if meta.is_symlink() || is_junction(path) {
        // A directory link is removed as a directory on Windows, as a file on Unix.
        std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
    } else {
        Err(std::io::Error::other(format!(
            "{} is a real file in the working folder",
            path.display()
        )))
    }
}

#[cfg(windows)]
fn is_junction(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    path.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & REPARSE_POINT != 0)
}

#[cfg(not(windows))]
fn is_junction(_: &Path) -> bool {
    false
}

/// A directory junction on Windows (no privileges needed, unlike a symlink), a symlink elsewhere.
fn link_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(to)
            .arg(from)
            .output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ))
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(from, to)
    }
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

/// `AVS_PLAYTEST_TRACE=<file>`: writes every frame's transforms (name, or the entity's
/// components when it has none, and translation), sorted, for `AVS_PLAYTEST_TRACE_FRAMES`
/// frames (default `TRACE_FRAMES`) from frame `AVS_PLAYTEST_TRACE_FROM` (default 1). Two runs
/// that should be the same are diffed with it when the replay check says they aren't: the
/// fingerprint it compares is a hash of exactly these translations.
pub struct TracePlugin;

const TRACE_FRAMES: u32 = 600;

/// Components too common to tell an unnamed entity by, left out of its trace label.
const COMMON: [&str; 7] = [
    "Transform",
    "GlobalTransform",
    "TransformTreeChanged",
    "Visibility",
    "InheritedVisibility",
    "ViewVisibility",
    "VisibilityClass",
];

impl bevy::prelude::Plugin for TracePlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        app.init_resource::<PlayerProgress>()
            .register_type::<PlayerProgress>()
            .add_systems(bevy::prelude::PostUpdate, observe_progress);
        if let Some(path) = std::env::var_os("AVS_PLAYTEST_TRACE") {
            let file = std::fs::File::create(path).ok();
            let frames = std::env::var("AVS_PLAYTEST_TRACE_FRAMES")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(TRACE_FRAMES);
            let from = std::env::var("AVS_PLAYTEST_TRACE_FROM")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(1);
            if let Ok(mut trace) = TRACE.lock() {
                *trace = Some(Trace {
                    file,
                    frame: 0,
                    from,
                    frames,
                });
            }
            app.add_systems(bevy::prelude::Last, trace_frame);
        }
    }
}

/// The trace's state. Not a resource: resources are entities, and inserting one (or taking it
/// out and back each frame) would shift the ids of everything spawned after, so a traced run
/// would differ from the untraced one it is meant to explain.
static TRACE: std::sync::Mutex<Option<Trace>> = std::sync::Mutex::new(None);

struct Trace {
    file: Option<std::fs::File>,
    frame: u32,
    from: u32,
    frames: u32,
}

fn trace_frame(world: &mut bevy::prelude::World) {
    use bevy::prelude::*;
    use std::fmt::Write as _;
    use std::io::Write;
    let Ok(mut guard) = TRACE.lock() else {
        return;
    };
    let Some(trace) = guard.as_mut() else {
        return;
    };
    trace.frame += 1;
    if trace.frame >= trace.from && trace.frame < trace.from.saturating_add(trace.frames) {
        let mut rows: Vec<String> = world
            .query::<(
                Entity,
                &Transform,
                Option<&Name>,
                Option<&crate::physics::prelude::LinearVelocity>,
                Option<&crate::general::components::Health>,
            )>()
            .iter(world)
            .map(|(entity, t, name, velocity, health)| {
                let label = name.map_or_else(
                    || {
                        world.inspect_entity(entity).map_or_default(|infos| {
                            infos
                                .map(|i| {
                                    let n = i.1.name().to_string();
                                    n.rsplit("::").next().unwrap_or("").to_string()
                                })
                                .filter(|n| !COMMON.contains(&n.as_str()))
                                .take(8)
                                .collect::<Vec<_>>()
                                .join("+")
                        })
                    },
                    |n| n.as_str().to_string(),
                );
                let mut row = format!(
                    "{label} #{entity} {:?} {:?} {:?} r {:?} {:?} {:?} {:?}",
                    t.translation.x,
                    t.translation.y,
                    t.translation.z,
                    t.rotation.x,
                    t.rotation.y,
                    t.rotation.z,
                    t.rotation.w
                );
                if let Some(v) = velocity {
                    let _ = write!(row, " v {:?} {:?} {:?}", v.0.x, v.0.y, v.0.z);
                }
                if let Some(h) = health {
                    let _ = write!(row, " hp {h:?}");
                }
                row
            })
            .collect();
        // Entities without a transform (UI, sounds, tasks), counted by their components: one
        // of these spawned in one run and not the other shifts every id after it.
        let mut others: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        let loose: Vec<Entity> = world
            .query_filtered::<Entity, Without<Transform>>()
            .iter(world)
            .collect();
        for entity in loose {
            let kinds = world.inspect_entity(entity).map_or_default(|infos| {
                let mut names: Vec<String> = infos
                    .map(|i| i.1.name().to_string())
                    .map(|n| n.rsplit("::").next().unwrap_or("").to_string())
                    .collect();
                names.sort();
                names.join("+")
            });
            // A resource entity that lost its resource: which one is in its id.
            let kinds = if kinds == "IsResource" {
                format!("IsResource #{entity}")
            } else {
                kinds
            };
            *others.entry(kinds).or_default() += 1;
        }
        rows.extend(
            others
                .into_iter()
                .map(|(kinds, n)| format!("~ {n} x {kinds}")),
        );
        rows.sort();
        if let Some(file) = trace.file.as_mut() {
            let _ = writeln!(file, "== frame {} ({} transforms)", trace.frame, rows.len());
            for row in rows {
                let _ = writeln!(file, "{row}");
            }
        }
    }
}

/// What keeps a playtest run the same from one run to the next, beyond the run seed
/// (`run_seed`): scene loads below, and no sound effects (`gore::sfx::SfxOff`).
///
/// Under a playtest scenario, scene loads finish in the frame after they were asked for:
/// before Bevy handles the asset events in `PreUpdate`, this waits (wall clock, up to
/// `SCENE_WAIT`) until every scene root (`WorldAssetRoot`) in the world has loaded or failed. A scene spawns its
/// nodes when it has loaded, so without this the frame that happens on depends on the disk,
/// and two runs of one seed differ for a few frames while people's models come in. Game time
/// in a playtest is simulated, so the wait doesn't change it.
pub struct SyncLoadsPlugin;

const SCENE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

impl bevy::prelude::Plugin for SyncLoadsPlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        use bevy::prelude::*;
        if std::env::var_os("BEVY_PLAYTEST_SCENARIO").is_some() {
            app.add_systems(
                PreUpdate,
                finish_scene_loads.before(bevy::asset::handle_internal_asset_events),
            )
            .insert_resource(crate::gore::sfx::SfxOff);
        }
    }
}

fn finish_scene_loads(world: &mut bevy::prelude::World) {
    use bevy::asset::{RecursiveDependencyLoadState, UntypedAssetId};
    use bevy::prelude::*;
    let ids: Vec<UntypedAssetId> = world
        .query::<&bevy::world_serialization::WorldAssetRoot>()
        .iter(world)
        .map(|root| root.0.id().untyped())
        .collect();
    let loading = |world: &World| {
        let server = world.resource::<AssetServer>();
        ids.iter().any(|id| {
            matches!(
                server.get_recursive_dependency_load_state(*id),
                Some(RecursiveDependencyLoadState::Loading)
            )
        })
    };
    if !loading(world) {
        return;
    }
    let started = std::time::Instant::now();
    while loading(world) && started.elapsed() < SCENE_WAIT {
        std::thread::sleep(std::time::Duration::from_millis(1));
        bevy::asset::handle_internal_asset_events(world);
    }
}
