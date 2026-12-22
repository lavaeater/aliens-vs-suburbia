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

`gis_06` ("The Way Out") is the first one: 400 m from the western edge to the southern one. Its
route is a first guess.

Not done: a car that can break down, weapons mounted on it.
