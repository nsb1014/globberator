# Typed motion ops

Named moves on limbs/chains/bones. Optional [support coordination](gaits.md); raw [bone keys](motion-controls.md).

Clip `ops` list: direct rest with `length` seconds, alongside `tracks` or `supportSchedule`. Times = seconds except support phases 0–1. Angles degrees; rest-frame recipe positions (Y up, Z forward, X lateral).

## Common keys

| Key | Meaning |
| --- | --- |
| `id` | A name for conflicts, dependencies and events. Defaults to `opN`. |
| `start`, `end`, `ramp` | The active window and the fade-in and fade-out at its ends. |
| `ease` | `smooth` (default) or `linear` ramps. |
| `weight` | Scales the op (0–1). |
| `blend` | `exclusive` (default), `add` or `override`. |
| `priority` | Which override wins. |
| `after` | Op ids that must end before this op starts. Cycles are rejected. |

How the blends combine:

- Exclusive/add compose on underlying rotation; override replaces it over envelope (rest-relative angles).
- Overlapping writes (including raw `bone:NAME.rotation`) require one `add` or a strictly higher-priority `override`.

## Axes and chains

- `chain` takes:
  - a limb key (`fore_L`) or uid (`fore`, both sides);
  - `spine` or `tail`;
  - `bone:NAME`.
- `axis` takes:
  - `x`, `y`, `z`, `pitch`, `yaw` or `roll`;
  - `bend`, `side` or `twist`, which resolve per bone from the rig;
  - a vector.
- A uid mirrors world axes on the right side.

## Op kinds

| Op | Keys | Effect |
| --- | --- | --- |
| `oscillate` | `chain axis amp bias cycles\|period phase` | Sinusoidal rotation. Use a whole number of cycles on a loop, or `motion.loopSeam` warns. |
| `wave` | `+ wavelength growth` | A travelling wave down the chain. `wavelength` is in chain lengths. `growth` scales the amplitude toward the tip. |
| `twist` | `chain angle distribution` | Roll about each bone's length, spread `even`, toward the `root` or toward the `tip`; does not preserve world endpoint position or orientation by itself. |
| `reach` | `limb target iterations` | Hinge-limited CCD toward a rest-frame point. The residual is reported as a clamp. |
| `track` | `bone target aim maxDeg` | Aims a bone at a point. A request past `maxDeg` is clamped and reported. |
| `grip`, `compress`, `extend` | `limb amount unlimitedDeg` | Drives each bend joint toward its limit: the far limit, the larger-magnitude limit, or straight. Joints with no limit use `unlimitedDeg` and are reported. |
| `follow` | `chain source bone delay gain` | Delayed, damped copy of another op down a chain: bounded follow-through. |
| `swing` | `limb lift` | Lifts a limb through its bend joints. Its `footup` and `footdown` appear in the op report; the clip's footfall events come from the measured stance. |
| `plant`, `release` | `limb` | Contact checks, not a solver. Each limb's events must alternate. See [typed contacts](#typed-contacts). |
| `balance` | `swings amount chain` | Leans the spine away from the lifted side during the named swings. |
| `lock` | `chain` | Writes nothing. Keeps the chain, and the bones above it, free of secondary motion. |
| `along` | `chain path` or `keys`, `repeat cycles` | Lays a chain on a drawn curve. See [follow a curve](#follow-a-curve). |
| `hold` | `limb` or `bone`, `to at point turn` | Steers a grip, including a timed position and reachable facing via a [helper joint](holds.md#steer-position-and-facing-with-a-helper-joint). |
| `settle` | `on press tilt` | Lowers the whole body until its pads rest on the ground. See [resting a body](pads.md). |

## Follow a curve

`along` lays a chain (tail/trunk/tentacle/neck/snake) on a smooth authored curve.

```json
{"op": "along", "chain": "trunk", "blend": "override",
 "keys": [[0, [[0, 0, 0], [0, -0.35, 0.28], [0, -0.95, 0.28]]],
          [1, [[0, 0, 0], [0, 0.2, 0.42], [0, 0.42, 0.3], [0, 0.3, 0.12]]]]}
```

| Key | Meaning |
| --- | --- |
| `chain` | Two or more bones in a row: `spine`, a limb, or a list of bones. |
| `path` | The curve, as `[x, y, z]` points in recipe units. |
| `keys` | Curves over time, as `[time, points]`, instead of one `path`. Each can have its own number of points. Between two keys, each joint eases from one bend to the next. |
| `repeat` | `true` starts the path over from where it ends, for as long as the chain needs. |
| `cycles` | With `repeat`, how many times the shape runs from the chain's root to its tip while the op lasts. Negative runs it the other way. A whole number closes a loop. |

A slither is one wave that repeats:

```json
{"op": "along", "chain": "tail", "blend": "override", "repeat": true, "cycles": 1,
 "path": [[0, 0, 0], [0.22, 0, -0.25], [0, 0, -0.5], [-0.22, 0, -0.75], [0, 0, -1]]}
```

- Translated to first joint, keeps authored direction, moves/turns with body.
- `"blend":"override"` replaces underlying bends; otherwise adds.
- Paired UID mirrors right path; explicit `trunk_R` uses drawn path.
- Fixed bone lengths; short path extends straight (`pastPathEnd`).
- Bends tighter than a bone are cut across, may jerk (`farthestFromPath`).
- Limits reported only: `clamps` past `bendLimits`/`constraint`; `limitsChecked` tells which, rest unchecked.
- Too-short repeated path refused, with required repeats.

`ops.paths` (try `--clip`: `curves`) reports sharpest bend/location/time, op alone before blend/holds/springs.

## Typed contacts

These assert contact rather than steer a foot; use [holds](holds.md) for placement. Footfall events come from the finished clip.

`plant` says that a foot must stay down from `at` until that limb's next `release`, or for the whole cycle. The build is
refused with `motion.typedContact` if the foot lifts, or drifts over 5% of the leg's length. The error names the time and
what lifts it.

## Secondary motion and locks

Springs after ops; don't move written/locked bones or ancestors. `secondary.blocked` and retained spring amount.

To see where parts touch or go into each other, use [`motion touch`](touch.md). To move them apart, use [`motion clear`](clear.md).
