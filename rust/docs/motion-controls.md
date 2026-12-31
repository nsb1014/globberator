# Move a creature

Clip names have no mechanical meaning. Joint tracks, [ops](motion-ops.md), [holds](holds.md), [support schedules](gaits.md). Preview: `globberator try RECIPE --clip CLIP --views side,front`.

## Move single bones

`describe RECIPE.json`: exact bone names. Same limb/part/spine local offsets for ground/flight/swim. Declare [joint intent](skeleton.md#constraints); undeclared rotational/translational limits zero. Travel uses separate scene-root path.

Direct-rest clip in `motion.clips` (adapt bones):

```json
{
  "from": "rest",
  "length": 1.24,
  "loop": false,
  "ground": false,
  "tracks": {
    "bone:spine1.rotation": {
      "keys": [[0,0,0,0], [0.25,0,5,0], [0.5,0,0,0], [0.75,0,-5,0], [1,0,0,0]],
      "chain": ["spine2", "chest"],
      "delay": 0.08
    },
    "bone:head.translation": [[0,0,0,0], [0.5,0,0.01,0], [1,0,0,0]]
  }
}
```

- `[t,x,y,z]` strictly increasing; `tracks` time/delay seconds, support `overlay` phases 0–1. `length` trims/extends direct clip.
- Rotation degrees local axes, order Z/X/Y. Translation recipe units parent axes. Default eased keys; adjacent turns <180°.
- `bone:NAME.slide` [slide](rig-controls.md#slide-a-part-along-a-line) `[t,distance]` within limits.
- `bone:NAME.glide` [glide](glides.md) `[t,along]` or `[t,along,across]` root travel.
- `driver:NAME` [driver](drivers.md) and `shape:NAME` [skin shape](shapes.md): 0–1.
- `chain` repeats the keys down the bones that follow, each `delay` later than the one before.
- In a loop, make the last key match the first.
- Offsets from rest or layered on scheduled cycle; springs afterward. Can lift a planted foot. Baked joint checks don't establish natural motion.


### Carry motion through intermediate keys

Array tracks ease to each pose key by default; continuous translation/orientation/morph carries motion through intermediate keys:

```json
"tracks": {
  "bone:head.translation": {"interpolation":"continuous",
    "keys":[[0,0,0,0],[0.5,0,0.02,0],[1,0,0.04,0]]},
  "shape:pouch": {"interpolation":"continuous",
    "keys":[[0,0],[0.5,0.4],[1,0.8]]}
}
```

Continuous numeric (translation/shape) curves carry velocity through keys, preserve component range. Holds/reversals brake; one-shots ease ends. Full-duration loops match endpoints/tangent at seam; unkeyed time holds.

Continuous rotation: local Euler→unit-quaternion, shared time-aware angular tangent; shortest turn incl. ±180°, equal poses held/reversals brake. Spins need intermediate relative turns <180° (half-turn refused, 0→360 alone holds). Loop physical orientation closes, not necessarily Euler. Raise fps/spread keys for derivative-bound error.

Both modes: direct axial/spineless bone/shape tracks sampled at fps; later constraints can alter. Arrays or `"interpolation":"eased"` = pose-blocking (Euler rotation). No continuous driver/slide/glide/procedural body tracks. Delayed chain loops: length = last key time or delay adds pause.

## Start at the rig's rest pose

Omit `from` or `"from":"rest"`: no hidden stand, breathing, look, gait, foot IK/spring. Explicit tracks/ops/secondary motion, hold for placement, declare ground. No journey = in-place. Plant/release asserts contact; ground clearance checked independently; no inferred support timing.

Spineless cores/radial arms/custom joint trees: direct rotation/translation, shapes, root path/copy only. No drivers, procedural body/limb controls, slides/glides, typed ops (holds/plants), layering yet. Limits/skin clearance inspectable. Still `"tracks":{}` with optional length.

## Travel along an authored path

Direct rest incl. spineless: `rootMotion` `[seconds,x,y,z,yawDegrees]` in recipe units scaled once; +yaw +Z→+X. First `[0,0,0,0,0]`, last clip length (inferred if omitted); unwrap yaw. Path carries velocity (constant-speed cyclic keys remain constant), brakes holds/reversals, eases one-shot ends. Eased local keys may not cancel path; matching continuous translations without yaw can share curve. Scene holds for fixed feet. Bake path/pose at fps; explicit path exports without `--root-motion` (scheduled travel flag).

```json
"step": {"from":"rest","loop":true,
  "rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0],[2,0,0,0.4,0]],
  "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,0,8],[2,0,0,0]]}}
```

Travel loop closes **local** pose, not displacement: compose lap once; ordinary GLB mixer restarts root track. End initial height/facing; one-shot may turn/climb. Axial scene holds solve traveling frame; plant/release verify only. Release fixed anchor before translating over seam; copies need reauthored destination anchors. Pose/shapes remain root-relative; preview/GLB show travel. Cyclic path alone doesn't drive passive springs.

- Whole-body tracks move several joints together: `crouch`, `body_lift`, `jump`, `body_pitch`,
  `body_roll`, `spine_arch`, `spine_bend`, `spine_twist`, `head_pitch`, `head_yaw`, `head_tilt`,
  `tail_lift`, `mouth`, `arms_up`, `reach`, `grasp`, `finger_curl` and `hand_to_mouth`. See
  [their units and directions](#pose-the-whole-body).
- `LIMB.CHANNEL` steers a limb's end: `hand`, `weight`, `swivel`, `hand_pitch`, `hand_yaw` and
  `hand_roll`. See [how each one works](#move-the-end-of-a-limb).

<!-- core-end -->

## Pose the whole body

Axial generic controls `[t,value]` in `tracks` (s), support `overlay` (phases). Direct `ground:true` keeps bind supports via IK except explicit lifts. Off-ground limbs follow body. Declare actual ranges; check pose/reach.

| Track | Unit | Positive value |
| --- | --- | --- |
| `crouch`, `body_lift` | leg lengths | Lowers or raises the body, respectively. |
| `jump` | 0 to 1 | Lifts the body and feet by the value × max(0.6 × mean support-chain length, 0.8 × trunk hub vertical radius). Declare `ground:false` for airborne motion. |
| `body_pitch` | degrees | Front goes down, rear up about the hips. |
| `body_roll` | degrees | Left side goes up. |
| `spine_arch` | degrees | Humps the spine, with both ends lower. |
| `spine_bend` | degrees | Both ends turn toward the left. |
| `spine_twist` | degrees | Front rolls left-side-up with hips steady. |
| `head_pitch`, `head_yaw`, `head_tilt` | degrees | Face down, face left, or left side up; adjacent trunk motion may share the turn. |
| `tail_lift` | degrees | Lifts the tail along its chain. |
| `mouth` | 0 to 1 | Opens the declared jaw hinges by a fraction of their angle. |
| `arms_up`, `reach` | 0 to 1 | Raises arms or reaches them forward. |
| `grasp`, `finger_curl` | 0 to 1 | Drives the corresponding grip and digit hinges explicitly. |
| `hand_to_mouth` | 0 to 1 | Moves the first arm toward a part marked `params.cap:"mouth"` with a jaw hinge, if present. |

Pose helpers, not choreography. For other motion use bone tracks/ops; `rig pose` tests reach/deformation without bake; [holds](holds.md) for fixed support.

## Move the end of a limb

| Track | Keys | What it does |
| --- | --- | --- |
| `LIMB.hand` | `[t,x,y,z]` | Bends a free chain toward a target in its root's frame. |
| `LIMB.weight` | `[t,0..1]` | How much the explicit hand target counts; requires a hand target. |
| `LIMB.swivel` | `[t,degrees]` | Turns the elbow/knee about the root-to-end line, on a chain with at least three joints. |
| `LIMB.hand_pitch`, `LIMB.hand_yaw`, `LIMB.hand_roll` | `[t,degrees]` | Rotates the terminal bone. |

Target in entire chain lengths, X own-side/Y up/Z forward. `arm_L.hand` one side; `arm.hand` mirrors both. Leg channel swivel only; foot placement via bone keys/holds/scheduler. +swivel: forward-bending joint outward, backward-bending inward.

Exact trajectory: [hold](holds.md); [helper joint](holds.md#steer-position-and-facing-with-a-helper-joint) also steers palm/sole facing. Scene hold for scene-fixed foot; plant/release verifies. `rig reach` measures, not authors.

`describe --motion RECIPE.json`: bones/limbs/contacts/clips; `rig resolve`: limits. Both `limbs.restJoints`/contacts are assembled grounded recipe frame, same as joint rest and scene-hold coordinates. `restFrame.recipeToGroundOffset` = floor shift, not fitted/cage geometry transform; export multiplies scale. Construction sockets/layout fits/anatomy/authored joint offsets unlifted.

## Select authored clips

`motion.include` or `--clips` selects exports. Omitted include = all `motion.clips`; none = rigged mesh without animation. `motion list` shows routes without bake.

## Small irregular motion

`drift`: explicit deterministic irregular movement:

```json
"rest": {"length": 6, "loop": true, "drift": {
  "bone:head.rotation": {"by": [1.5, 3, 1], "every": 1.6},
  "bone:tail_0.rotation": {"by": [1, 4, 0], "every": 2, "chain": ["tail_1", "tail_2"]},
  "shape:nostril": {"by": 0.3, "every": 0.8}
}}
```

- **`by`** is the furthest it goes from its middle, in the track's own units: degrees, recipe units, or a 0 to 1 value
  for a `shape:`, a `driver:` or a weight.
- **`every`** is about how long it goes one way before it turns: seconds, or a share of the clip when it has an
  explicit `supportSchedule`. It is at most half the clip.
- **`chain`** lets the bones listed after it follow a little late, each with some movement of its own.
- **`seed`** picks another wander. The same recipe always gives the same motion.
- A loop closes. An action starts and ends on its own poses.
- It joins the clip's own `tracks`, so holds, planted feet and springs take it into account.

Drift cannot fix poses or timing.

## Say when a clip is on the ground

`ground` declares contact intent; not inferred from tracks/name:

```json
"dive": {"length": 2, "ground": false, "tracks": {}},
"haul_out": {"length": 3, "ground": [[1.8, 3]], "tracks": {}}
```

| `ground` | What `check` does |
| --- | --- |
| `true` | Fails if the skin goes below the ground, or a planted foot slides or sinks. |
| `false` | Has no ground to check, for swimming and flying. |
| `[[from, to], ...]` | Checks only those times. They are seconds, or cycle fractions in a clip with an explicit `supportSchedule`. |
| left out | No ground intent inferred from the name; explicit contact operations and support schedules supply their intent. |

- A copy follows its source, at the copy's own pace.
- A belly or flank that should rest there needs a [pad](pads.md), which flattens it.
- The ground is height 0. Water or a ledge at another height isn't checked.

## Reuse a clip

`copy`: mirror/retime/reverse/trim another clip; edits to source propagate.

```json
"strike_R": {"copy": "strike_L", "mirror": true},
"stroll": {"copy": "walk", "speed": 0.7},
"snap": {"copy": "strike_L", "timing": [[0, 0], [1.0, 0.3], [1.1, 0.6], [1.6, 1.2]]}
```

| Key | Meaning |
| --- | --- |
| `copy` | The clip to play, declared in the same recipe. It can be a copy itself, and it need not be exported. |
| `mirror` | `true` swaps left and right, footfalls and grips included. |
| `speed` | Times as fast as the source. Below 0 plays it backwards. |
| `length` | Seconds to fit the whole source into, instead of `speed`. |
| `timing` | `[seconds here, seconds in the source]` rows, instead of `speed`. The pace eases from row to row. Repeat a source time to hold that pose. Start or end inside the source to use part of it. |
| `loop` | Set it to loop a one-shot that ends where it starts, or to stop a loop. |

- Springs retime with source, loose skin re-solved for copy.
- Even retime preserves footing (ground speed follows). Uneven `timing` can slide feet (`motion.unevenPace`).
- Mirror partners `_L`/`_R`; unsided joints pair with opposite. Unpaired still (`motion.mirrorNoPartner`); different placement same angles can miss contacts/grips (`motion.mirrorUneven`); `try --clip` warnings.
- **Travel has its own times.** When the keys are uneven, `travelTimes` in the clip's metadata gives the second of each `travel` row.
  Without it, the rows are evenly spaced.
- **Events are told each time the clip reaches them.** A clip that waits on one tells it once, on arrival.
- A copy takes no `overlay`, `tracks` or `ops`; edit its declared source or author an independent action.

### Checking an exported joint contract

GLB scene extras carry versioned joint motion contract. `check`/`check --glb` measure parent-local rotation/translation/scale at own keys/midpoints/held endpoints (incl. omitted bind channels). Reports declaration/value/excess/worst time; undeclared zero ≠ explicit fixed. Changed rig/geometry source mismatches, not retroactive limit; rebuild. External file without contract: explicitly unmeasured, other passes don't verify limits.

Scene journey separate; only specific exported channels match journey provenance. Native slides measured on declared axis/range; glides retain keyed UV and carrier-channel identity, original surface not reconstructed, constraint partially unmeasured. Checks don't establish lifelike motion.

## Grade between two authored actions

Blend = named clip interpolating authored actions on same rig, not a gait solver:

```json
"medium": {"blend":["slow_step","fast_step"], "weight":0.5},
"medium_quick": {"blend":["slow_step","fast_step"], "weight":0.5, "speed":1.2}
```

- Both direct-rest, both cyclic or both one-shot, no source corrections. Sample bone rotation/translation/scale and authored shapes on same hierarchy, no automatic authority. Both explicit `rootMotion` or neither.
- `weight` 0–1, `speed` positive multiplier default 1. Same-direction travel: interpolate distance and mean speeds; period = distance/speed. In-place duration interpolated. Root and pose share phase.
- Align matching footdown/footup names/order/ground boundaries. Additional normalized interior `phasePairs`, e.g. `[[0.3,0.4]]`, must preserve both orders; simultaneous vs successive/opposite events cannot use one increasing clock. Unequal pairs can change instantaneous travel speed despite correct mean.
- Stance alignment doesn't solve nonlinear IK/world support; inspect/check destination. Author separate transition for incompatible topology (double support vs flight) or sources needing solved holds/glides/layers/settle/secondary motion. Ambiguous half-turn/winding change refused.
- Source edits propagate; normal GLB export of named variants, not runtime blend tree.
