# See what holds it up

Optional `motion balance` estimates external loads from a finished clip and [rig mass](mass.md). Set scale/`physics` mass overrides first. Diagnoses tipping, slipping and weightless jumps; read-only, not a generator or gate.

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

`balance.png` (side/front/top): finite contacts use sampled points, not a flat hull. Black = COM/floor projection; green = support; blue = force (half creature height = body weight); red = required ground force location/missing force line. Red outside green suggests imbalance in the window.

## Put it right

Slow tip: adjust body translation relative to foot holds. Abrupt acceleration: adjust timing/lean. Running can briefly exceed support, caught by the next step. Equal-height ballistic jump: 0.4 s flight rises ~20 cm; without `riseTimes`, inspect timing/acceleration as well as height. Free swimmers/flyers lack ground support; estimate medium loads with [motion fluid](fluid.md).

## What it leaves out

Rigid per-bone flesh proxy; skin within 1% of height counts as standing (same tolerance for finite [scene surfaces](motion-environment.md#balance-on-finite-terrain), deep penetration rejected; inspect actual gap). Averaged rather than instantaneous impacts. Minimizes total push, not unique load sharing. No soft tissue, strength or coupled dynamics.
