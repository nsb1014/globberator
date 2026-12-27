# Author support timing, and see what a rig can do

Inspect actual support geometry. Optionally author a periodic support schedule when ground coordination is useful. Choose footfall timing, travel and pose for the animal; no named gait is supplied. For other actions, use [bone controls](motion-controls.md) and [motion ops](motion-ops.md).

## See what a rig can do

`motion list RECIPE` lists your declared clips and whether each route can be planned. `blocked` names an unavailable route or malformed clip;
`available` and `provisional` are not verified animation. The list does not bake every
clip, and the chosen route may still need explicit joint ranges or a more reachable target.
`motion plan` explains the route; `rig resolve` shows actual declared intent.

```sh
globberator motion plan RECIPE [--clips a,b] [--strict]
```

The plan has two parts:

- `capability` describes the rig.
  - `chains`: each limb with its bones, effector, contacts and support flag, its mirror, and its bend joints. A bend joint carries the bone, the local bend axis, the rest bend and the limits from `bendLimits`.
  - `axial`: the spine and tail.
  - `supports`: the limbs that carry weight.
  - `pairs`: left/right pairs, ordered tail to head.
  - `symmetry` and support topology.
- `clips` holds one entry per clip:
  - `engine` and `reason`: the route, described below;
  - authored `supportSchedule` if requested;
  - the support `schedule` with feasibility;
  - the `ops` report;
  - `diagnostics`.

The bake, `motion list` and `motion plan` all read the same route. A clip's `report.json` entry repeats the plan's decision under `dispatch`.

### Routes

Every exported action must be declared in `motion.clips`. Names such as
walk, gallop, idle, swim or grasp have no special routing effect.

| Route | When |
| --- | --- |
| authored tracks | Explicit tracks, ops, drift or a root journey from rest; `tracks: {}` is a still clip. |
| support groups | A declared `supportSchedule` with actual groups, phases, duration/rate and stride. |
| copy | The named source is another declared clip. |
| error | An undeclared name, retired generator field, or malformed clip is refused with its path. |

### Turned trunks

The walk solver plans ground travel and footprints along +Z. A trunk that faces another way is planned in its own heading: the engine bakes the clip on a copy of the asset turned about the vertical axis to face +Z, then turns every rotation and translation key, the travel samples and the root motion back. The clip reports `heading` (degrees from +Z toward +X), the exported clip metadata carries it, and root motion and the audit's in-place travel follow it. The plan notes this as `motion.trunkHeading` with severity `info`.

The turned copy is used only when the recipe's layout, turned back, matches the asset's joint for joint, which holds when mounts follow the trunk frame (`mount.frame` `local`, the default). A trunk whose mounts keep a world frame, or a clip that scales a bone unevenly, is baked in place as before: the note stays a `warning`, the gait crabs and its pairs are not symmetric about the trunk's midplane. Each chain reports `mountLateral`, the lateral axis of its mount frame at rest. The swing clearance pushes a support outward along that axis, carried by the posed spine bone. World-frame mounts use world X.

### Authored supports

A branch of `skeleton.joints` whose tip joint carries both a `heel` and a `toe` contact, and which has at least two joints from its tree's top, is a ground support. It appears in the plan under `chains` and `supports` with the tip joint's name as its key (`prop_foot_L`), can be named with other supports in `supportSchedule.groups`. The export gets `socket_KEY` and `contact_KEY_heel` and `_toe`, and a marker `contact_KEY_NAME` for each further point the tip declares (a one-word `NAME` of letters and digits, such as `outer` or `inner`), so the audit measures drift at every point of the patch and reports each in `markerDrift`. A patch with width, not only a heel-to-toe line, is how a roll about that line is seen. The support radius is the farthest declared point from the sole. The solver plants the foot on heel, sole and toe; the other points are checked, not solved, and no pressure or load is modelled. Declare the actual joint axes and signed limits. An undeclared joint has zero range; the planner and bake report infeasible requests. A contact point without both a heel and a toe stays a reported point (`authoredContacts` with `support: false`). The game-LOD surface recheck of foot contacts covers generated legs only.

## Write a support schedule

```json
"stride_long": {"supportSchedule": {"groups": [["fore_L","hind_R"],["fore_R","hind_L"]], "touchdownPhases": [0,0.5], "duty": 0.6, "frequencyHz": 1.2, "stride": 0.55}}
```

| Key | Meaning |
| --- | --- |
| `groups` | Required list of groups of actual support keys. Every support needs exactly one group. No predefined grouping. |
| `touchdownPhases` | Required array of one cycle fraction per group, in group order, each finite and in [0, 1). 0 is the start of the cycle; 0.25 lands a quarter cycle later. Groups may share a phase. |
| `duty` | The fraction of the cycle each foot is planted. Values outside 0.05–0.95, the range the walk solver bakes, are refused rather than clamped. |
| `frequencyHz` or `period` | The cycle rate. |
| `stride` | Ground travel per cycle, in grounded recipe units. The speed is `stride × frequencyHz`. |
| `footRoll` | Scales heel strike and toe-off (default 1). |
| `aerial` | Allows intervals with no foot down. Without it, such an interval is an error naming the interval. Intervals are found exactly, at each support's touchdown and liftoff phase, so two alternating groups at duty 0.4999 report both 0.0001-cycle gaps. This allows scheduling flight, not solving airborne dynamics or guaranteeing a feasible landing: the walk planner may still report infeasibility. |

The schedule drives generic support coordination:

- It sets per-limb phase offsets, duty, rate and speed. By default it turns on whole-body planning when there are three or more supports.
- Root displacement is applied once. With `--root-motion` it is on the root; otherwise the clip runs in place.
- With a schedule, explicit `style` and phase `overlay` may refine the result. The schedule owns its timing and distance; a competing setting is reported by the plan.
- The plan reports the smallest group, the low-support intervals and the schedule's minimum support count. `supportSchedule.touchdownPhases` records the requested timing. The exported events reflect sampled contact timing.

### Choose the remaining motion, not just the contact timing

The schedule is a generic motion generator, not merely a list of contact times.
It still chooses a swing arc, settling, body bob, lateral transfer and leaning
from the rig and support timing. Set its controls for the particular animal.
Put these in the clip's `style` object, alongside (not inside) `supportSchedule`:

| Style key | Default | What it changes |
| --- | --- | --- |
| `lift` | 1 | Multiplier on the generated swing height. The walking base is 11% of the reference leg length for the humanoid branch, 16% otherwise, capped before scaling by 35% of the shortest support height. Choose clearance from the actual leg and motion. |
| `bob` | 1 | Multiplier on periodic body bob (the main vertical contribution scales with 5% of leg length and stance/swing phase); also scales the extra many-support rocking when uncoordinated. Set 0 to suppress those bob terms, not all vertical or lateral motion. |
| `settle` | 0 | Extra body settling as a fraction of leg length; geometric standing clearance and solver adjustments can still lower the body when 0. |
| `wholeBody` | true for three or more supports unless explicitly set | Enables coordinated support/body transfer; false does not remove all generated sway or leaning. |

A clip-local style overrides the shared `motion.style` where applicable;
`motion plan` reports the effective `lift`, `bob` and `settle` values and their
sources under `controls`.
`supportSchedule.footRoll` (default 1 unless set in style) controls heel strike
and toe-off. The two-support route also estimates sideways shift and roll from
swing phase and stance width; changing `bob` does not control that independently.
The schedule owns timing and travel, so setting a different style frequency or
stride is not a way to change them.

Review the resulting foot clearance, body displacement and rotation at normal
speed, and change the controls based on the reference. For deliberate body
transfer or precise foot paths that the generated motion cannot reproduce,
author the tracks and scene holds directly; see [walks](walks.md). No extra
stage or check is needed.
