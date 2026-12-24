# Typed motion ops

Write a movement as a few named moves on limbs, chains and bones. For the gait underneath, see
[gaits](gaits.md). For raw keys on one bone, see [bone controls](motion-controls.md).

`ops` is a list on a clip. It can stand alone, given a `length` in seconds, or sit beside `base`, `tracks` or `gait`. Each op writes local rotations on the exported bones after the bone tracks, so it shares the bone-track layer.

The time units depend on the clip:

- On a clip with a `base` or `gait`, times are cycle phase from 0 to 1.
- On a clip authored from tracks or ops, times are in seconds.
- The plan reports the units under `ops.units`.

Angles are in degrees. Positions are rest-frame recipe units: y up, z forward, x lateral.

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

- Exclusive and add ops compose on top of the base clip's rotation.
- An override replaces the base clip's rotation of the bone over its envelope, so its angles count from the rest pose.
- Two writes to one bone in overlapping windows are rejected unless one is `add`, or one is an `override` with a strictly higher priority. The error names the clip, chain, bone, both ops and the overlap:

```
motion.conflict: clip clash: chain middle_L bone middle_lower_L is written by "a" and "b" during 0.4–0.6 s; give one blend "add", or blend "override" with a higher priority
```

Raw `bone:NAME.rotation` tracks on the same bone are reported in the same way.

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
| `twist` | `chain angle distribution` | Roll about each bone's length, spread `even`, toward the `root` or toward the `tip`. |
| `reach` | `limb target iterations` | Hinge-limited CCD toward a rest-frame point. The residual is reported as a clamp. |
| `track` | `bone target aim maxDeg` | Aims a bone at a point. A request past `maxDeg` is clamped and reported. |
| `grip`, `compress`, `extend` | `limb amount unlimitedDeg` | Drives each bend joint toward its limit: the far limit, the larger-magnitude limit, or straight. Joints with no limit use `unlimitedDeg` and are reported. |
| `follow` | `chain source bone delay gain` | Delayed, damped copy of another op down a chain: bounded follow-through. |
| `swing` | `limb lift` | Lifts a limb through its bend joints. Its `footup` and `footdown` appear in the op report; the clip's footfall events come from the measured stance. |
| `plant`, `release` | `limb` | Contact checks, not a solver. Each limb's events must alternate. See [typed contacts](#typed-contacts). |
| `balance` | `swings amount chain` | Leans the spine away from the lifted side during the named swings. |
| `lock` | `chain` | Writes nothing. Keeps the chain, and the bones above it, free of secondary motion. |
| `along` | `chain path` or `keys`, `repeat cycles` | Lays a chain on a drawn curve. See [follow a curve](#follow-a-curve). |
| `hold` | `limb` or `bone`, `to at point turn` | Keeps a grip on something that moves. See [holds](holds.md). |
| `settle` | `on press tilt` | Lowers the whole body until its pads rest on the ground. See [resting a body](pads.md). |

## Follow a curve

`along` lays a tail, trunk, tentacle, neck or snake on a smooth curve through the points you
give. Without it, the same pose takes one rotation for each bone.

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

- **Placement.** The curve is moved to start at the chain's first joint, so draw it anywhere.
  It keeps the direction you drew it in, and it moves and turns with the body.
- **Use `"blend": "override"`** when the base clip also moves the chain. Otherwise the curve's bends are
  added to that motion.
- **Both sides.** A uid with two sides mirrors the path on the right. A key such as `trunk_R`
  uses it as drawn.
- **Bones keep their lengths.** A path shorter than the chain runs straight on, and
  `pastPathEnd` gives how much of the chain that is.
- **Curves need enough bones.** Bends tighter than one bone's length are cut across, and a running shape
  can jerk there. `farthestFromPath` shows how far the bones stray.
- **Limits are reported, not enforced.** A joint bent past its `bendLimits` or its authored
  `constraint` is listed under `clamps`. `limitsChecked` names the joints that
  have one. The rest weren't checked.
- **A repeat needs some length.** One that barely moves on is refused, with the number of repeats
  the chain would need.

The clip report lists each chain under `ops.paths`, with its sharpest bend, where and when. `pf rust try --clip`
returns the same rows as `curves`, with any `clamps`. These numbers
describe the op alone at full strength, before blending, holds and springs. `farthestFromPath` and
`pastPathEnd` are measured at the paths you drew, because there is no path to compare with between two keys.

## Typed contacts

When bone tracks or typed ops edit a clip, its stance is measured again on the final pose. A support counts as planted only where the base clip planted it and its contact is still on the ground. An edit can lift a support; it cannot plant one. The clip's footfall events, and every check that reads them (the audit's stance windows, the playback's plant and release samples), come from this measured stance only. Typed events are not copied in.

`plant` asserts that the baked clip holds a support from `at` until that limb's next `release`. Without a release, the hold covers the whole cycle. Every frame of the hold must be in measured stance, and the contact may drift at most 5 % of the leg length. Otherwise the build is refused with `motion.typedContact`, naming the op, the support, the time and the cause: the base clip swings the foot there, or the named ops lift it. A verified hold is listed under the clip's `typedContacts` with its height and drift. `release` only ends a hold.

## Secondary motion and locks

Spring follow-through runs after the ops and stays bounded. On a coordinated walk, each chain's blend, its peak and the limit that bound it are reported under `secondary`. It never moves a bone that an op writes or locks, nor any bone above one, because a parent's rotation would move the child. Those bones are listed as `blocked`, with the owner `typed op` or `lock`. On other looping clips, the locked bones are dropped from the spring chains and listed under `secondaryLocked`.

The whole-body correction of a coordinated walk is limited to `passBudget` passes per frame. When `budgetExhausted` is set, `residual` gives what remains: planted error, reach error and limb penetration, in recipe units.

The plan's `ops` report lists the units, the resolved order, each op's bones and window, the events, the clamps, the diagnostics and the conflicts.

To see where parts touch or go into each other, use [`motion touch`](touch.md). To move them apart, use [`motion clear`](clear.md).
