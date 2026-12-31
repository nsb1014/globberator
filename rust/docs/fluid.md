# Estimate the loads of water and air

Optional `motion fluid`: estimates pressure, buoyancy and missing external force on a free-motion clip; no motion generation.

```sh
globberator motion fluid RECIPE --clip swim --medium water --in-place --velocity 0,0,1 --out fluid.json
globberator motion fluid RECIPE --clip fly --medium air --in-place --velocity 0,0,3
globberator motion fluid RECIPE --clip swim --medium water --in-place --flow 0,0,-0.3 --from 0.4 --to 0.8
```

Uniform whole-body immersion; grounded intervals (including between keys) refused. No partial immersion, wake, shielding, added mass, waterline or circulation.

## Set the medium and the journey

| Option | Default | Meaning |
| --- | --- | --- |
| `--medium water\|air` | required | illustrative densities 1000/1.225 kg/m³ |
| `--density` | by medium | kg/m³; 0 disables loads |
| `--normal`, `--tangent` | 1, 0.01 | dimensionless pressure/resistance coefficients, not measured animal constants |
| `--flow X,Y,Z` | 0,0,0 | world medium velocity, m/s |
| `--in-place` | off | replace recorded external journey, retain local bone tracks including translations |
| `--velocity X,Y,Z` | 0,0,0 | explicit external body velocity (m/s), with in-place |
| `--columns` | 120 | rest-volume measurement (20–400) |
| `--from`, `--to` | whole clip | selected time interval in seconds |
| `--voxel` | recipe | clay size in recipe units |

Uses recorded travel/turns unless replaced. Nominal speed without a path requires explicit in-place velocity; never implicitly added. Recipe scale determines metres.

Each interval uses midpoint posed skin (incl. morphs), endpoint centroid velocities. Triangle area A, normal n, relative velocity v, tangent v_t: force is normal `-.5*density*normal*A*dot(v,n)*abs(dot(v,n))*n` plus tangent `-.5*density*tangent*A*length(v_t)*v_t`. Both triangle sides; overlapping/back panels may overcount. Transverse pressure ≠ measured lift. Small lateral forces may be triangulation noise; compare finer clay/higher fps for rapid motion.

Buoyancy = density × 9.81 × disjoint closed rest volume ([rig mass](mass.md)) at each bone's moving volume centre. Unknown volume/mass or animated scale may leave it unavailable despite panel loads. Not changing displaced volume.

## Read it

- `pressure`, `buoyancy`: signed time-weighted mean and peak world forces (N), torques (Nm), times, vectors and power (W). Pressure separates drag/transverse force; relative pressure power dissipates, but a current can supply body power.
- `bones` and `regions`: alternative shares of the same panel loads, not additive. Bone rows also carry rest-volume buoyancy. `mass` reports kg, volume, column spread and uncertainties.
- `meanUpwardWeightShare`: upward fluid force / weight when reliable.
- `unaccounted`: extra signed translational force needed after gravity and estimated fluid force; central differences of adjacent interval COM velocities. Absent for incomplete mass/volume or insufficient intervals (including ends), not zero. No torque balance. Torque is about estimated COM or labeled vertex-average point.

`--out FILE`: all intervals/groups. Bound work by shorter range/coarser `--voxel`. [Swing bake](swing.md#optional-water-or-air-loads) uses frozen reference loads; neither is coupled fluid simulation.
