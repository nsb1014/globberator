# Motion capability, gaits, typed ops and audits

This page covers four things:

- what the engine finds it can move on a rig,
- how each clip is routed,
- the typed operations that author or restyle a clip,
- the checks that read the exported GLB back.

For raw per-bone keys see [direct bone controls](motion-controls.md).

## See what a rig can do: `motion plan`

```sh
pf rust motion plan RECIPE [--clips a,b] [--strict]
```

The plan has two parts:

- `capability` describes the rig.
  - `chains`: each limb with its bones, effector, contacts and support flag, its mirror, and its bend joints. A bend joint carries the bone, the local bend axis, the rest bend and the limits from `bendLimits`.
  - `axial`: the spine and tail.
  - `supports`: the limbs that carry weight.
  - `pairs`: left/right pairs, ordered tail to head.
  - `supportGroups`: `alternating` (a tripod on six legs, a diagonal pair on four) and `wave` (one leg at a time, tail to head).
  - `symmetry`, the clips the rig can bake, and `legacy`, which says whether the recipe falls back to the quadruped engine.
- `clips` holds one entry per clip:
  - `engine` and `reason`: the route, described below;
  - `gait`;
  - the support `schedule` with feasibility;
  - the `ops` report;
  - `diagnostics`.

The bake, `animations list` and `motion plan` all read the same route. A clip's `report.json` entry repeats the plan's decision under `dispatch`.

### Routes

A clip's route is chosen in this order:

| Reason | When |
| --- | --- |
| `support groups` | The clip has a `gait`, or it is `trot` on a rig with three or more support pairs. A generated trot uses the alternating groups, duty 0.54 and 1.45 times the walk's natural rate. It is reported as `motion.generatedGait`. |
| `authored base` / `authored tracks` | The clip has `base`, `tracks` or `ops`. |
| native curl, stock animator | The clips the animator bakes natively for the rig. |
| `quadruped fallback` | Older recipes with `foreleg` and `hindleg` roles get `gallop` and `sniff` this way, and `trot` too when they have exactly two support pairs, reported as `motion.legacyFallback`. A six-leg recipe with those roles keeps the stock `gallop` it had before support groups. Two more warnings can follow. `motion.legacyFallbackPartial` names supports with no leg role, which the engine does not pose. `motion.legacyFallbackSharedRole` names extra pairs of a repeated role, which copy the first pair's controls with no phase of their own. |
| error | `motion.unavailable` names what the clip needs. |

### Turned trunks

The walk solver plans ground travel and footprints along +Z. A version 2 trunk that faces another way is planned in its own heading: the engine bakes the clip on a copy of the asset turned about the vertical axis to face +Z, then turns every rotation and translation key, the travel samples and the root motion back. The clip reports `heading` (degrees from +Z toward +X), the exported clip metadata carries it, and root motion and the audit's in-place travel follow it. The plan notes this as `motion.trunkHeading` with severity `info`.

The turned copy is used only when the recipe's layout, turned back, matches the asset's joint for joint, which holds when mounts follow the trunk frame (`mount.frame` `local`, the default in version 2). A trunk whose mounts keep a world frame, or a clip that scales a bone unevenly, is baked in place as before: the note stays a `warning`, the gait crabs and its pairs are not symmetric about the trunk's midplane. Each chain reports `mountLateral`, the lateral axis of its mount frame at rest. The swing clearance pushes a support outward along that axis, carried by the posed spine bone. Version 1 recipes and world-frame mounts use world X, as before.

### Authored supports

A branch of `skeleton.joints` whose tip joint carries both a `heel` and a `toe` contact, and which has at least two joints from its tree's top, is a ground support. It appears in the plan under `chains` and `supports` with the tip joint's name as its key (`prop_foot_L`), joins the `alternating` groups with the generated legs (the `wave` order is built from the same pairs), and can be named in `gait.groups`. The export gets `socket_KEY` and `contact_KEY_heel` and `_toe`, and a marker `contact_KEY_NAME` for each further point the tip declares (a one-word `NAME` of letters and digits, such as `outer` or `inner`), so the audit measures drift at every point of the patch and reports each in `markerDrift`. A patch with width, not only a heel-to-toe line, is how a roll about that line is seen. The support radius is the farthest declared point from the sole. The solver plants the foot on heel, sole and toe; the other points are checked, not solved, and no pressure or load is modelled. A hinge constraint on an inner joint becomes the support's signed bend limit; an inner joint without one bends freely. A hinge on the first joint is not enforced. A contact point without both a heel and a toe stays a reported point (`authoredContacts` with `support: false`). The game-LOD surface recheck of foot contacts covers generated legs only.

## Gaits with support groups

```json
"stride_long": {"gait": {"groups": "tripod", "duty": 0.6, "frequencyHz": 1.2, "stride": 0.55}}
```

| Key | Meaning |
| --- | --- |
| `groups` | Accepted forms: `alternating` (or `tripod`), `wave`, or a list of groups of limb keys. Group *k* of *n* starts at phase *k/n*. |
| `duty` | The fraction of the cycle each foot is planted. Values outside 0.05–0.95, the range the walk solver bakes, are refused rather than clamped. |
| `frequencyHz` or `period` | The cycle rate. |
| `stride` | Ground travel per cycle, in grounded recipe units. The speed is `stride × frequencyHz`. |
| `footRoll` | Scales heel strike and toe-off (default 1). |
| `aerial` | Allows intervals with no foot down. Without it, such an interval is an error naming the interval. Intervals are found exactly, at each support's touchdown and liftoff phase, so two alternating groups at duty 0.4999 report both 0.0001-cycle gaps. |

A gait compiles onto the coordinated walk:

- It sets per-limb phase offsets, duty, rate and speed. It turns on whole-body planning when there are three or more legs.
- Root displacement is applied once. With `--root-motion` it is on the root; otherwise the clip runs in place.
- A gait key that replaces an authored `style` value is reported as `motion.gaitOverridesStyle`.
- The plan reports the smallest group, the low-support intervals and the schedule's minimum support count.

## Typed ops

`ops` is a list on a clip. It can stand alone, given a `length` in seconds, or sit beside `base`, `tracks` or `gait`. Each op writes local rotations on the exported bones after the bone tracks, so it shares the bone-track layer.

The time units depend on the clip:

- On a clip with a `base` or `gait`, times are cycle phase from 0 to 1.
- On a clip authored from tracks or ops, times are in seconds.
- The plan reports the units under `ops.units`.

Angles are in degrees. Positions are rest-frame recipe units: y up, z forward, x lateral.

### Common keys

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

### Axes and chains

- `chain` takes:
  - a limb key (`fore_L`) or uid (`fore`, both sides);
  - `spine` or `tail`;
  - `bone:NAME`.
- `axis` takes:
  - `x`, `y`, `z`, `pitch`, `yaw` or `roll`;
  - `bend`, `side` or `twist`, which resolve per bone from the rig;
  - a vector.
- A uid mirrors world axes on the right side.

### Op kinds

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
| `hold` | `limb` or `bone`, `to at point turn` | Keeps a grip on something that moves. See [holds](#holds). |
| `settle` | `on press tilt` | Lowers the whole body until its pads rest on the ground. See [resting a body](pads.md). |

### Follow a curve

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

### Holds

`hold` keeps a limb's end on a bar, a wall, another limb or anything else with a bone. It
runs after every other op and after springs, so nothing moves the grip afterward.

```json
"ops": [
  {"id": "bar", "op": "hold", "bone": "bar", "to": "scene", "end": 2},
  {"id": "left", "op": "hold", "limb": "arm_L", "to": "bone:bar", "end": 2, "turn": true},
  {"id": "grab", "op": "hold", "limb": "arm_R", "to": "bone:bar", "start": 0.6, "end": 1.6, "ramp": 0.2}
]
```

| Key | Meaning |
| --- | --- |
| `limb` or `bone` | A limb that turns its joints to keep its grip, or one bone carried rigidly, such as a prop. |
| `to` | `bone:NAME`, a limb key for that limb's end, `skin:PART` or `skin` for a [surface](#hold-onto-skin), or `scene` for a fixed place in the clip. |
| `at` | The place held, as a rest-frame point. Left out, it is wherever the grip is when the hold starts. Rows of `[time, x, y, z]` [slide](#slide-a-grip) it. |
| `point` | The gripping point on the limb's last bone or on the carried bone, as a rest-frame point. The default is that bone's own position, or a leg's sole when it holds skin. |
| `turn` | `true` keeps the end's direction on the thing held too, like a hand that can't roll on the bar. A carried bone always keeps it. |
| `gap` | With `skin`, how far out from the surface the grip stays, in recipe units. The default is 0. |

- **To hold a prop with both hands,** animate the prop and let the hands follow it. To
  have one hand lead, hold the prop to that hand and the other hand to the prop.
- **A prop** is a part with `"joint": true`, which gives it a bone of its own.
- **After a hold ends,** a limb or prop goes back to its own tracks. Use `ramp` to ease in
  and out. A carried prop doesn't stay where it was let go unless its own track puts
  it there.
- **Limbs never stretch.** Hinges stay within `bendLimits`. A grip more than 1% of the
  limb's length off is out of reach: a build lists it under `missedHolds`, and `check`
  fails its `holds` gate with the worst time. The grip is measured on the finished clip, at
  and between keys. In the report, `firmAt` and `worstAt` are in seconds, even when the
  op's own times are phases of a base clip.
- **A hold that is never at full strength** (a `weight` under 1, or ramps that
  meet or leave only an instant between them) can't claim a grip. It is listed under `partialHolds` as not measured and fails nothing.
- **A clip has poses only on its keys,** 30 a second by default. A firm grip that starts or
  ends between two keys also takes the key on either side, so the hand can arrive or let
  go up to one key early or late. `firmKeys` lists the first and last key it is firm on, in
  seconds. Start and end on keys for exact timing.
- **In a looping clip,** a hold that runs to the end must also be there at the start,
  because the last pose is the first one.
- **Holds on holds** are solved in the order they depend on each other. Two that depend
  on each other at the same time are refused.
- On a clip that walks in place, `scene` moves along with the body.

- **Look at `holdGapsM` in the build output.** A hold with no `at` keeps whatever distance
  the hand starts with, so a hand that starts 10 cm from a bar stays 10 cm from it and
  still counts as held. `holdGapsM` gives that distance from skin to skin, in meters; 0
  means they touch or overlap. It is a number to read, not a check. A hold to `scene`,
  or to a bone with no skin of its own, has none.

#### Hold onto skin

`bone:NAME` follows one bone. A back that bends, a belly that breathes or a cheek that fills
moves with several bones and with [shapes](shapes.md), so hold the skin itself:

```json
{"op": "hold", "limb": "hind_L", "to": "skin:log", "at": [0.1, 0.57, 0.68], "turn": true, "end": 2}
```

- **`skin:PART`** is the skin of one part or limb by its uid, with `_L` or `_R` for one of a pair.
  `skin:body` is the trunk, and `skin` is any skin that doesn't move with the limb.
- **The grip goes to the point of the skin nearest `at`,** at rest, and stays on that point. `at`
  only has to be close: `pf rust surface` gives exact places. Without `at` it is the
  point nearest the grip when the hold starts, before any other hold moves it. If another
  hold brings that skin to the hand, give `at`.
- **Use `turn` for a foot,** so the sole tilts with the surface. Without it, the foot follows the leg.
- **`turn` and `gap` follow the skin itself,** also where a shape tilts it and no bone moves.
  `noClearSide` in the report gives a time when the skin was squeezed flat or inside out there,
  so the bones were used instead.
- **`rides`** in the report lists the bones that move that skin.
- [Loose skin](loose.md) is held still where it is gripped.

#### Slide a grip

Give `at` rows of `[time, x, y, z]`, in the op's own time:

```json
{"op": "hold", "limb": "arm_L", "to": "skin:bar", "gap": 0.02, "end": 2,
 "at": [[0, 0.05, 0.55, 0.38], [0.8, 0.1, 0.55, 0.38], [2, 0.22, 0.55, 0.38]]}
```

- **It works with any `to`.** On skin, the grip stays on the surface between the rows. On a bone or the
  scene it goes from row to row in a smooth line.
- **It eases out of the first row and into the last,** and passes the others without stopping.
  `"ease": "linear"` keeps an even pace between rows.
- **With `turn`, or a carried bone,** the grip turns with the surface as it goes round it.
- **`jumps`** in the report gives a time when the nearest skin moved much further than the path did,
  as across a hollow or round a sharp edge. Add rows closer to the skin there.

A hold doesn't stop the hand from passing through what it holds, and it doesn't
close the fingers. Use `grip` or bone tracks for those.

### Typed contacts

When bone tracks or typed ops edit a clip, its stance is measured again on the final pose. A support counts as planted only where the base clip planted it and its contact is still on the ground. An edit can lift a support; it cannot plant one. The clip's footfall events, and every check that reads them (the audit's stance windows, the playback's plant and release samples), come from this measured stance only. Typed events are not copied in.

`plant` asserts that the baked clip holds a support from `at` until that limb's next `release`. Without a release, the hold covers the whole cycle. Every frame of the hold must be in measured stance, and the contact may drift at most 5 % of the leg length. Otherwise the build is refused with `motion.typedContact`, naming the op, the support, the time and the cause: the base clip swings the foot there, or the named ops lift it. A verified hold is listed under the clip's `typedContacts` with its height and drift. `release` only ends a hold.

### Secondary motion and locks

Spring follow-through runs after the ops and stays bounded. On a coordinated walk, each chain's blend, its peak and the limit that bound it are reported under `secondary`. It never moves a bone that an op writes or locks, nor any bone above one, because a parent's rotation would move the child. Those bones are listed as `blocked`, with the owner `typed op` or `lock`. On other looping clips, the locked bones are dropped from the spring chains and listed under `secondaryLocked`.

The whole-body correction of a coordinated walk is limited to `passBudget` passes per frame. When `budgetExhausted` is set, `residual` gives what remains: planted error, reach error and limb penetration, in recipe units.

The plan's `ops` report lists the units, the resolved order, each op's bones and window, the events, the clamps, the diagnostics and the conflicts.

To see where parts touch or go into each other, use [`motion touch`](touch.md). To move them apart, use [`motion clear`](clear.md).

## Audit an exported GLB: `motion audit`

```sh
pf rust motion audit GAME.glb [--recipe RECIPE] [--clips a,b] [--out FILE]
```

The audit samples each clip at every key and at every key midpoint, plus the plant and release events. It reports findings with the clip, the chain and the interval in seconds:

| Kind | Meaning |
| --- | --- |
| `slip` | A planted contact drifts more than 2 % of body height during a stance window. Drift is measured in travel space: the in-place clips add speed × t, and root-motion clips use world space. Windows wrap the loop. |
| `doubledRoot` | On a root-motion clip, two or more planted supports travel with the root in its direction (cosine above 0.9) and at 0.6–1.4 times its distance. The ratios, the smallest cosine and the pelvis's motion relative to the root over the same window are reported. A single support that does this stays a `slip`, with the comparison under `hypothesis`. Every world-space slip reports its ratio and direction against the root under `againstRoot`. |
| `reversedAxis` | A bend joint bends past rest against its reference for longer than a sample. The peak and its interval are reported. |
| `jointLimit` | A bend exceeds the authored limit by more than 8°. |
| `keyPenetration` | The deformed LOD0 surface is below the ground at one or more keys. Each run of keys is one finding, with the deepest key, its depth and the dominant bone's chain. |
| `betweenKeyCrossing` | Both keys around an interval are clear, but the surface passes below the ground at its midpoint. The chain comes from the dominant bone. |
| `conflict` | With `--recipe`: the recipe's ambiguous op or track writes, even when the build refuses them. |

`strides` reports each clip's measured travel per cycle in metres and in recipe units:

- for root-motion clips, the root translation;
- for in-place clips, the planted contact speed.

## Check deformation on every LOD: `motion deform`

```sh
pf rust motion deform GAME.glb [--clips a,b] [--bones a,b] [--against BEFORE.glb] [--out FILE]
```

The command samples every key on every LOD. For each owning bone it measures the triangle area scale, √(A/A₀), and reports `p99Stretch`, `p01Compression`, the extremes, and the clip and time of the worst sample.

With `--against`, it adds `weightChange`:

- LOD vertices are matched by rest position, because simplification depends on the weights.
- It reports the changed vertices and the summed weight change per bone.

`corrections` lists what the engine can repair:

- weight paint and diffusion, and twist distribution: supported;
- auxiliary bones and corrective shapes: unsupported, with the reason.

Recheck every LOD after a weight repair. Simplification moves with the weights, so a repair that helps LOD0 can make a coarse LOD worse. The phase 7 evidence shows nearby repair settings landing between 0.8× and 2× the clean knee stretch on the coarsest LOD.

## Diagnose one fault and measure one edit

```sh
pf rust motion deform GAME.glb --diagnose DIR [--recipe RECIPE] [--clips a,b] [--bones a,b] [--lod N]
pf rust motion deform EDITED.glb --diagnose DIR2 --recipe EDITED.json --like DIR/diagnosis.json
```

`--diagnose` finds the clip, key and bone with the highest p99 stretch on its own triangles (LOD0 unless `--lod`). `DIR/diagnosis.json` reports:

- the clip, the worst sample time, the LOD, the bone and its chain;
- the interval: the keys around the worst one where the region's p95 stretch stays above half the peak's excess;
- the region: a rest-space sphere, with its triangle count and weight mix;
- the region's p95 stretch at the previous, worst and next keys.

It renders five crops with one camera on the region:

- the rest surface, with the region marked;
- the bone's weight overlay;
- the previous, worst and next baked poses, as stretch heat with the bone's path over the clip.

Three indicators separate the likely causes:

- **weights**: the median change of the bone's weight across the region's edges, against the rest of the bone;
- **geometry**: the median rest triangle aspect in the region, against the whole LOD;
- **motion**: the bone's rotation from rest, its largest step between neighbouring keys, and any `reversedAxis` or `jointLimit` finding on its chain in the clip.

`likely` names the highest score, and `control` names what to edit. For weights, that is a starting `skin.paint` stroke. For a far bend with sound weights, it is [`motion mend`](mend.md). These are review heuristics, not a gate.

`--like` repeats an earlier diagnosis on another export with the same clip, keys, LOD, region and camera. It reports the before, after and change in the region's stretch, plus `maxTimeShift` when the rebuild moved the keys. To verify recovery, run it again after an undo.

## Body transfer on a gait

`pf rust inspect RECIPE --glb GAME.glb --clips trot --out DIR` adds `body-N.png` for each clip:

- front and side views with the pelvis and chest paths, drift removed and magnified ×5;
- one timeline of the support intervals, with the paths' lateral, vertical and forward offsets in millimetres.

`playback.json` reports each path's range in metres and the minimum and maximum support count. How much the body sways, and how, is the author's choice.

## Independent playback: `motion samples` and Three.js

```sh
pf rust motion samples GAME.glb --out SAMPLES.json [--clips a,b] [--every 16]
node rust/tools/three_motion_parity.mjs THREE_DIR GAME.glb SAMPLES.json OUT.json [1e-4]
```

`samples` records the engine sampler's skinned vertices and markers for every LOD at these times:

- keys, midpoints, plant and release;
- the loop wrap.

The creature fixture gates already run `tools/three_playback.mjs`, which compares sampled vertices and bones at keys and midpoints. This script adds the contact events, the loop wrap and the seam on every LOD, for both in-place and root-motion builds. It loads the same file with Three.js `GLTFLoader` and plays each clip with an `AnimationMixer`.

- **Endpoint parity.** It compares world-space positions at each sample time from a fresh, clamped action. It reports the maximum error per clip, per LOD and per kind of time.
- **Continuous repeat.** It plays each loop with `LoopRepeat`, advancing the mixer in steps of at most 1/60 s from 0. It samples before the seam, after it and before the second seam, and compares each with the engine's first cycle at the same clip time (`repeat`).
- **Seam.** The cycle delta is the root translation track's last key minus its first, as the file declares it, and zero for an in-place clip (`cycleDelta`). Every vertex at the end must equal the start plus that delta, within 1e-4 m (`loopSeam`). Bones that also carried the travel would leave a second delta at the seam. `seamTravel` reports the mean displacement across it.

A declared loop with a missing seam sample, an open seam or a repeat that departs from the engine fails its clip, and the script exits 1. `THREE_DIR` must contain `node_modules/three`. `rust/tools` pins it as a dev dependency, so `npm ci --prefix rust/tools` and `THREE_DIR=rust/tools` work. The phase 7 test uses that copy unless `GB_THREE_DIR` names another.
