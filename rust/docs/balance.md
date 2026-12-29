# See what holds it up

Use optional `motion balance` to diagnose why an authored pose tips, slips, or a jump feels weightless. It estimates external loads from the finished clip and [rig mass](mass.md); set the creature's scale and any `physics` mass overrides first. It changes nothing and is not a motion generator or pass/fail gate.

```sh
globberator motion balance RECIPE --clip walk --out DIR
globberator motion balance RECIPE --clip climb --held arm_L,arm_R@0.4-1.2 --out DIR
```

| Option | Meaning |
| --- | --- |
| `--held` | External support by limb end or bone; `NAME@0.4-1.2` limits it to those seconds. Existing scene [holds](holds.md) count already; a foot on a finite scene surface counts as push-only standing, not a grip. |
| `--friction` | Dimensionless friction coefficient, default 0.5; 0 slides, 1 is high grip. |
| `--over` | Averaging window in seconds, default about 0.1 for a 1 m creature, shorter for smaller bodies. Smaller windows show sharper impacts and more clip jitter. |
| `--voxel` | Clay size override in recipe units. |

## Read the answer

| Field | Meaning |
| --- | --- |
| `heldUpBy` | Weight share held by ground, external holds, or nothing. |
| `missing` | Unaccounted force (N) and torque (Nm), with times; vectors are left, up, forward. |
| `support` | Share of frames supported, and where contact changes within the window. Brief touches/grips count as one frame. |
| `air` | Unsupported intervals and COM acceleration error relative to ballistic motion (m/s²). 9.81 means hanging still. `riseTimes` scales the rise above the departure-to-landing line if height alone can fix it. |
| `footing` | On flat ground only: worst signed distance from the effective support area; negative is outside, with direction `toward`. `pastItsFeet` lists excursions beyond 2% of height. Support includes feet down during the averaging window, not just one instant; see `feetChange`. |
| `gripNeeded` | Required friction at the strongest tangent push (scene: when contact normals are common); above the stated coefficient suggests slip. |
| `sceneSupport` | Finite-surface contact counts, actual height ranges, deeply intersecting regions, matched-sample local slip and maximum near-skin gap. No data is reported as null. |
| `carries` | Each foot/grip's peak force, time and mean weight share. |
| `joints` | Peak joint torque (Nm); top 12 plus all in report.json. Missing external loads leave it unknown; `jointsAt` reports coverage. |
| `next` | Suggestions, not prescribed fixes. |

In `balance.png` (side/front/top), finite scene contacts are marked at their actual sampled points rather than a flat hull; black is COM and its floor projection, green is support, blue is force (half creature height for its whole weight), and red is required ground force location or a missing force line. Red outside green suggests imbalance within that window.

## Put it right

For a slow tipping pose, adjust body translation relative to the authored foot holds; for abrupt acceleration, adjust timing/lean. A running animal can briefly lean outside its support and catch itself with the next step. A ballistic jump with equal departure and landing heights and 0.4 s flight rises about 20 cm; without `riseTimes`, inspect timing and acceleration, not just height. A free swimmer/flyer correctly has no ground support; use [motion fluid](fluid.md) to estimate medium loads separately.

## What it leaves out

The proxy treats each bone's assigned flesh as rigid, counts skin within 1% of height as standing (finite [scene surfaces](motion-environment.md#balance-on-finite-terrain) use the same size-relative tolerance and reject deep penetration; check the reported gap rather than assuming exact contact), and averages impacts rather than resolving instantaneous forces. Feet can share weight many ways; the solution minimizes total push, not a unique measurement of load sharing. It does not model soft tissue, strength, or coupled dynamics.
