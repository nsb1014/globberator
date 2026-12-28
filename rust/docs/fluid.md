# Estimate the loads of water and air

Optional `motion fluid` estimates pressure, buoyancy and missing external force on an authored free-motion clip. It never moves the body or generates swimming/flying motion.

```sh
globberator motion fluid RECIPE --clip swim --medium water --in-place --velocity 0,0,1 --out fluid.json
globberator motion fluid RECIPE --clip fly --medium air --in-place --velocity 0,0,3
globberator motion fluid RECIPE --clip swim --medium water --in-place --flow 0,0,-0.3 --from 0.4 --to 0.8
```

The whole body is immersed in a uniform medium. Grounded intervals, including between keys, are refused; select a free interval. There is no partial immersion, wake, shielding, added mass, waterline or circulation.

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

Recorded world travel and turns are used unless replaced. For nominal speed without a recorded path supply explicit in-place velocity; speed is never silently added. The recipe scale determines metres.

Each selected interval uses midpoint posed skin (including morphs), and actual endpoint centroid velocities. For triangle area A, normal n, medium-relative velocity v and tangential component v_t, approximate force is normal `-.5*density*normal*A*dot(v,n)*abs(dot(v,n))*n` plus tangent `-.5*density*tangent*A*length(v_t)*v_t`. It works on either triangle side but can overcount overlapping/back panels; transverse pressure is **not measured lift**. Small lateral forces may be triangulation noise; compare finer clay and higher fps for rapid movement.

Buoyancy uses density × 9.81 × disjoint closed rest volume ([rig mass](mass.md)), at each bone's moving volume centre. Unknown volume/mass or animated scale can leave buoyancy unavailable even with panel loads. It does not measure changing displaced volume.

## Read it

- `pressure`, `buoyancy`: signed time-weighted mean and peak world forces (N), torques (Nm), times, vectors and power (W). Pressure separates drag/transverse force; relative pressure power dissipates, but a current can supply body power.
- `bones` and `regions`: alternative shares of the same panel loads, not additive. Bone rows also carry rest-volume buoyancy. `mass` reports kg, volume, column spread and uncertainties.
- `meanUpwardWeightShare`: upward fluid force / weight when reliable.
- `unaccounted`: extra signed translational force needed after gravity and estimated fluid force; central differences of adjacent interval COM velocities. Absent for incomplete mass/volume or insufficient intervals (including ends), not zero. No torque balance. Torque is about estimated COM or labeled vertex-average point.

`--out FILE` saves all intervals and groups. Work is bounded by geometry and intervals: shorten the range or use coarser `--voxel`. The optional [swing bake](swing.md#optional-water-or-air-loads) uses frozen reference loads; neither is coupled fluid simulation.
