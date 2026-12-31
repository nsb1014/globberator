# Estimate the loads of water and air

Optional `motion fluid` estimates pressure, buoyancy and missing force for free motion. It does not generate motion. Only uniform, full immersion is supported. Any grounded interval, including between keys, is refused. There is no waterline, partial immersion, wake, shielding, added mass or circulation.

```sh
globberator motion fluid RECIPE --clip swim --medium water --in-place --velocity 0,0,1 --out fluid.json
```

## Set the medium and the journey

- `--medium water|air` is required. Illustrative `--density` values are 1000 and 1.225 kg/m³ respectively; 0 disables loads.
- `--normal` defaults to 1 and `--tangent` to 0.01. Both are dimensionless, not measured constants.
- `--flow` gives world medium velocity in m/s (default 0,0,0).
- `--in-place` replaces travel and turns, retaining local tracks. With it, `--velocity` explicitly gives body velocity in m/s (default 0,0,0). Nominal speed without a path requires explicit velocity; it is never added implicitly.
- `--columns` defaults to 120 for rest volume (range 20–400). `--from` and `--to` select seconds in the clip (default whole clip). `--voxel` uses recipe units. Scale converts units to metres.

The solver uses midpoint posed skin including morphs, and endpoint centroid velocities. For area A, normal n, relative velocity v and tangent v_t, force is:

`-.5*density*normal*A*dot(v,n)*abs(dot(v,n))*n - .5*density*tangent*A*length(v_t)*v_t`.

Both triangle sides are considered. Overlap and back panels may overcount. Transverse force is not measured lift; small lateral noise may improve with finer clay or a higher frame rate.

Buoyancy is density × 9.81 × disjoint closed rest volume, at moving bone volume centres ([rig mass](mass.md)). Unknown volume or mass, or animated scale, may prevent buoyancy even when panel loads are available. Displaced volume does not change.

## Read it

- `pressure`, `buoyancy`: signed time-weighted means, peaks and times in world newtons, newton-metres and watts. Pressure distinguishes drag and transverse force. Relative power dissipates, but a current can supply power.
- `bones`, `regions`: alternative shares of panel loads, not additive. Bone rows include buoyancy. `mass` reports kg, volume, column spread and uncertainty.
- `meanUpwardWeightShare`: upward fluid force divided by weight, when reliable.
- `unaccounted`: extra translational force after gravity and fluid, using central differences of adjacent centre-of-mass velocities. This is absent, not zero, at endpoints, with insufficient intervals or if mass or volume is unknown. There is no torque balance; torque is about the estimated centre of mass or labeled vertex average.

`--out FILE` retains all intervals and groups. [Swing](swing.md#optional-water-or-air-loads) uses frozen reference loads, not coupled fluid dynamics.
