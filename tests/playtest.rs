//! A seeded bot plays the game headless while bevy_playtest's oracles watch: NaN transforms,
//! runaway geometry, a frozen world, panics, ERROR logs (`docs/bevy-playtest.md`).
//!
//! Each test launches the game binary (built with the `playtest` feature) on a scenario in
//! `tests/playtest/`; the game's arguments come from the `.args` file next to it (`main.rs`,
//! `playtest_args`). The report of each run is kept in `target/playtest/<scenario>.json`.
//! Slow, so ignored by default:
//!
//! `cargo test --features playtest --test playtest -- --ignored --test-threads=1`
#![cfg(feature = "playtest")]

use bevy_playtest::battery;
use bevy_playtest::enums::PlaytestStatus;

/// The game's binary: `PLAYTEST_GAME`, a copy of it, so building can go on during a run
/// (a build without the `playtest` feature replaces the usual one).
fn game() -> String {
    std::env::var("PLAYTEST_GAME")
        .unwrap_or_else(|_| env!("CARGO_BIN_EXE_aliens-vs-suburbia").to_string())
}

/// Runs `scenario` (a file stem in `tests/playtest/`, or `battery` for the built-in one),
/// keeps the report and fails with the findings unless the run passed.
fn play(scenario: &str) {
    let path = if scenario == battery::BUILTIN_BATTERY {
        scenario.to_string()
    } else {
        format!(
            "{}/tests/playtest/{scenario}.json",
            env!("CARGO_MANIFEST_DIR")
        )
    };
    let report = match battery::run(&game(), &path) {
        Ok(report) => report,
        Err(e) => panic!("{scenario}: the run did not happen: {e}"),
    };
    keep(scenario, &report);
    assert!(
        report.status == PlaytestStatus::Pass,
        "{}",
        report.findings_summary(&path)
    );
}

/// Saves `report` as `target/playtest/<name>.json`.
fn keep(name: &str, report: &bevy_playtest::state::PlaytestReport) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/playtest");
    let kept = std::fs::create_dir_all(&dir)
        .map_err(|e| e.to_string())
        .and_then(|()| serde_json::to_string_pretty(report).map_err(|e| e.to_string()))
        .and_then(|json| {
            std::fs::write(dir.join(format!("{name}.json")), json).map_err(|e| e.to_string())
        });
    if let Err(e) = kept {
        eprintln!("{name}: report not kept: {e}");
    }
    // For CI dashboards (.github/workflows/playtest.yml).
    let junit =
        bevy_playtest::junit::reports_to_junit(&[(name.to_string(), report.clone())], "playtest");
    if let Err(e) = std::fs::write(dir.join(format!("{name}.junit.xml")), junit) {
        eprintln!("{name}: JUnit report not kept: {e}");
    }
}

/// The zero-config battery: no arguments, so the bot starts at the menu and explores.
#[test]
#[ignore = "launches the game headless for a while"]
fn menu_battery() {
    play(battery::BUILTIN_BATTERY);
}

/// `--smoke` drives towers, kills, blasts and throws itself; the bot only watches.
#[test]
#[ignore = "launches the game headless for a while"]
fn smoke() {
    play("smoke");
}

/// Level 1 of the default campaign, with the match's own keys (no Escape: the pause menu
/// stops the world on purpose).
#[test]
#[ignore = "launches the game headless for a while"]
fn level_01() {
    play("level_01");
}

/// Level 1 twice from the same seed: the per-frame fingerprints must match, or the report
/// names the first frame where the runs part.
#[test]
#[ignore = "launches the game headless for a while"]
fn replay_level_01() {
    play("replay_level_01");
}

/// Splitmix64: the campaign runs' key presses, from a seed.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE5_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A scripted player for `frames` frames, the same for the same seed: walks (held move keys),
/// fires in bursts, switches weapons, throws, uses its ability, reloads, and presses Enter
/// every 45 frames (crawls, the intermission card). Escape is left out: the pause menu stops
/// the world on purpose, and `frozen_world` would call that a hang.
fn scripted_player(seed: u64, frames: u64) -> serde_json::Value {
    const KEYS: [(&str, u64, u64); 14] = [
        // (key, weight, longest hold in frames)
        ("KeyW", 6, 90),
        ("KeyA", 6, 90),
        ("KeyS", 6, 90),
        ("KeyD", 6, 90),
        ("Space", 8, 60),
        ("KeyR", 1, 1),
        ("Digit1", 1, 1),
        ("Digit2", 1, 1),
        ("Digit3", 1, 1),
        ("KeyG", 1, 1),
        ("KeyQ", 1, 1),
        ("KeyE", 1, 20),
        ("KeyF", 1, 1),
        ("KeyB", 1, 1),
    ];
    let total: u64 = KEYS.iter().map(|k| k.1).sum();
    let mut presses = Vec::new();
    let mut state = seed;
    let mut next = || {
        state = mix(state);
        state
    };
    let mut held_until: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
    let mut frame = 20;
    while frame < frames {
        let mut pick = next() % total;
        let Some(&(key, _, longest)) = KEYS.iter().find(|k| {
            let hit = pick < k.1;
            pick = pick.saturating_sub(k.1);
            hit
        }) else {
            break;
        };
        let hold = 1 + next() % longest;
        // A key still held from its last press isn't pressed again (it wouldn't register).
        let free = held_until.get(key).is_none_or(|&until| until < frame);
        if free {
            presses.push(serde_json::json!({ "frame": frame, "key": key, "hold_frames": hold }));
            held_until.insert(key, frame + hold);
        }
        frame += 3 + next() % 12;
    }
    presses.extend(
        (30..frames)
            .step_by(45)
            .map(|f| serde_json::json!({ "frame": f, "key": "Enter" })),
    );
    serde_json::json!({ "type": "synthetic_keyboard", "seed": seed, "key_presses": presses })
}

/// How many levels a campaign has: its `map:` lines (`assets/campaigns/<name>/campaign.ron`).
fn level_count(campaign: &str) -> usize {
    let path = format!(
        "{}/assets/campaigns/{campaign}/campaign.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).map_or(0, |text| {
        text.lines()
            .filter(|l| l.trim_start().starts_with("map:"))
            .count()
    })
}

/// Every level of every campaign: a scripted player plays it for 30 s of level time, then
/// it is won (`--win-after`), so the run goes on through the intermission card into the next
/// level. Scenarios are written to `target/playtest/scenarios/`; reports to
/// `target/playtest/<campaign>_<level>.json`. All levels run, then the failures are listed.
/// `PLAYTEST_ONLY=gis_01,gis_04` runs only those, for splitting the list over a few
/// processes.
#[test]
#[ignore = "launches the game headless once per campaign level (minutes)"]
fn campaigns() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("target/playtest/scenarios");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        panic!("{}: {e}", dir.display());
    }
    let mut campaigns: Vec<String> = std::fs::read_dir(root.join("assets/campaigns"))
        .map_or_default(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().join("campaign.ron").is_file())
                .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                .collect()
        });
    campaigns.sort();
    assert!(!campaigns.is_empty(), "no campaigns found");

    // The rules every match keeps (`tests/playtest/match_invariants.json`).
    let invariants: serde_json::Value = std::fs::read_to_string(root.join("tests/playtest/match_invariants.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| panic!("tests/playtest/match_invariants.json does not read"));

    let only = std::env::var("PLAYTEST_ONLY").ok();
    let mut failures = Vec::new();
    for campaign in &campaigns {
        let levels = level_count(campaign);
        for level in 1..=levels {
            let name = format!("{campaign}_{level:02}");
            if only.as_ref().is_some_and(|o| !o.split(',').any(|n| n == name)) {
                continue;
            }
            let seed = 1000 + level as u64;
            // The last level's win goes to the victory card and back to the main menu at
            // about 35 s, and the menu stands still: `frozen_world` would call that a hang. So
            // that run stops at 40 s and allows 8 s of stillness.
            let last = level == levels;
            let secs: u64 = if last { 40 } else { 50 };
            let frames = secs * 60;
            let mut scenario = serde_json::json!({
                "name": name,
                "bot": scripted_player(seed, frames),
                "duration_s": secs as f32,
                "invariants": invariants,
            });
            if last {
                scenario["liveness"] = serde_json::json!({ "timeout_s": 8.0 });
            }
            let json = dir.join(format!("{name}.json"));
            let written = serde_json::to_string_pretty(&scenario)
                .map_err(|e| e.to_string())
                .and_then(|text| std::fs::write(&json, text).map_err(|e| e.to_string()))
                .and_then(|()| {
                    std::fs::write(
                        dir.join(format!("{name}.args")),
                        format!(
                            "--play --campaign {campaign} --level {level} --no-intro --win-after 30"
                        ),
                    )
                    .map_err(|e| e.to_string())
                });
            if let Err(e) = written {
                panic!("{name}: scenario not written: {e}");
            }
            let path = json.to_string_lossy().into_owned();
            match battery::run(&game(), &path) {
                Ok(report) => {
                    keep(&name, &report);
                    if report.status == PlaytestStatus::Pass {
                        eprintln!("{name}: pass");
                    } else {
                        failures.push(report.findings_summary(&path));
                    }
                }
                Err(e) => failures.push(format!("{name}: the run did not happen: {e}")),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Level 1 for two: the keyboard player and a pad (`--players 2`), the pad walking with the
/// left stick, aiming with the right, firing with R2 (`assign_gamepads`, the twin-stick path).
#[test]
#[ignore = "launches the game headless for a while"]
fn coop_level_01() {
    play("coop_level_01");
}

/// Level 1 from five seeds (two at a time), gated by `tests/playtest/bevy_playtest.issues.json`:
/// a finding already in the file as an open issue passes with a note, a new one fails. Run
/// with `BEVY_PLAYTEST_UPDATE_ISSUES=1` to record what it finds as open issues (then fix them,
/// or leave them open with a note on why).
#[test]
#[ignore = "launches the game headless five times"]
fn sweep_level_01() {
    use bevy_playtest::sweep::{SweepConfig, run_sweep_and_gate};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut config = SweepConfig::new(game())
        .scenario(root.join("tests/playtest/level_01.json").to_string_lossy())
        .seeds(vec![42, 43, 99, 1234, 2718])
        .parallel(2)
        .issues(root.join("tests/playtest/bevy_playtest.issues.json"));
    // Only there to catch a hang. One run alone takes about 3 minutes on a warm laptop, two at
    // a time more than the default 5.
    config.timeout_secs = 900;
    let report = run_sweep_and_gate(&config);
    let dir = root.join("target/playtest");
    if let Ok(json) = serde_json::to_string_pretty(&report) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("sweep_level_01.json"), json);
    }
}
