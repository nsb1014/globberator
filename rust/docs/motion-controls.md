# Move a creature

Clip names have no mechanical meaning. Use joint tracks, [typed ops](motion-ops.md), [holds](holds.md) or an [authored foot path](walks.md) as the motion needs. Preview the actual action with `globberator try RECIPE --clip CLIP --views side,front`.

## Move single bones

Use `globberator describe RECIPE.json` to find the exact bone names. A bone on
a limb, an attached part or the spine can receive the same local offset on a
ground, flight or swimming clip. Declare its [joint intent](skeleton.md#constraints) before requesting motion. Undeclared rotation/translation ranges are zero; use the scene root's separate root motion path for travel.

Put this direct-rest clip in `motion.clips`; adapt the named joints to the actual rig.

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

- Direct bone keys use `[t,x,y,z]` in strictly increasing time order. In
  `tracks`, time and delay are in seconds.
  `length` can trim or extend a direct clip.
- Rotation is in degrees about the bone's own axes, applied Z, then X, then Y. Translation is in
  recipe units along the parent's axes. Motion eases between keys. Keep each turn between two
  keys under 180 degrees.
- `bone:NAME.slide` moves a part that has a [slide](rig-controls.md#slide-a-part-along-a-line)
  along its line. Its keys are `[t, distance]`, within the part's limits.
- `bone:NAME.glide` moves a limb's root over the body, if it has a [glide](glides.md). Its keys
  are `[t, along]` or `[t, along, across]`.
- `driver:NAME` moves many bones from one 0 to 1 value. See [drivers](drivers.md).
- Whole-body tracks move several joints together: `crouch`, `body_lift`, `jump`, `body_pitch`,
  `body_roll`, `spine_arch`, `spine_bend`, `spine_twist`, `head_pitch`, `head_yaw`, `head_tilt`,
  `tail_lift`, `mouth`, `arms_up`, `reach`, `grasp`, `finger_curl` and `hand_to_mouth`. See
  [their units and directions](#pose-the-whole-body).
- `LIMB.CHANNEL` steers a limb's end: `hand`, `weight`, `swivel`, `hand_pitch`, `hand_yaw` and
  `hand_roll`. See [how each one works](#move-the-end-of-a-limb).
- `shape:NAME` swells or reshapes the skin by a value from 0 to 1. See [shapes](shapes.md).
- `chain` repeats the keys down the bones that follow, each `delay` later than the one before.
- In a loop, make the last key match the first.
- These offsets start from rest. Requested springs run after them. They can lift a
  planted foot; baked joint ranges are verified, not a proxy for natural motion.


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

Continuous numeric keys (translation and shapes) carry velocity through
intermediate moving keys using shape-preserving component curves. Holds and
reversals brake; one-shots ease at their endpoints. Components stay between
adjacent keys. Full-duration local loops match endpoints and carry tangent
through the seam; unkeyed time holds.

Continuous rotation converts the local Euler keys to unit quaternions,
carrying a shared time-aware angular tangent. It takes the shortest turn
between orientations (including across ±180°), holds equal poses and brakes
at reversals. To spin, key intermediate orientations with each relative turn
strictly under 180°: exact half-turns are refused, 0→360 alone is a hold.
Loops close on physical orientation, not necessarily Euler numbers. Raise
fps or spread keys if the turn exceeds the sample-rate derivative bound.

Both continuous modes work on direct axial and spineless bone/shape tracks;
they are local authoring curves sampled at clip fps, and other constraints
can alter final motion. Default arrays and explicit `"interpolation":"eased"`
keep the pose-blocking sampler (Euler for rotations). Drivers, slides,
glides and procedural body tracks do not take continuous interpolation.
For delayed chain loops, set length to the last key time or the delay
extends the cycle with a pause.

## Start at the rig's rest pose

Omit `from` or set `"from":"rest"`. No hidden stand, breathing, look, gait,
foot IK or spring is added. Author the local tracks, explicit ops and
secondary motion; use `hold` for placement and declare actual ground intent.
Without a scene journey the route is in place.

Plant/release asserts contact; clearance is independently checked on
declared ground intervals. No support timing is inferred.

Spineless cores, radial arms and custom joint trees support direct
rotation/translation tracks, shapes, root path and copies on their own
hierarchy. No drivers, procedural body/limb controls, slides/glides, typed
ops (including holds/plants) or layering yet. Joint limits and skin
clearance are inspectable. For a still clip supply `"tracks": {}` and
optionally a length.

## Travel along an authored path

On direct rest clips, including spineless cores, `rootMotion` rows are
`[seconds,x,y,z,yawDegrees]`: displacement in recipe units, scaled once
on export; positive yaw turns +Z toward +X. Start at `[0,0,0,0,0]` and end
at clip length (inferred if absent). Unwrap yaw. Path curves carry velocity
through keys (constant-speed cyclic keys stay constant speed), brake at
holds/reversals and ease one-shot endpoints. Eased local bone keys need not
cancel similar path keys; matching continuous translation keys without yaw
can share the same curve. For fixed feet use scene holds. Path and local
pose bake at clip fps. Explicit root paths always export.

```json
"step": {"from":"rest","loop":true,
  "rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0],[2,0,0,0.4,0]],
  "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,0,8],[2,0,0,0]]}}
```

A traveling loop closes its **local** pose, not root displacement: compose
travel once per lap; a regular GLB mixer restarts its root track. A loop
must end at the initial height and facing; a one-shot may turn or climb.
Axial scene holds solve in the traveling frame; plant/release events only
verify contact. Release a stationary scene anchor before translating over the
seam, or author a full-cycle sliding hold whose final scene goal is the first
plus the cycle's travel. Copies of a floor hold with explicit root travel reuse
the baked pose and journey. The copy report's `sourceSceneHolds` gives the original
`sourceClip`, `holds` IDs, and `mappedSourceFirmSpans` in the copy's clock; these
are provenance, not newly solved destination holds. Check exported contacts.
Holds on named scene objects (`scene:NAME`) still require direct authoring.
Local pose/shape tracks remain root-relative; preview paths and GLB show actual
travel. A cyclic root journey does not itself drive passive loop springs.

<!-- core-end -->

## Pose the whole body

On axial rigs, these explicitly keyed generic controls can coordinate
several joints in one edit. Use `[t, value]` rows in `tracks` (seconds).
On a direct clip with `ground:true`, body controls keep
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
only as a limb channel; use explicit bone keys or IK holds for foot placement.
Positive swivel turns a forward-bending joint outward, a backward-bending
joint inward.

For a precise end trajectory, author a [hold](holds.md) on the actual limb.
A [moving helper joint](holds.md#steer-position-and-facing-with-a-helper-joint)
also steers the reachable palm/sole facing. A scene-fixed foot can use a scene
hold; plant/release asserts actual contact. `rig reach` measures reach; it
does not author a clip.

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
`motion list RECIPE` lists declared clips without baking them. A `blocked`
entry names the error; structural availability does not verify animation or
joint ranges. `globberator motion plan RECIPE --clips ACTION` explains the
route and diagnostics; `--strict` refuses an invalid plan. Its
`capability` describes actual chains, effectors, contacts, bend axes and limits,
spine and supports. The plan's clip rows identify the engine/reason, ops and
diagnostics; the export report repeats dispatch under `dispatch`.
Use `rig resolve` for resolved rig intent. Clips may be authored from rest
with tracks, ops, drift or an authored root journey, or declared copies
and blends. No action is inferred from a clip name.

## Small irregular motion

A held pose or repeated sway can look mechanical. `drift` adds a little
explicitly requested, deterministic irregular movement:

```json
"rest": {"length": 6, "loop": true, "drift": {
  "bone:head.rotation": {"by": [1.5, 3, 1], "every": 1.6},
  "bone:tail_0.rotation": {"by": [1, 4, 0], "every": 2, "chain": ["tail_1", "tail_2"]},
  "shape:nostril": {"by": 0.3, "every": 0.8}
}}
```

- **`by`** is the furthest it goes from its middle, in the track's own units: degrees, recipe units, or a 0 to 1 value
  for a `shape:`, a `driver:` or a weight.
- **`every`** is about how long it goes one way before it turns, in seconds.
  It is at most half the clip.
- **`chain`** lets the bones listed after it follow a little late, each with some movement of its own.
- **`seed`** picks another wander. The same recipe always gives the same motion.
- A loop closes. An action starts and ends on its own poses.
- It joins the clip's own `tracks`, so holds, planted feet and springs take it into account.

Drift cannot fix poses or timing.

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
| `[[from, to], ...]` | Checks only those times, in seconds. |
| left out | No ground intent inferred from the name; explicit contact operations supply their intent. |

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
- **Pace changes pose and travel together.** A copy retimes authored local motion and explicit `rootMotion` on the same
  clock. Uneven timing can change interpolation; measure exported support contacts rather than assuming a hold is exact.
- **Mirroring needs two like sides.** Partners end in `_L` and `_R`. Joints with no side in their names pair with the one
  that stands opposite. A joint with no partner stays still (`motion.mirrorNoPartner`). One placed
  differently from its partner turns by the same angles, so its grips and contacts may miss
  (`motion.mirrorUneven`). `globberator try --clip` lists these under `warnings`.
- **Travel has its own times.** When the keys are uneven, `travelTimes` in the clip's metadata gives the second of each `travel` row.
  Without it, the rows are evenly spaced.
- **Events are told each time the clip reaches them.** A clip that waits on one tells it once, on arrival.
- A copy takes no `tracks` or `ops`; edit its declared source or author an independent action.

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

A blend is an ordinary named clip, not a gait generator. Author the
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
