//! Exercise the shipped map and story with real zone, infection, spawner and
//! victory systems. Stand in for model loading and combat by consuming spawn
//! requests and removing defeated enemies at controlled times.
use super::*;
use crate::animation::animation_plugin::AnimationKey;
use crate::assets::assets_plugin::GameAssets;
use crate::facts::{
    GameStoryStore, StoryAction, StoryId, WorldFactsPlugin, actions, game_integration,
};
use crate::general::components::Health;
use crate::general::events::map_events::SpawnAlien;
use crate::general::systems::{coin_system::TeamWallet, map_systems::TileDefinitions};
use crate::map::ground::GroundHeight;
use crate::physics::prelude::Position;
use crate::player::components::{Player, PlayerDead, PlayerSlot};
use turbofacts::systems::check_stories;

fn tick(app: &mut App, seconds: f32) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(seconds));
    app.update();
}

#[test]
fn salem_waits_for_a_standing_player_then_turns_three_people_once_and_can_be_won() {
    let (map, _) =
        crate::map::text_format::load_level("assets/campaigns/gis/map_01/map_01.map").unwrap();
    let mut store = GameStoryStore::default();
    store.add_all(turbofacts::stories::base_stories());
    store.add_all(
        crate::facts::load_game_stories(crate::assets::paths::disk_path(&map.stories)).unwrap(),
    );
    let mut facts = Facts::default();
    store.activate(&mut facts);
    let mut app = App::new();
    app.add_plugins((
        turbofacts::FactsPlugin::<StoryAction>::default(),
        WorldFactsPlugin,
    ))
    .insert_resource(State::new(GameState::InGame))
    .insert_resource(store)
    .insert_resource(facts)
    .insert_resource(AlienCounter::new(80))
    .init_resource::<Time>()
    .init_resource::<GameAssets>()
    .init_resource::<TeamWallet>()
    .init_resource::<WaveManager>()
    .init_resource::<Infestation>()
    .insert_resource(GroundHeight::new(&map, 1.))
    .insert_resource(TileDefinitions::new(1., 32., 9.5, 1.))
    .insert_resource(LevelTracker {
        level_state: crate::game_state::score_keeper::LevelState::InProgress,
        ..default()
    })
    .add_message::<LoadMap>()
    .add_message::<SpawnAlien>()
    .add_systems(
        Update,
        (
            start_infestation,
            release_infestation.after(check_stories::<StoryAction>),
            actions::infect_residents,
            actions::turn_residents,
            spawners::open_spawners,
            infestation_facts,
            game_integration::derive_world_facts,
        )
            .chain(),
    );
    for resident in &map.placements {
        if resident.id.is_empty() {
            continue;
        }
        app.world_mut().spawn((
            Neighbour::default(),
            StoryId(resident.id.clone()),
            Position(Vec3::new(
                (resident.x + 1) as f32,
                0.,
                (resident.y + 1) as f32,
            )),
            hunters::CreatureAnim(AnimationKey::Idle),
            Health::full(60),
        ));
    }
    app.world_mut().write_message(LoadMap { map });
    let start = Position(Vec3::new(43., 0., 41.));
    let address = Position(Vec3::new(75., 0., 6.));
    let lead = app
        .world_mut()
        .spawn((Player, PlayerSlot(0), start, Health::full(100)))
        .id();
    let second = app
        .world_mut()
        .spawn((
            Player,
            PlayerSlot(1),
            address,
            PlayerDead::default(),
            Health::full(100),
        ))
        .id();
    tick(&mut app, 120.);
    tick(&mut app, 1.);
    assert_eq!(
        app.world().resource::<Infestation>().next_in,
        FIRST_SPAWNER_AFTER
    );
    assert_eq!(
        app.world().resource::<Facts>().try_text("Waypoint"),
        Some("fjarilstigen_74")
    );
    assert!(!app.world().resource::<Facts>().bool("Outbreak"));
    app.world_mut().entity_mut(second).remove::<PlayerDead>();
    let mut turns = vec![];
    for _ in 0..40 {
        tick(&mut app, 0.1);
        turns.extend(
            app.world()
                .resource::<Messages<SpawnAlien>>()
                .iter_current_update_messages()
                .cloned(),
        );
    }
    assert_eq!(turns.len(), 3);
    assert!(turns.iter().all(|s| s.hunts && !s.for_wave));
    assert_eq!(turns[0].position.xz(), Vec2::new(75., 5.));
    let facts = app.world().resource::<Facts>();
    assert!(facts.bool("Outbreak"));
    assert_eq!(facts.try_text("Waypoint"), Some(""));
    assert_eq!(facts.int("NeighboursAlive"), 0);
    assert_eq!(facts.int("PlayerTileX.2"), 74);
    app.world_mut().entity_mut(second).insert(start);
    tick(&mut app, 1.);
    app.world_mut().entity_mut(lead).insert(address);
    let enemy = app.world_mut().spawn(Alien).id();
    for _ in 0..32 {
        tick(&mut app, 1.);
    }
    assert_eq!(app.world().resource::<LevelTracker>().story_aliens, 3);
    let world = app.world_mut();
    let nests: Vec<_> = world
        .query_filtered::<Entity, With<Spawner>>()
        .iter(world)
        .collect();
    assert_eq!(nests.len(), 2);
    for nest in nests {
        world.despawn(nest);
    }
    for _ in 0..4 {
        tick(&mut app, 0.1);
    }
    assert!(app.world().resource::<Facts>().bool("Objective.spawners"));
    assert!(!app.world().resource::<Facts>().bool("LevelComplete"));
    app.world_mut().despawn(enemy);
    app.world_mut().resource_mut::<LevelTracker>().aliens_killed = 3;
    for _ in 0..4 {
        tick(&mut app, 0.1);
    }
    assert!(app.world().resource::<Facts>().bool("LevelComplete"));
}
