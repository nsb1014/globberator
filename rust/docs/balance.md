# See what holds it up

Optional external-load estimate from a finished clip and [rig mass](mass.md), using scale and `physics` overrides. Read-only.

```sh
globberator motion balance RECIPE --clip climb --held arm_L,arm_R@0.4-1.2 --out DIR
```

- `--held NAME[@start-end]` adds external support at a limb end or bone. Times are in seconds. Scene [holds](holds.md) already count; feet on finite surfaces can only push.
- `--friction` is dimensionless (default 0.5); 0 slides, 1 is high grip.
- `--over` is the averaging window in seconds (default about 0.1 for a 1 m creature, less for smaller bodies). Shorter windows reveal impacts and jitter.
- `--voxel` uses recipe units.

## Read the answer

- `heldUpBy`: shares of weight held by ground, holds or nothing.
- `missing`: unaccounted force (newtons) and torque (newton-metres), with times. Vector components are left, up and forward.
- `support`: supported frame share and contact changes. Brief touches and grips count as one frame.
- `air`: unsupported intervals and COM ballistic acceleration error (m/s²). An error of 9.81 means hanging still. `riseTimes` scales the rise above the departure-to-landing line if height alone can fix the error.
- `footing`: signed distance to the effective support area on flat ground. Negative is outside; `toward` gives direction. `pastItsFeet` lists excursions exceeding 2% of body height. Support includes all feet down during the window; `feetChange` reports changes.
- `gripNeeded`: required friction at the strongest tangent push (on a scene, where normals are common). Values above the coefficient suggest slip.
- `sceneSupport`: finite contact counts, heights, intersections, local slip between adjacent samples and maximum skin gap. Absent data is null.
- `carries`: peak force, time and mean weight share for each grip or foot.
- `joints`: peak joint torque (newton-metres). Top 12 are shown; all are in report.json. Missing external loads leave it unknown; `jointsAt` reports coverage. `next` gives suggestions.

`balance.png` shows side, front and top views. It uses sampled finite-surface points, not a flat hull. Black represents the centre of mass and its projection; green is support; blue is force (half creature height represents body weight); red marks the required force location or missing-force line. Red outside green suggests imbalance.

## Put it right

For airborne medium loads, see [motion fluid](fluid.md).

## What it leaves out

Uses rigid proxies for bone flesh. Skin within 1% of body height counts as standing, including [finite scenes](motion-environment.md#balance-on-finite-terrain); deep penetration is rejected, so inspect the actual gap. It averages the loads and minimizes total push, not unique load sharing. There is no tissue, strength or coupled dynamics.
