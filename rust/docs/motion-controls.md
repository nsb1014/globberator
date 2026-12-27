# Move a creature

Author each action for the actual asset. Clip names have no mechanical meaning.
Use joint tracks, [typed motion ops](motion-ops.md), [holds](holds.md), or optional [explicit support coordination](gaits.md).

## Move single bones

Use `globberator describe RECIPE.json` to find the exact bone names. A bone on
a limb, an attached part or the spine can receive the same local offset on a
ground, flight or swimming clip. Declare its [joint intent](skeleton.md#constraints) before requesting motion. Undeclared rotation/translation ranges are zero; use the scene root's separate root motion path for travel.

For a named clip in `motion.clips`, use `tracks` to author a motion
from rest. This fragment applies a traveling bend to explicitly declared spine joints.

```json
{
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

- Direct bone keys use `[t,x,y,z]` in strictly increasing time order. In
  `tracks`, time and delay are in seconds. For an explicitly authored support
  schedule, `overlay` uses fractions of the cycle (0 to 1).
  `length` can trim or extend a direct clip. No unnamed or automatic motion is added.
- Rotation is in degrees about the bone's own axes, applied Z, then X, then Y. Translation is in
  recipe units along the parent's axes. Motion eases between keys. Keep each turn between two
  keys under 180 degrees.
- `bone:NAME.slide` moves a part that has a [slide](rig-controls.md#slide-a-part-along-a-line)
  along its line. Its keys are `[t, distance]`, within the part's limits.
- `bone:NAME.glide` moves a limb's root over the body, if it has a [glide](glides.md). Its keys
  are `[t, along]` or `[t, along, across]`.
- `driver:NAME` moves many bones from one 0 to 1 value. See [drivers](drivers.md).
- `shape:NAME` swells or reshapes the skin by a value from 0 to 1. See [shapes](shapes.md).
- `chain` repeats the keys down the bones that follow, each `delay` later than the one before.
- In a loop, make the last key match the first.
- These offsets start from rest or layer on an explicitly scheduled support cycle. Requested springs run after them. They can lift a
  planted foot; baked joint ranges are verified, not a proxy for natural motion.
  Inspect the clip and run `check` on the final export.

### Carry motion through intermediate keys

Array tracks ease to each key (the pose-blocking default). For a moving
translation, orientation or morph that should not pause at every key, opt into a
continuous track:

```json
"tracks": {
  "bone:head.translation": {"interpolation":"continuous",
    "keys":[[0,0,0,0],[0.5,0,0.02,0],[1,0,0.04,0]]},
  "shape:pouch": {"interpolation":"continuous",
    "keys":[[0,0],[0.5,0.4],[1,0.8]]}
}
```

Continuous translation and shape values use the same shape-preserving
component curves as an authored root journey. Moving middle keys carry
speed; a held value or reversal still brakes, and the ends of a one-shot
ease in/out. Each component stays between adjacent keyed values. Use
`"interpolation":"eased"` (or ordinary arrays) for pose-blocking keys; the
default is unchanged. `tracks` remain seconds, `overlay` remains phase
0–1, and translation chains/delay still follow those time units. A
continuous local loop must start and end at the same value; if its keys
cover the full cycle, the tangent carries through the seam, otherwise the
unkeyed time holds. These are local authoring curves, sampled at the clip
rate; exported interpolation still uses the baked keys, and other motion
constraints can alter the final motion.

Rotation tracks may also use `"interpolation":"continuous"`. Key values
remain degrees in the existing local Euler convention, but each keyed
orientation becomes a unit quaternion. The curve carries a shared physical
angular tangent through intermediate keys, with time-aware speed limits;
equal orientations hold and reversals brake. It follows the shortest turn
between each pair of keyed orientations, including across +180/-180.
To author an intentional spin, give intermediate orientations with every
relative turn strictly less than 180 degrees; exact half-turn pairs are
ambiguous and refused. A 0-to-360 pair alone is a hold, not a spin. A
rotational loop closes on the same physical orientation (0 and 360 can
match), not necessarily the same Euler numbers. The curve's derivative
bound must fit the baked sample rate; raise fps or spread the keys if
the turn moves too far per saved interval.

Implicit and explicit eased rotations retain the original Euler
pose-blocking sampler. Drivers, slide/glide and procedural body tracks do
not take this option. Continuous clips work on the same axial and spineless
direct bone and shape routes; continuous angular curves do not infer
anatomically correct joint motion or replace pose/contact review.

For a loop with a chain delay, set length to the time of the last key. Without it, the delay is added to the loop and the motion pauses at the seam.

## Start at the rig's rest pose

A direct authored clip starts from the resolved bind pose. Omit `from` or
write `"from":"rest"`. No hidden stand, breathing, look, gait, planted-foot IK
or tail spring is added. Direct bone, shape and driver tracks, typed ops and
explicitly requested secondary chains work; use `hold` to place a limb, and
declare the intended ground contact. The optional scene journey below is separate
from local motion; without one this route is in place.

```json
"roll_head": {"from":"rest", "length":2, "loop":true,
  "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,0,15],[2,0,0,0]]}}
```

Rest clips do not infer footfall timing from a default gait. A plant/release
op asserts the contact of the authored motion; other support timing is unknown.
Ground clearance remains independent of that intent. Set `ground` to the
actual ground intervals if known.

A body with no spine can also author rest motion on its actual hierarchy:
core, radial arms, socket attachments and custom joint trees. Use rotation and
translation bone tracks, direct shapes, timed keys, and
optionally the root path below. Named/retimed copies work as before. No fake
spine or procedural stroke is used; no footfall intent is inferred. This
direct spineless route does not yet support drivers, procedural body/limb
controls, slides, typed ops (including holds and plants), glides or layering.
Joint limits and actual skin clearance can still be inspected; the tracks
themselves are not IK or a contact solver. For a still rest clip give
`"tracks": {}`, optionally with a length. Core clips must also be declared and authored.

## Travel along an authored path

For a rest clip (the default underlay), including a spineless core, add
`rootMotion` as timed rows
`[seconds, x, y, z, yawDegrees]`. Positions are displacements in recipe
units (scaled once on export); positive yaw turns +Z toward +X. Begin
with `[0,0,0,0,0]` and end at the clip length (inferred if not given).
Path keys carry velocity through intermediate samples and brake at holds
or reversals. One-shots ease in/out at the endpoints; cyclic paths carry
velocity through the displaced seam, keeping constant-speed keys at
constant speed. Equal moving middle keys on a local bone track and path
need not cancel. Matching continuous translation keys and root travel without
yaw can share the same numerical curve, but use a scene hold for a fixed
foot on a rig that supports
hold ops. Both are baked at the
clip's sample rate; yaw is authored unwrapped.
The scene-root track is exported even without `--root-motion`, which
controls the travel export for an explicit scheduled support cycle.

```json
"step": {"from":"rest","loop":true,
  "rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0],[2,0,0,0.4,0]],
  "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,0,8],[2,0,0,0]]}}
```

A traveling loop closes its **local** pose, not the root displacement.
Repeat by composing the cycle's translation once per cycle; a regular
GLB mixer restarts its root track when the clip loops. The first version
requires matching start/end height and facing for looping journeys;
one-shots may turn or climb. On axial rigs, scene holds are solved in the
traveling frame, and authored plant/release events verify rather than invent
contact. Release a fixed scene hold before translating through the
seam. Copying a clip with a scene-fixed hold and a root journey requires
reauthoring its destination anchors, rather than guessing how to rebase
them. Pose/shape tracks remain root-relative internally; previews and
path drawings display the explicitly authored journey, as does the
exported GLB. A cyclic path does not by itself drive the existing passive
loop spring model; use explicit motion refinement if desired. No path or
predefined gait is required.

## Pose the whole body

On axial rigs, these explicitly keyed generic controls can coordinate
several joints in one edit. Use `[t, value]` rows in `tracks` (seconds)
or a support schedule's `overlay` (cycle fractions). Nothing is triggered
by the clip name. On a direct clip with `ground:true`, body controls keep
the bind support contacts using IK, except explicit lifting actions. An
off-ground pose carries the limbs with the body. Declare the joint ranges
needed by every resulting motion, and check the actual pose and reach.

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

These are pose helpers, not prescribed choreography. Key only the controls
you intend and use exact bone tracks or typed ops for motion not covered
here. Use `rig pose` to check reach and deformation without baking motion,
or [holds](holds.md) for a support that must stay at a specific point.

## Move the end of a limb

| Track | Keys | What it does |
| --- | --- | --- |
| `LIMB.hand` | `[t,x,y,z]` | Bends a free chain toward a target in its root's frame. |
| `LIMB.weight` | `[t,0..1]` | How much the explicit hand target counts; requires a hand target. |
| `LIMB.swivel` | `[t,degrees]` | Turns the elbow/knee about the root-to-end line, on a chain with at least three joints. |
| `LIMB.hand_pitch`, `LIMB.hand_yaw`, `LIMB.hand_roll` | `[t,degrees]` | Rotates the terminal bone. |

The target is measured in lengths of the entire chain: X toward its own
side, Y up, Z forward. A limb key such as `arm_L.hand` addresses one side;
the UID `arm.hand` addresses both sides with mirroring. Legs accept swivel
only as a limb channel; use explicit bone keys, IK holds or the support
scheduler for foot placement. Positive swivel turns a forward-bending
joint outward, a backward-bending joint inward.

For exact target assistance, use `rig reach`, or author a
[reach or hold op](motion-ops.md) on the actual limb. Check residuals and
declare bend axes and signed limits rather than treating a requested point
as evidence it is reachable. A scene-fixed foot with authored travel can
be constrained by a scene [hold](holds.md); timed plant/release events verify
actual contact.

`globberator describe --motion RECIPE.json` gives actual bones, limbs,
contacts and declared clips. `rig resolve` reports resolved joint limits.
Both commands report `limbs.restJoints` and contact points in the same
assembled, ground-shifted recipe-unit frame as joint rest positions and
scene hold coordinates. Their `restFrame.recipeToGroundOffset` identifies
the post-assembly floor shift, not a full transform for fitted or
cage-edited geometry; export metres additionally apply the resolved scale.
Construction sockets, layout fits, anatomy and authored joint offsets
retain their unlifted meaning.

## Select authored clips

`motion.include` selects declared clips for export (or use `--clips` for a
one-off command). With no include list, all declarations in `motion.clips`
are exported; if there are none, the output is a rigged mesh without animation.
`motion list` lists the declared routes without baking them. Give each action
a useful name, but do not expect that name to add any motion. Decide the
timing and trajectory from the intended reference, not from a canned cycle.

## Small irregular motion

Something alive is never quite still, and a repeated sway looks mechanical. `drift` lets any track wander a
little, on top of whatever else the clip does with it:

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
  explicit `supportSchedule`. It is at most half the clip. A heavy animal needs a longer one.
- **`chain`** lets the bones listed after it follow a little late, each with some movement of its own.
- **`seed`** picks another wander. The same recipe always gives the same motion.
- A loop closes. An action starts and ends on its own poses.
- It joins the clip's own `tracks`, so holds, planted feet and springs take it into account.

Start small. Drift hides stiffness between poses, but it can't fix a pose or its timing.

## Say when a clip is on the ground

A clip made from `tracks` can swim, climb out of water or stand still, and the engine can't tell which.
Say so with `ground`:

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

`copy` plays another clip as its mirror image, at another pace, backwards or in part. Edit the source and
every copy follows.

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

- **Pace changes everything.** Springs in the source speed up or slow down with it, instead of being worked out
  again. Loose skin is worked out for the copy itself.
- **A walk keeps its footing** at an even pace, because its ground speed changes to match. `timing` that speeds up and
  slows down makes planted feet slide, and the clip reports `motion.unevenPace`.
- **Mirroring needs two like sides.** Partners end in `_L` and `_R`. Joints with no side in their names pair with the one
  that stands opposite. A joint with no partner stays still (`motion.mirrorNoPartner`). One placed
  differently from its partner turns by the same angles, so its grips and contacts may miss
  (`motion.mirrorUneven`). `globberator try --clip` lists these under `warnings`.
- **Travel has its own times.** When the keys are uneven, `travelTimes` in the clip's metadata gives the second of each `travel` row.
  Without it, the rows are evenly spaced.
- **Events are told each time the clip reaches them.** A clip that waits on one tells it once, on arrival.
- A copy takes no `overlay`, `tracks` or `ops`; edit its declared source or author an independent action.

### Checking an exported joint contract

The standard GLB includes the versioned resolved joint motion contract in
scene extras. `check` and `check --glb` measure actual parent-local rotation,
translation and scale against that frozen contract, at each channel's own
keys, adjacent midpoints and held endpoints (including omitted bind channels).
The existing clip check reports the source declaration, observed value,
excess and worst time; undeclared zero range is distinct from explicit fixed.
A changed supplied rig/geometry declaration source is a mismatch, not a new
limit applied retroactively to an old file. Rebuild to use the changed intent.
An external file without the contract is explicitly unmeasured for this check;
a pass on its other clip checks does not verify joint limits.

The scene journey is separate from anatomical rotation/translation: only its
specific exported channels match the recorded journey provenance. Native linear
slides are measured on their declared axis and range. Native surface glides
retain keyed UV provenance and exact carrier-channel identity, but the original
surface patch is not reconstructed from a GLB; the surface constraint remains
partially unmeasured. None of these checks establishes lifelike motion.

## Grade between two authored actions

A blend is an ordinary named clip, not another gait solver. Author the
two endpoints on this rig, then reuse them at any weight and pace:

```json
"medium": {"blend":["slow_step","fast_step"], "weight":0.5},
"medium_quick": {"blend":["slow_step","fast_step"], "weight":0.5, "speed":1.2}
```

- Both sources must be directly authored rest clips, either both cyclic or
  both one-shot, without source clip corrections. Bone rotations, translations, scales and authored shape
  weights are sampled on the same resolved hierarchy. No automatic joint
  authority is granted. Both sources must use explicit rootMotion or neither.
- `weight` is 0–1. `speed` is an optional positive multiplier (default 1).
  For translating clips with same net direction, interpolate the net travel
  distance and the endpoint mean speeds, then divide distance by speed to
  choose the period. In-place actions interpolate duration. The resulting
  root trajectory is interpolated at the same phase as the local pose.
- Matching authored footdown/footup names, ordering and ground interval
  boundaries are aligned automatically. Add `phasePairs` of normalized interior
  phases, e.g. `[[0.3,0.4]]`, to align an additional landmark. Pairs must
  preserve ordering on both sources; opposite/simultaneous vs successive
  support events cannot be mapped by a single increasing clock.
  Unequal phase pairs can change instantaneous travel speed within a cycle
  at the aligned landmarks even when mean pace is correct.
- Inspect the actual animation and run ordinary checks on the destination:
  aligning stance timing does not solve nonlinear IK or guarantee that a
  blended joint moves the support to the intended world position. Author
  a different transition clip for incompatible support topologies (e.g.
  double support vs flight), or when a source requires solved holds,
  glides, layers, settle pressure or procedural secondary motion.
  The initial blend tool refuses ambiguous half-turn or winding changes,
  rather than guessing how a joint should spin.
- The source recipe is still editable; changing either source affects its
  blends. Export the named variants with the normal GLB build; this is
  not a game-engine runtime blend tree.
