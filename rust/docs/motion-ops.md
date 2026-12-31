# Typed motion ops

A clip's `ops` list uses its length in seconds for direct-rest motion, or phase from 0 to 1 for a supportSchedule. Angles are degrees and rest positions use recipe coordinates: X lateral, Y up, Z forward. See [tracks](motion-controls.md).

## Common keys

- `id` names an op for conflicts, dependencies and events (default opN).
- `start` and `end` define its active window. `ramp` fades both ends. `ease` is smooth by default or linear.
- `weight` is 0–1. `blend` is exclusive by default, add or override. `priority` chooses the winning override.
- `after` names op IDs that must end first. Cycles are refused.

Exclusive and add compose on underlying rotation. Override replaces it with rest-relative motion over the envelope. Overlapping writes, including raw rotation tracks, require add or a strictly higher-priority override.

## Axes and chains

`chain` accepts a limb key, UID (both sides), spine, tail or bone:NAME. `axis` accepts x, y, z, pitch, yaw, roll, a vector, or bend, side and twist resolved per bone. A UID mirrors world axes on the right.

## Op kinds

| Op | Keys | Effect |
|---|---|---|
| oscillate | chain axis amp bias cycles\|period phase | Sinusoid; use whole cycles for a loop or motion.loopSeam warns. |
| wave | + wavelength growth | Wavelength in chain lengths; growth scales tip amplitude. |
| twist | chain angle distribution | Rolls along length, distribution even, root or tip. Does not preserve endpoints. |
| reach | limb target iterations | Hinge-limited CCD to rest target; reports residual as clamp. |
| track | bone target aim maxDeg | Points toward target; beyond maxDeg clamps and reports. |
| grip/compress/extend | limb amount unlimitedDeg | Drives far bend limit, larger-magnitude limit or straight, respectively. Unbounded joints use unlimitedDeg and are reported. |
| follow | chain source bone delay gain | Delayed, damped copy of an op down a chain. |
| swing | limb lift | Lifts using bends; op reports footup/down, clip events use finished stance. |
| plant/release | limb | Alternating contact checks ([below](#typed-contacts)). |
| balance | swings amount chain | Spine leans away from lifted side during named swings. |
| lock | chain | No writes; keeps chain and ancestors free of secondary motion. |
| along | chain path or keys, repeat cycles | [Curve](#follow-a-curve). |
| hold | limb or bone, to at point turn | [Grip and facing](holds.md). |
| settle | on press tilt | Lowers body to [pads](pads.md). |

## Follow a curve

`{"op":"along","chain":"trunk","blend":"override","keys":[[0,[[0,0,0],[0,-0.35,0.28],[0,-0.95,0.28]]],[1,[[0,0,0],[0,0.2,0.42],[0,0.42,0.3],[0,0.3,0.12]]]]}`

`chain` needs at least two consecutive bones: spine, a limb or a list. `path` takes [x,y,z] points in recipe units. Alternatively, `keys` uses [time,points] with possibly different point counts; joints ease between bends. `repeat:true` repeats the path as needed. `cycles` is the number of times the shape travels from root to tip over the op; negative reverses travel and an integer closes a loop.

The curve translates to the first joint, keeping direction, and follows the body. Override replaces underlying bends, otherwise adds. A paired UID mirrors the right path; an explicit _R uses the drawn path. Bone lengths are fixed. A short path extends straight (`pastPathEnd)); tight bends cut across (`farthestFromPath`). Limits are reported only: `clamps` past bendLimits or constraint, and `limitsChecked` coverage. Too-short repeats are refused with required repeats.

`ops.paths` (try --clip reports `curves`) gives the sharpest bend, location and time of the op before blending, holds and springs.

## Typed contacts

A plant asserts contact from `at` until next release or across the whole cycle. It does not solve placement ([holds](holds.md)). The build refuses with `motion.typedContact` if the foot lifts or drifts more than 5% of leg length, giving time and cause. Footfalls come from the finished clip.

## Secondary motion and locks

Springs run after ops and do not move written or locked bones or ancestors. The report gives `secondary.blocked` and the retained spring amount. [Motion touch](touch.md) measures contact, and [motion clear](clear.md) corrects overlap.
