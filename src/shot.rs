//! `--shot <seconds> <file.png>`: save one screenshot of whatever is on screen after that
//! many seconds, then quit. Skip modal crawls that pause a match, keeping
//! the flight's non-modal subtitles visible. For checking a screen without sitting in front of it
//! (`cargo run -- --campaign-editor --shot 6 shots/editor.png`).

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

pub struct ShotPlugin {
    pub after: f32,
    pub path: std::path::PathBuf,
}

#[derive(Resource)]
struct Shot {
    after: f32,
    path: std::path::PathBuf,
    taken_at: Option<f32>,
}

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Shot {
            after: self.after,
            path: self.path.clone(),
            taken_at: None,
        })
        .add_systems(Update, take_shot);
    }
}

/// `--shot <seconds> <path>` from the arguments, if given.
pub fn from_args(args: &[String]) -> Option<ShotPlugin> {
    let at = args.iter().position(|a| a == "--shot")?;
    let after = args.get(at.saturating_add(1))?.parse().ok()?;
    let path = args.get(at.saturating_add(2))?.into();
    Some(ShotPlugin { after, path })
}

fn take_shot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut shot: ResMut<Shot>,
    queue: Res<lava_ui_builder::crawl::CrawlQueue>,
    mut exit: MessageWriter<AppExit>,
    mut crawls: MessageWriter<lava_ui_builder::crawl::ClearCrawls>,
) {
    if queue.is_modal() {
        crawls.write(lava_ui_builder::crawl::ClearCrawls);
    }
    let now = time.elapsed_secs();
    match shot.taken_at {
        None if now >= shot.after => {
            if let Some(dir) = shot.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // The path may already hold a previous take. Wait for this readback.
            let mut save = save_to_disk(shot.path.clone());
            commands.spawn(Screenshot::primary_window()).observe(
                move |shot: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                    save(shot);
                    exit.write(AppExit::Success);
                },
            );
            shot.taken_at = Some(now);
            info!("--shot: {} at {now:.1} s", shot.path.display());
        }
        Some(taken) if now - taken > 20.0 => {
            error!("--shot: timed out waiting for {}", shot.path.display());
            exit.write(AppExit::error());
        }
        _ => {}
    }
}
