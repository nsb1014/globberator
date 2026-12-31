# Estimate the loads of water and air

Optional `motion fluid`: free-motion pressure/buoyancy/missing force, not generator. Uniform full immersion only; any grounded interval refused incl. between keys. No waterline/partial immersion/wake/shielding/added mass/circulation.

```sh
globberator motion fluid RECIPE --clip swim --medium water --in-place --velocity 0,0,1 --out fluid.json
```

## Set the medium and the journey

- `--medium water|air` required; illustrative `--density` 1000/1.225 kg/m³, 0 disables.
- `--normal`=1, `--tangent`=.01 dimensionless, not measured constants.
- `--flow`=0,0,0 world medium m/s; `--in-place` replaces travel/turns, retains local tracks; `--velocity`=0,0,0 explicit body m/s with in-place. Nominal speed without path requires explicit velocity; never add implicitly.
- `--columns`=120 rest volume (20–400); `--from`/`--to`=whole clip seconds; `--voxel` recipe units. Scale→metres.

Midpoint posed skin incl. morphs, endpoint centroid velocities. Area A, normal n, relative velocity v, tangent v_t: force `-.5*density*normal*A*dot(v,n)*abs(dot(v,n))*n - .5*density*tangent*A*length(v_t)*v_t`. Both triangle sides; overlap/back panels may overcount; transverse ≠ lift, lateral noise: finer clay/higher fps. Buoyancy density×9.81×disjoint closed rest volume at moving bone volume centres ([rig mass](mass.md)); unknown volume/mass/animated scale may prevent, even with panel loads. No changing displacement.

## Read it

- `pressure`, `buoyancy`: signed time-weighted means/peaks/times, world N/Nm/W; pressure drag/transverse split, relative power dissipates, current can supply power.
- `bones`/`regions`: alternative panel shares, not additive; bones include buoyancy; `mass`: kg/volume/column spread/uncertainty. `meanUpwardWeightShare`: upward/weight when reliable.
- `unaccounted`: extra translational force after gravity/fluid, adjacent COM velocity central difference; absent (not 0) at ends/insufficient intervals or mass/volume unknown. No torque balance; torque about COM or labeled vertex average.

`--out FILE` all intervals/groups. [Swing](swing.md#optional-water-or-air-loads) frozen reference loads, not coupled fluid dynamics.
