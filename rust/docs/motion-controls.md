# Move a creature

Clip names have no mechanical meaning. See [ops](motion-ops.md), [holds](holds.md) and [schedules](gaits.md). `describe RECIPE` lists exact bones. Declare [constraints](skeleton.md#constraints); undeclared rotation and translation ranges are zero.

## Move single bones

Direct-rest clip in `motion.clips`:

```json
{"from":"rest","length":1.24,"loop":false,"ground":false,"tracks":{
 "bone:spine1.rotation":{"keys":[[0,0,0,0],[0.25,0,5,0],[1,0,0,0]],"chain":["spine2","chest"],"delay":0.08},
 "bone:head.translation":[[0,0,0,0],[0.5,0,0.01,0],[1,0,0,0]]}}
```

- In [t,x,y,z], times must increase. Track time and delay are seconds; schedule overlays use phases from 0 to 1. `length` trims or extends a clip.
- Rotation uses local degrees in order Z/X/Y. Translation uses parent axes in recipe units. Keys ease by default and adjacent turns must be less than 180°. Match first and last keys in a loop.
- `bone:NAME.slide` ([slide](rig-controls.md#slide-a-part-along-a-line)) uses [t,distance]; `bone:NAME.glide` ([glide](glides.md)) uses [t,along] or [t,along,across]. `driver:NAME` ([driver](drivers.md)) and `shape:NAME` ([shape](shapes.md)) have values from 0 to 1.
- `chain` repeats keys on following bones at `delay` intervals. Offsets apply from rest or over a schedule. Springs run afterward. Tracks may lift a planted foot.

### Carry motion through intermediate keys

`"bone:head.translation":{"interpolation":"continuous","keys":[[0,0,0,0],[0.5,0,0.02,0],[1,0,0.04,0]]}`

Continuous translation and shape tracks carry velocity through keys while preserving range. Holds and reversals brake and one-shot ends ease. Full loops match endpoints and tangents; unkeyed time holds.

Rotation converts local Euler angles to unit quaternions and uses time-aware angular tangents along the shortest turn, including the ±180° seam. Equal poses and reversals brake. Spins need relative turns smaller than 180° (a half-turn is refused, and 0 to 360 alone holds). A loop closes physically, not necessarily in Euler angles. Increase frame rate or spread keys for a derivative-bound error.

This applies to direct axial and spineless bone or shape tracks sampled at the frame rate; later constraints may alter them. Array tracks or `interpolation:"eased"` ease at each pose, using Euler rotations. Continuous interpolation does not support drivers, slides, glides or body controls. A delayed chain loop must have length equal to last key time, or the delay adds a pause.

## Start at the rig's rest pose

Omit `from` or set it to `rest`. There is no implicit stand, breathing, looking, gait, IK or spring. Author tracks, ops, secondary motion or holds; without a journey the clip runs in place. Plant/release checks contact but does not infer timing.

Spineless rigs, radial arms and custom trees support direct rotations and translations, shapes, root paths and copies only. Drivers, body and limb controls, slides, glides, typed ops (including holds and plants) and layering are unsupported. `tracks:{}` makes a still clip, with optional length.

## Travel along an authored path

`"rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0],[2,0,0,0.4,0]]`

Rows are [seconds,x,y,z,yawDegrees] in recipe units, scaled once for export. Positive yaw turns +Z toward +X. The first row is zero and the last marks the clip length (inferred if absent); unwrap yaw. The path carries velocity and maintains constant-speed cyclic keys. Holds and reversals brake; one-shot ends ease. Eased local keys may not cancel the path; continuous translations without yaw can share its curve. Root paths bake at the frame rate and explicitly authored travel exports without `--root-motion` (the schedule flag).

A travel loop closes the local pose, height and facing, not displacement. Compose the lap once; ordinary GLB playback restarts the root. A one-shot can turn or climb. Axial scene holds solve in world space; plant/release verify only. Release a fixed anchor before a traveling seam; copies need destination anchors. Poses and shapes are relative to the root. A path alone does not drive passive springs.

- Whole-body tracks move several joints together: `crouch`, `body_lift`, `jump`, `body_pitch`,
  `body_roll`, `spine_arch`, `spine_bend`, `spine_twist`, `head_pitch`, `head_yaw`, `head_tilt`,
  `tail_lift`, `mouth`, `arms_up`, `reach`, `grasp`, `finger_curl` and `hand_to_mouth`. See
  [their units and directions](#pose-the-whole-body).
- `LIMB.CHANNEL` steers a limb's end: `hand`, `weight`, `swivel`, `hand_pitch`, `hand_yaw` and
  `hand_roll`. See [how each one works](#move-the-end-of-a-limb).

<!-- core-end -->

## Pose the whole body

Axial controls use [t,value] rows, with time in seconds for tracks or phases for overlays. With `ground:true`, IK keeps bind supports except explicit lifts. Off-ground limbs follow the body.

| Track | Unit | Positive value |
|---|---|---|
| `crouch`, `body_lift` | leg lengths | Lower or raise body, respectively. |
| `jump` | 0–1 | Raises body and feet by value times the larger of 0.6 × mean support-chain length and 0.8 × trunk hub vertical radius. Use ground:false for airborne motion. |
| `body_pitch`, `body_roll` | degrees | Front down about hips; left side up, respectively. |
| `spine_arch`, `spine_bend`, `spine_twist` | degrees | Both ends down; both ends left; front rolls left-side-up with hips steady, respectively. |
| `head_pitch`, `head_yaw`, `head_tilt` | degrees | Face down, face left, left side up, respectively. Adjacent trunk may share the turn. |
| `tail_lift` | degrees | Lifts tail. |
| `mouth` | 0–1 | Fraction of declared jaw hinge opening. |
| `arms_up`, `reach` | 0–1 | Raises arms or reaches them forward. |
| `grasp`, `finger_curl` | 0–1 | Drives grip and digit hinges. |
| `hand_to_mouth` | 0–1 | Moves first arm toward a params.cap:"mouth" part with a jaw hinge. |

## Move the end of a limb

- `LIMB.hand` uses [t,x,y,z], steering a free chain toward a target in its root frame. Values are in full chain lengths: X own-side, Y up, Z forward.
- `LIMB.weight` uses [t,0..1] and requires a hand target.
- `LIMB.swivel` uses [t,degrees] to turn the elbow or knee around the root-end line, with at least three joints. Positive turns a forward-bending joint outward or a backward-bending one inward.
- `LIMB.hand_pitch`, `LIMB.hand_yaw`, `LIMB.hand_roll` use [t,degrees] to rotate the terminal bone.

`arm_L` names one side, `arm` mirrors both. Legs support swivel only; place feet with bone keys, holds or the scheduler. A [hold/helper](holds.md#steer-position-and-facing-with-a-helper-joint) sets a precise path and facing.

`describe --motion RECIPE` and `rig resolve` report bones, limbs, contacts, clips and limits. `limbs.restJoints` and contacts use the grounded recipe frame, as do scene holds and joint rest. `restFrame.recipeToGroundOffset` gives the floor shift, not a cage or fit transform. Export scales once. Construction sockets, layout, anatomy and joint offsets use the unlifted frame.

## Select authored clips

Use `motion.include` or `--clips`. Omit to select all, or select none for a rig without animation. `motion list` reports routes without a bake.

## Small irregular motion

`"drift":{"bone:head.rotation":{"by":[1.5,3,1],"every":1.6},"shape:nostril":{"by":0.3,"every":0.8}}`

`by` is the maximum departure from the middle in track units: degrees, recipe units, or a 0–1 value for shapes, drivers or weights. `every` is the approximate time spent moving in one direction, in seconds or schedule fractions, at most half a clip. `chain` delays followers and gives them independent movement. `seed` chooses a deterministic alternate.

Loops close; one-shots start and finish in authored poses. Drift joins tracks so holds, plants and springs see it.

## Say when a clip is on the ground

`ground:true` checks skin penetration and planted-foot slip and sink. False means off-ground. Rows [[from,to],...] check only those seconds or schedule fractions. Absent ground intent is not inferred from the name; ops and schedules supply intent. A copy retimes the source. The floor is Y=0, not another water or ledge height; [pads](pads.md) flatten a belly or flank.

## Reuse a clip

`"snap":{"copy":"strike_L","mirror":true,"timing":[[0,0],[1,0.3],[1.1,0.6],[1.6,1.2]]}`

`copy` references a declared source, even another copy or a non-exported clip. `mirror:true` swaps sides, footfalls and grips. Set `speed` (a negative multiplier plays backward), `length` in seconds to fit, or `timing` rows [here,source] with easing between rows. Repeat a source time to hold, or trim to the interior. `loop` overrides the source. Source edits propagate. A copy cannot contain its own overlay, tracks or ops.

Springs retime; loose skin re-solves. Even retiming preserves footing, but uneven pace may slide feet (`motion.unevenPace`). Mirror partners use _L/_R or unsided opposite joints. Unpaired joints remain still (`motion.mirrorNoPartner`); different placement may miss grips (`motion.mirrorUneven`). `travelTimes` gives seconds per uneven travel row; otherwise rows are evenly spaced. Events repeat on arrival; a held event occurs only once while held.

### Checking an exported joint contract

Versioned GLB scene extras carry a contract. `check` and `check --glb` measure parent-local rotation, translation and scale at their own keys, midpoints and held endpoints, including omitted bind channels. They report declaration, value, excess and worst time. Undeclared zero differs from explicit fixed motion. Changed rig or geometry requires rebuilding instead of retroactive constraints. External files without a contract are unmeasured.

The journey is separate and only the matching channel provenance applies. Slides are measured on their declared axes and ranges. Glides retain keyed UV and carrier identity; the host surface is not reconstructed and the constraint is partly unmeasured.

## Grade between two authored actions

`"medium":{"blend":["slow_step","fast_step"],"weight":0.5,"speed":1.2}`

The direct-rest sources must use the same rig, both be cyclic or both one-shot, have no corrections, and either both have rootMotion or neither. Bone rotations, translations, scales and shapes are sampled. `weight` is 0–1 and `speed` is positive (default 1). Same-direction travel interpolates distance and mean speed; period is distance divided by speed. In-place duration interpolates. Root and pose share phase.

Match footdown and footup names, order and ground boundaries. Normalized interior `phasePairs`, for example [[0.3,0.4]], must increase in both sources. Simultaneous versus successive or opposite events cannot use one increasing clock. Unequal pairs change instantaneous speed.

Blending does not solve nonlinear IK or support. Incompatible topology or solved holds, glides, layers, settle and secondary motion require a separate transition. Half-turn or winding ambiguity is refused. Source edits propagate. Exports bake named variants, not a runtime tree.
