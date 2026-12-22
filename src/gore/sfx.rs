//! Sound effects for the carnage. Combat/gore messages ([`DamageDealt`],
//! [`EntityDied`], [`SpawnFire`], gunfire) are translated into [`PlaySfx`] requests,
//! which pick a random sample for that kind and play it once with pitch/gain jitter,
//! capped so a big wave doesn't become white noise.
//!
//! **Asset-free until you add samples.** At startup this scans `assets/sfx/` and loads
//! every `.wav` whose name starts with a kind prefix (`hit*.wav`, `death*.wav`,
//! `gib*.wav`, `fire*.wav`, `shoot*.wav`, `bark*.wav`). No files -> silent, no errors.
//! Drop several variants per kind (e.g. `hit1.wav`, `hit2.wav`) and they'll be chosen at
//! random. Re-encode rejected wavs with `ffmpeg -i in.wav -c:a pcm_s16le out.wav`.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_seedling::prelude::{AudioSample, PlaybackSettings, SamplePlayer, Volume};

use crate::gore::components::{DamageDealt, DamageKind, EntityDied};
use crate::gore::fire::SpawnFire;

/// A category of sound effect. The prefix is matched against filenames in `assets/sfx/`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SfxKind {
    Hit,
    Death,
    Gib,
    Fire,
    Shoot,
    Bark,
    /// The despair heartbeat when a player is bleeding out (see `despair.rs`).
    Heartbeat,
}

impl SfxKind {
    const fn prefix(self) -> &'static str {
        match self {
            Self::Hit => "hit",
            Self::Death => "death",
            Self::Gib => "gib",
            Self::Fire => "fire",
            Self::Shoot => "shoot",
            Self::Bark => "bark",
            Self::Heartbeat => "heartbeat",
        }
    }

    const ALL: [Self; 7] = [
        Self::Hit,
        Self::Death,
        Self::Gib,
        Self::Fire,
        Self::Shoot,
        Self::Bark,
        Self::Heartbeat,
    ];
}

/// Request to play a one-shot sound. `gain_db` is the base level (negative = quieter).
#[derive(Message, Clone, Copy)]
pub struct PlaySfx {
    pub kind: SfxKind,
    pub gain_db: f32,
}

/// A gun went off: `WeaponProps::sound`, the pistol's without one. Any of
/// `shoot_<name>*.wav`, or any `shoot*.wav` when there is none by that name.
#[derive(Message, Clone, Debug)]
pub struct GunSound(pub Option<String>);

/// The loaded samples, grouped by kind. Empty groups are simply silent.
#[derive(Resource, Default)]
pub struct SfxBank {
    samples: HashMap<SfxKind, Vec<Handle<AudioSample>>>,
    /// The guns' by file stem without `shoot_`, in name order.
    guns: Vec<(String, Handle<AudioSample>)>,
}

/// The samples of gun `name`: `shotgun` has `shotgun`, `shotgun2`, `shotgun_far`, but not
/// `shotgunner`.
fn guns_own<'a, T>(guns: &'a [(String, T)], name: &str) -> Vec<&'a T> {
    guns.iter()
        .filter(|(stem, _)| {
            stem.strip_prefix(name)
                .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphabetic()))
        })
        .map(|(_, sample)| sample)
        .collect()
}

/// Marks a live one-shot voice so we can cap concurrency.
#[derive(Component)]
pub(crate) struct SfxVoice;

/// At most this many gore voices at once.
const MAX_VOICES: usize = 24;
const SHOT_GAIN_DB: f32 = -8.0;

/// Scan `assets/sfx/` and load whatever's there, grouped by filename prefix.
pub fn setup_sfx_bank(asset_server: Res<AssetServer>, mut commands: Commands) {
    let mut bank = SfxBank::default();

    if let Ok(entries) = std::fs::read_dir("assets/sfx") {
        let mut loaded = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            let is_wav = std::path::Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"));
            if !is_wav {
                continue;
            }
            if let Some(kind) = SfxKind::ALL
                .into_iter()
                .find(|k| lower.starts_with(k.prefix()))
            {
                let handle = asset_server.load(format!("sfx/{name}"));
                if let Some(gun) = lower
                    .strip_prefix("shoot_")
                    .and_then(|gun| gun.strip_suffix(".wav"))
                {
                    bank.guns.push((gun.to_string(), handle.clone()));
                }
                bank.samples.entry(kind).or_default().push(handle);
                loaded += 1;
            }
        }
        if loaded > 0 {
            info!("gore sfx: loaded {loaded} samples from assets/sfx/");
        }
    } else {
        // No assets/sfx dir yet — that's fine, the game just runs quiet.
    }

    bank.guns.sort_by(|a, b| a.0.cmp(&b.0));
    commands.insert_resource(bank);
}

/// Turn combat/gore messages into sound requests. Fire damage is per-tick and noisy, so
/// it's covered once by the `SpawnFire` whoosh rather than by each `DamageDealt(Fire)`.
pub fn emit_combat_sfx(
    mut damage: MessageReader<DamageDealt>,
    mut deaths: MessageReader<EntityDied>,
    mut fires: MessageReader<SpawnFire>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    for hit in damage.read() {
        if hit.kind == DamageKind::Fire || hit.lethal {
            continue; // fire handled by SpawnFire; kills handled by EntityDied
        }
        sfx.write(PlaySfx {
            kind: SfxKind::Hit,
            gain_db: -7.0,
        });
    }
    for _ in deaths.read() {
        sfx.write(PlaySfx {
            kind: SfxKind::Death,
            gain_db: -3.0,
        });
        sfx.write(PlaySfx {
            kind: SfxKind::Gib,
            gain_db: -9.0,
        });
    }
    for _ in fires.read() {
        sfx.write(PlaySfx {
            kind: SfxKind::Fire,
            gain_db: -5.0,
        });
    }
}

/// No sound effects: a playtest (`crate::playtest`) has nobody listening, and a sound's
/// voice is taken and given back on the audio thread's time, which shifts entity ids
/// between runs that should be the same.
#[derive(Resource)]
pub struct SfxOff;

/// Play requested sounds: random sample per kind, pitch/gain jitter, concurrency-capped.
pub fn play_sfx(
    off: Option<Res<SfxOff>>,
    mut msgs: MessageReader<PlaySfx>,
    mut shots: MessageReader<GunSound>,
    bank: Res<SfxBank>,
    voices: Query<(), With<SfxVoice>>,
    mut commands: Commands,
    mut seed: Local<u32>,
) {
    if off.is_some() {
        msgs.clear();
        shots.clear();
        return;
    }
    let mut live = voices.iter().count();

    let shots = shots.read().map(|GunSound(gun)| {
        let own = guns_own(&bank.guns, gun.as_deref().unwrap_or("pistol"));
        let any = || bank.samples.get(&SfxKind::Shoot).into_iter().flatten();
        let handles = if own.is_empty() { any().collect() } else { own };
        (handles, SHOT_GAIN_DB)
    });
    let others = msgs.read().map(|msg| {
        let handles = bank.samples.get(&msg.kind).into_iter().flatten();
        (handles.collect(), msg.gain_db)
    });
    let wanted: Vec<(Vec<&Handle<AudioSample>>, f32)> = shots.chain(others).collect();
    for (handles, gain_db) in wanted {
        if live >= MAX_VOICES {
            break;
        }
        if handles.is_empty() {
            continue;
        }

        *seed = seed.wrapping_add(0x9E37_79B9).wrapping_mul(2_654_435_761);
        let pick = (*seed >> 16) as usize % handles.len();
        let Some(handle) = handles.get(pick) else {
            continue;
        };
        // +/-8% pitch and +/-2 dB so repeats don't sound identical.
        let pitch = 1.0 + (f64::from((*seed >> 8) & 0xff) / 255.0 - 0.5) * 0.16;
        let gain = gain_db + (((*seed >> 20) & 0xff) as f32 / 255.0 - 0.5) * 4.0;

        commands.spawn((
            SfxVoice,
            SamplePlayer::new((*handle).clone()).with_volume(Volume::Decibels(gain)),
            PlaybackSettings::default().with_speed(pitch),
        ));
        live += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::guns_own;

    #[test]
    fn a_gun_has_its_own_sounds_and_no_others() {
        let guns = ["shotgun", "shotgun2", "shotgun_far", "shotgunner", "sniper"]
            .map(|stem| (stem.to_string(), stem));
        assert_eq!(guns_own(&guns, "shotgun"), [&"shotgun", &"shotgun2", &"shotgun_far"]);
        assert!(guns_own(&guns, "laser").is_empty());
    }
}
