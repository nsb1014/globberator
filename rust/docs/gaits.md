# Gaits, and what a rig can do

Look at what the engine finds on your rig, then write a gait for it. To move single bones, see
[bone controls](motion-controls.md). For typed moves on top of a gait, see [motion ops](motion-ops.md).

## See what a rig can do

`motion list RECIPE` gives every clip that this recipe can bake: the ones the engine generates, with walks and runs in other
directions and turns on the spot, and the ones you wrote. `blocked` says what each of the others needs, or what is wrong with yours.
`motion plan` explains them in detail.

```sh
globberator motion plan RECIPE [--clips a,b] [--strict]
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

The bake, `motion list` and `motion plan` all read the same route. A clip's `report.json` entry repeats the plan's decision under `dispatch`.

### Routes

A clip's route is chosen in this order:

| Reason | When |
| --- | --- |
| `support groups` | The clip has a `gait`, or it is `trot` on a rig with three or more support pairs. A generated trot uses the alternating groups, duty 0.54 and 1.45 times the walk's natural rate. It is reported as `motion.generatedGait`. |
| `authored base` / `authored tracks` | The clip has `base`, `tracks` or `ops`. |
| native curl, stock animator | The clips the animator bakes natively for the rig. |
| `quadruped fallback` | Recipes with `foreleg` and `hindleg` roles get `gallop` and `sniff` this way, and `trot` too when they have exactly two support pairs, reported as `motion.legacyFallback`. A six-leg recipe with those roles gets the stock `gallop`. Two more warnings can follow. `motion.legacyFallbackPartial` names supports with no leg role, which the engine does not pose. `motion.legacyFallbackSharedRole` names extra pairs of a repeated role, which copy the first pair's controls with no phase of their own. |
| error | `motion.unavailable` names what the clip needs. |

### Turned trunks

The walk solver plans ground travel and footprints along +Z. A trunk that faces another way is planned in its own heading: the engine bakes the clip on a copy of the asset turned about the vertical axis to face +Z, then turns every rotation and translation key, the travel samples and the root motion back. The clip reports `heading` (degrees from +Z toward +X), the exported clip metadata carries it, and root motion and the audit's in-place travel follow it. The plan notes this as `motion.trunkHeading` with severity `info`.

The turned copy is used only when the recipe's layout, turned back, matches the asset's joint for joint, which holds when mounts follow the trunk frame (`mount.frame` `local`, the default). A trunk whose mounts keep a world frame, or a clip that scales a bone unevenly, is baked in place as before: the note stays a `warning`, the gait crabs and its pairs are not symmetric about the trunk's midplane. Each chain reports `mountLateral`, the lateral axis of its mount frame at rest. The swing clearance pushes a support outward along that axis, carried by the posed spine bone. World-frame mounts use world X.

### Authored supports

A branch of `skeleton.joints` whose tip joint carries both a `heel` and a `toe` contact, and which has at least two joints from its tree's top, is a ground support. It appears in the plan under `chains` and `supports` with the tip joint's name as its key (`prop_foot_L`), joins the `alternating` groups with the generated legs (the `wave` order is built from the same pairs), and can be named in `gait.groups`. The export gets `socket_KEY` and `contact_KEY_heel` and `_toe`, and a marker `contact_KEY_NAME` for each further point the tip declares (a one-word `NAME` of letters and digits, such as `outer` or `inner`), so the audit measures drift at every point of the patch and reports each in `markerDrift`. A patch with width, not only a heel-to-toe line, is how a roll about that line is seen. The support radius is the farthest declared point from the sole. The solver plants the foot on heel, sole and toe; the other points are checked, not solved, and no pressure or load is modelled. A hinge constraint on an inner joint becomes the support's signed bend limit; an inner joint without one bends freely. A hinge on the first joint is not enforced. A contact point without both a heel and a toe stays a reported point (`authoredContacts` with `support: false`). The game-LOD surface recheck of foot contacts covers generated legs only.

## Write a gait

```json
"stride_long": {"gait": {"groups": "tripod", "duty": 0.6, "frequencyHz": 1.2, "stride": 0.55}}
```

| Key | Meaning |
| --- | --- |
| `groups` | Accepted forms: `alternating` (or `tripod`), `wave`, or a list of groups of limb keys. Without explicit touchdown phases, group *k* of *n* uses the historical walk offset *k/n*, so its touchdown is *(-k/n) mod 1*. |
| `touchdownPhases` | Optional array of one cycle fraction per group, in group order, each finite and in [0, 1). 0 is the start of the cycle; 0.25 lands a quarter cycle later. Groups may share a phase. Omit to keep historical offsets. |
| `duty` | The fraction of the cycle each foot is planted. Values outside 0.05–0.95, the range the walk solver bakes, are refused rather than clamped. |
| `frequencyHz` or `period` | The cycle rate. |
| `stride` | Ground travel per cycle, in grounded recipe units. The speed is `stride × frequencyHz`. |
| `footRoll` | Scales heel strike and toe-off (default 1). |
| `aerial` | Allows intervals with no foot down. Without it, such an interval is an error naming the interval. Intervals are found exactly, at each support's touchdown and liftoff phase, so two alternating groups at duty 0.4999 report both 0.0001-cycle gaps. This allows scheduling flight, not solving airborne dynamics or guaranteeing a feasible landing: the walk planner may still report infeasibility. |

A gait compiles onto the coordinated walk:

- It sets per-limb phase offsets, duty, rate and speed. It turns on whole-body planning when there are three or more legs.
- Root displacement is applied once. With `--root-motion` it is on the root; otherwise the clip runs in place.
- A gait key that replaces an authored `style` value is reported as `motion.gaitOverridesStyle`. With an explicit `gait.stride`, an authored `style.stride` is reported as informational: it does not set the gait’s travel distance, but may still affect motion driven by the animator’s run speed.
- The plan reports the smallest group, the low-support intervals and the schedule's minimum support count. `gait.touchdownPhases` is the exact requested touchdown timing; `gait.phases` remains the internal walk offset for compatibility. The exported events reflect sampled contact timing.
