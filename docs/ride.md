# The ride

A level played from the roof of a car (`src/ride/`). With `driver: player`
one player drives and arrows on the road show the way; without it the car drives the route by itself.
`speed` is the most it does. The others stand on it, look around and shoot. The map's `waves` come from up the road
and the side streets, one after another and then from the start again, until the car is there.
Every monster that has hold of the car (within 1.25 m) slows it down, to a quarter at worst; the
ones in front of it are run over. Getting there wins the level.

```
[ride]
car: packs/city/SUV.glb | speed: 5.5 | driver: player | route: 0.94,52.95 4.61,54.01 ...
```

- `car`: a model in metres that drives along +Z (`packs/city/`: `Car.glb`, `Car-unqqkULtRU.glb`,
  `SUV.glb`). Drawn at half size, as the characters are half a metre tall.
- `route`: points in tiles, like the `[roads]` of the map (the base map's, on a level cut from one).
  Copy them from the road lines in `campaigns/gis/world/world.map`. Nothing on the way stops
  the car when it drives itself, so keep it on the roads.
- `driver: player` (`src/ride/wheel.rs`): the walk controls steer, the car turns to where the stick
  points and goes there; straight back is reverse. Player 1 starts, and the driver's Interact (E /
  Circle) hands the wheel to the next player; so does going down. The driver can't fire unless they
  are alone. Walls, trees and houses stop the car, grass slows it. Within 4 m of the route's end it
  has made it. Leave `driver:` out (and set `speed: 3.2`) to go back to the car driving itself.
- The player markers go near the start; everyone is put on the car when the level starts, and
  after a respawn.

## Salem finale

The sixth and final level of the default GIS campaign, “The Way Out”,
uses the player-driven SUV. The 318 m route runs from the western edge
to the southern exit. The car idles for four seconds at the start.

```sh
cargo run -- --play --campaign gis --level 6
cargo run -- --play --campaign gis --level 6 --players 2
cargo run -- --demo --campaign gis --level 6 --seed 42
```

The two-player shortcut uses the keyboard and a gamepad. In demo mode
the solo player follows the road while aiming independently at hunters.
The demo replays the level after the result card.

For a quick geometry check run `cargo test the_salem_finale`. This drives
the SUV against the composed map at 20 Hz without enemies. For a live
playtest check that the driver and arrows stay in view, hand off the wheel
with Interact, then reach the southern exit and check the victory card.

Not done: a car that can break down, weapons mounted on it.
