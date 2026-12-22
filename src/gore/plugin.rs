//! The gore/FX layer. Registers the shared damage/death messages, the budget, and
//! the subscriber systems: blood, gibs and dismemberment, destructible-terrain rubble, fire, plus the
//! juice layer (SFX + barks).

use bevy::prelude::*;

use crate::game_state::GameState;
use crate::general::damage::apply_damage;
use crate::general::systems::health_monitor_system::health_monitor_system;
use crate::gore::barks::{
    AtrocityMeter, BarkState, bark_on_events, reset_atrocity, setup_bark_caption, tick_bark_caption,
};
use crate::gore::blood::{HitStop, bleed, end_hit_stop, hit_stop, spread_pools, setup_blood_assets, spawn_blood_on_damage};
use crate::gore::components::{DamageDealt, EntityDied, GoreBudget};
use crate::gore::despair::{DespairSettings, Heartbeat, apply_despair, despair_heartbeat};
use crate::gore::dismember::{
    Dismembered, GibSettings, cycle_gib_style, dismember_the_dead, setup_dismember_assets,
};
use crate::gore::fire::{SpawnFire, setup_fire_assets, spawn_fire_fields, tick_fire_fields};
use crate::gore::gibs::{setup_gib_assets, spawn_gibs_on_death};
use crate::gore::sfx::{GunSound, PlaySfx, emit_combat_sfx, play_sfx, setup_sfx_bank};
use crate::gore::systems::{record_last_hit, tick_ephemeral};
use crate::gore::terrain::{destroy_damaged_terrain, setup_debris_assets};

pub struct GorePlugin;

impl Plugin for GorePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DamageDealt>()
            .add_message::<EntityDied>()
            .add_message::<SpawnFire>()
            .add_message::<PlaySfx>()
            .add_message::<GunSound>()
            .add_message::<crate::gore::barks::Say>()
            .init_resource::<GoreBudget>()
            .init_resource::<HitStop>()
            .add_systems(OnExit(GameState::InGame), end_hit_stop)
            .init_resource::<crate::gore::house_fire::Buildings>()
            .init_resource::<AtrocityMeter>()
            .init_resource::<BarkState>()
            .init_resource::<DespairSettings>()
            .init_resource::<Heartbeat>()
            .init_resource::<GibSettings>()
            .init_resource::<Dismembered>()
            .add_systems(
                Startup,
                (
                    setup_blood_assets,
                    setup_gib_assets,
                    setup_dismember_assets,
                    setup_debris_assets,
                    setup_fire_assets,
                    setup_sfx_bank,
                ),
            )
            .add_systems(
                OnEnter(GameState::InGame),
                (setup_bark_caption, reset_atrocity),
            )
            .add_systems(
                Update,
                (
                    record_last_hit,
                    (spawn_blood_on_damage, bleed, spread_pools).chain(),
                    spawn_gibs_on_death,
                    cycle_gib_style,
                    destroy_damaged_terrain,
                    spawn_fire_fields,
                    crate::gore::house_fire::remember_buildings,
                    crate::gore::house_fire::catch_fire,
                    crate::gore::house_fire::burn_houses,
                    tick_fire_fields,
                    tick_ephemeral,
                    emit_combat_sfx,
                    play_sfx,
                    bark_on_events,
                    crate::gore::barks::say_lines.after(bark_on_events),
                    tick_bark_caption,
                    apply_despair,
                    despair_heartbeat,
                )
                    .run_if(in_state(GameState::InGame)),
            )
            // The corpse must still be there: after the damage lands, before the death
            // path despawns it.
            .add_systems(
                Update,
                (dismember_the_dead, hit_stop)
                    .after(apply_damage)
                    .before(health_monitor_system)
                    .run_if(in_state(GameState::InGame)),
            );
    }
}
