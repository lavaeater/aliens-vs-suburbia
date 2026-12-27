//! `--perf`: measure what a frame really costs (`docs/performance.md`).
//!
//! Logs frame time, entity count, each render pass's CPU and GPU time, and the physics step
//! (`physics/step`, wall time per fixed step, `physics/bodies` and `aliens`) every few seconds.
//! Presents uncapped, so vsync neither hides spare time nor stalls the game when the
//! compositor is not showing the window, and skips story crawls so a match actually runs.

use bevy::diagnostic::{
    Diagnostic, DiagnosticPath, Diagnostics, EntityCountDiagnosticsPlugin,
    FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin, RegisterDiagnostic,
};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::window::PresentMode;
use core::time::Duration;
use lava_ui_builder::crawl::AdvanceCrawl;

use crate::alien::components::general::Alien;
use crate::physics::prelude::{PhysicsStep, RigidBody};

const LOG_EVERY: Duration = Duration::from_secs(5);
const CRAWL_SKIP_SECS: f32 = 1.0;

/// Wall time of one fixed physics step, in ms.
pub const PHYSICS_STEP: DiagnosticPath = DiagnosticPath::const_new("physics/step");
/// Rigid bodies in the world.
pub const PHYSICS_BODIES: DiagnosticPath = DiagnosticPath::const_new("physics/bodies");

/// Aliens alive.
pub const ALIENS: DiagnosticPath = DiagnosticPath::const_new("aliens");

/// When the current physics step started.
#[derive(Resource, Default)]
struct StepClock(Option<Instant>);

pub struct PerfPlugin;

impl Plugin for PerfPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            FrameTimeDiagnosticsPlugin::default(),
            EntityCountDiagnosticsPlugin::default(),
            RenderDiagnosticsPlugin,
            LogDiagnosticsPlugin {
                wait_duration: LOG_EVERY,
                ..default()
            },
        ))
        .register_diagnostic(Diagnostic::new(PHYSICS_STEP).with_suffix("ms"))
        .register_diagnostic(Diagnostic::new(PHYSICS_BODIES))
        .register_diagnostic(Diagnostic::new(ALIENS))
        .init_resource::<StepClock>()
        .add_systems(
            FixedPostUpdate,
            (start_step.before(PhysicsStep), end_step.after(PhysicsStep)),
        )
        .add_systems(Update, (present_uncapped, skip_crawls, frame_summary));
        if std::env::args().any(|arg| arg == "--demo")
            && std::env::args().any(|arg| arg == "--trace-outbreak")
        {
            app.add_systems(Last, trace_outbreak);
        }
    }
}

/// A short, filter-independent summary for comparing runs with --perf.
fn frame_summary(
    time: Res<Time<Real>>,
    lights: Query<(), With<crate::retro::noir::spill::Spill>>,
    mut frames: Local<u32>,
    mut start: Local<f64>,
) {
    *frames += 1;
    let elapsed = time.elapsed_secs_f64() - *start;
    if elapsed >= LOG_EVERY.as_secs_f64() {
        eprintln!(
            "perf: {:.2} ms/frame, {} window lights",
            1000. * elapsed / f64::from(*frames),
            lights.iter().count()
        );
        *start = time.elapsed_secs_f64();
        *frames = 0;
    }
}

fn present_uncapped(mut windows: Query<&mut Window>) {
    for mut window in &mut windows {
        // Reading through `Mut` doesn't mark it changed; only a real change should.
        if window.present_mode != PresentMode::AutoNoVsync {
            window.present_mode = PresentMode::AutoNoVsync;
        }
    }
}

fn skip_crawls(
    mut advance: MessageWriter<AdvanceCrawl>,
    time: Res<Time<Real>>,
    mut next: Local<f32>,
) {
    if time.elapsed_secs() > *next {
        *next = time.elapsed_secs() + CRAWL_SKIP_SECS;
        advance.write(AdvanceCrawl);
    }
}

fn start_step(mut clock: ResMut<StepClock>) {
    clock.0 = Some(Instant::now());
}

fn end_step(
    mut clock: ResMut<StepClock>,
    mut diagnostics: Diagnostics,
    bodies: Query<(), With<RigidBody>>,
    aliens: Query<(), With<Alien>>,
) {
    if let Some(start) = clock.0.take() {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        diagnostics.add_measurement(&PHYSICS_STEP, || ms);
    }
    let count = bodies.iter().count() as f64;
    diagnostics.add_measurement(&PHYSICS_BODIES, || count);
    let aliens = aliens.iter().count() as f64;
    diagnostics.add_measurement(&ALIENS, || aliens);
}

/// Buffer timings so disk I/O doesn't affect the run. The real delta measured
/// this frame belongs to the previous frame's world state.
#[derive(Default)]
struct OutbreakTrace {
    arrival: Option<f64>,
    last: Option<(f64, usize)>,
    frames: Vec<(f64, f64, usize)>,
    done: bool,
    next_sample: f64,
    samples: Vec<(f64, String, f64)>,
}

fn trace_outbreak(
    time: Res<Time<Real>>,
    state: Res<State<crate::game_state::GameState>>,
    facts: Option<Res<turbofacts::Facts>>,
    aliens: Query<(), With<Alien>>,
    windows: Query<&Window>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    mut trace: Local<OutbreakTrace>,
    mut exit: MessageWriter<AppExit>,
) {
    if trace.done {
        return;
    }
    let now = time.elapsed_secs_f64();
    if let Some((at, count)) = trace.last.take() {
        trace
            .frames
            .push((at, time.delta_secs_f64() * 1000., count));
    }
    let playing = *state.get() == crate::game_state::GameState::InGame;
    if playing {
        trace.last = Some((now, aliens.iter().count()));
        if facts.is_some_and(|f| f.try_bool("Outbreak") == Some(true)) {
            trace.arrival.get_or_insert(now);
        }
    }
    if playing && now >= trace.next_sample {
        trace.next_sample = now + 0.25;
        for d in diagnostics.iter() {
            let path = d.path().as_str();
            if (path.ends_with("elapsed_gpu")
                || path.ends_with("elapsed_cpu")
                || path.starts_with("physics/")
                || path == "entity_count")
                && let Some(value) = d.average()
            {
                trace.samples.push((now, path.to_owned(), value));
            }
        }
    }
    if let Some(t) = trace.arrival {
        if playing && now - t < 20. {
            return;
        }
        if let Ok(w) = windows.single() {
            eprintln!(
                "outbreak: {t:.4}s {}x{}",
                w.physical_width(),
                w.physical_height()
            );
        }
        for (at, path, value) in &trace.samples {
            eprintln!("sample,{:.6},{path},{value:.6}", at - t);
        }
        for (start, ms, n) in &trace.frames {
            eprintln!("frame,{:.6},{ms:.6},{n}", start - t);
        }
        trace.done = true;
        exit.write(AppExit::Success);
    } else if now > 150. {
        eprintln!("outbreak: timed out waiting for arrival");
        trace.done = true;
        exit.write(AppExit::error());
    }
}
