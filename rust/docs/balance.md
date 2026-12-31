# See what holds it up

Optional external-load estimate from finished clip and [rig mass](mass.md), using scale and `physics` overrides. Read-only.

```sh
globberator motion balance RECIPE --clip climb --held arm_L,arm_R@0.4-1.2 --out DIR
```

`--held NAME[@start-end]`: limb end/bone external support, seconds; scene [holds](holds.md) already count, finite-surface feet push only. `--friction`: dimensionless 0=slide, 1=high grip, default .5. `--over`: averaging seconds (default ~.1 at 1 m, less for smaller bodies); shorter reveals impacts/jitter. `--voxel`: recipe units.

## Read the answer

- `heldUpBy`: weight share ground/holds/nothing; `missing`: force N/torque Nm, left/up/forward and times.
- `support`: supported frame share/contact changes (brief touches/grips count one frame); `air`: unsupported intervals, COM ballistic acceleration error m/s² (9.81=hanging still); `riseTimes` scales rise above departure→landing line when height alone suffices.
- `footing`: flat-ground signed distance to effective support, negative outside, `toward` direction; `pastItsFeet` >2% height. Window-union feet; `feetChange`. `gripNeeded`: required friction at strongest tangent push (scene common normals); above coefficient suggests slip.
- `sceneSupport`: finite contact count/height/intersections, adjacent-sample local slip, max near-skin gap; absent=null.
- `carries`: peak force/time/mean weight share per grip/foot; `joints`: peak torque Nm (top 12, all in report.json), unknown without external loads; coverage `jointsAt`. `next`: suggestions.
- `balance.png` side/front/top uses sampled finite points, not flat hull: black COM/projection, green support, blue force (½ height=weight), red required force point/missing-force line; outside green suggests imbalance.

## Put it right

For airborne medium loads, see [motion fluid](fluid.md).

## What it leaves out

Rigid bone flesh proxy, standing skin within 1% height (also [finite scenes](motion-environment.md#balance-on-finite-terrain); reject deep penetration, inspect gap); averaged loads, minimum total push not unique sharing. No tissue/strength/coupled dynamics.
