# The ride

A level played from the roof of a car (`src/ride/`). The car drives a set route by itself, at most
`speed`; the players stand on it, look around and shoot. The map's `waves` come from up the road
and the side streets, one after another and then from the start again, until the car is there.
Every monster that has hold of the car (within 1.25 m) slows it down, to a quarter at worst; the
ones in front of it are run over. Getting there wins the level.

```
[ride]
car: packs/city/SUV.glb | speed: 3.2 | route: 0.94,52.95 4.61,54.01 ...
```

- `car`: a model in metres that drives along +Z (`packs/city/`: `Car.glb`, `Car-unqqkULtRU.glb`,
  `SUV.glb`). Drawn at half size, as the characters are half a metre tall.
- `route`: points in tiles, like the `[roads]` of the map (the base map's, on a level cut from one).
  Copy them from the road lines in `campaigns/gis/world/world.map`. Nothing on the way stops the
  car, so keep it on the roads.
- The player markers go near the start; everyone is put on the car when the level starts, and
  after a respawn.

`gis_06` ("The Way Out") is the first one: 400 m from the western edge to the southern one. Its
route is a first guess.

Not done: a player driving, a car that can break down, weapons mounted on it.
