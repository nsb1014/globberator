# Design and refine locomotion

Author the trajectory, timing and body transfer for this rig and the brief.
Use direct [tracks and ops](motion-controls.md) or explicit foot paths as needed.
For flight or swimming set `ground:false`.

## Migrate an old recipe

`motion.clips.NAME.supportSchedule` is no longer accepted; `motion.removedSupportSchedule`
names the clip path instead of silently substituting another motion. Existing exported GLBs
still play. Keep the desired duration and travel, then author body and joint
tracks, timed ops or holds, and explicit [`rootMotion`](motion-controls.md#travel-along-an-authored-path)
if the clip should travel. Move former phase-based `overlay` keys into `tracks`
and convert their times (phase × clip duration) to seconds. Do the same for
phase-based ops and ground intervals. Legacy global `motion.style`, `motion.wholeBody`
and `motion.walkSpeed`, and clip-local `style`, `overlay`, `wholeBody`, `walkSpeed`
and `trunkFlexibility`, are rejected at their paths (`motion.removedGaitControl`).
Global `motion.trunkFlexibility` remains diagnostic intent, not a motion generator.
Express lift, settling, body transfer and facing in authored keys. Contact events
check support, not gait generation.

## Draw foot paths and let the rig solve the angles

On an axial rig you do not need a rotation key for every leg joint. One
option is a clip from rest with body keys and one [`hold`](holds.md) op per foot,
each with `"to":"scene"` and an `at` path. The hold solves angles within
declared joint ranges after the body moves.

- `globberator describe --motion RECIPE` reports the actual limb
  joints, contacts and ranges. Choose travel, support timing and swing height
  for the brief, not from a generic gait.
- [`rootMotion`](motion-controls.md#travel-along-an-authored-path) gives
  explicit travel. Body carriers can use sparse local rotations/translations and
  `"interpolation":"continuous"` for uninterrupted motion through the keys.
  Include weight transfer over the supporting feet. A hip that only hinges
  fore-and-aft cannot compensate for a sideways body shift: declare a
  suitably framed swing cone and twist range where that hip moves sideways,
  and translation ranges on the moving carrier. Keep real anatomical limits.
- Each hold's `at` rows can describe `[seconds,x,y,z]`: touchdown, the **same position
  at liftoff**, lifted passing point(s), next touchdown. Equal spatial rows
  at different times keep a foot planted; intermediate rows draw the swing.
  Add the corresponding `plant`/`release` ops to verify actual support timing.
  They check contact; the hold path steers the foot.
- Scene hold coordinates are **grounded recipe units** (x sideways, y up,
  ground at 0, z forward), not metres unless one unit is a metre.
  For a planted foot, use the measured sole in `limbs.contacts.sole` as
  `point` (its absolute grounded rest-frame position, not a local offset),
  draw the `at` path for that same point, and set `turn:true` to retain its
  starting direction relative to the scene. Pose that direction first, or [animate a helper joint](holds.md#steer-position-and-facing-with-a-helper-joint) for changing sole facing. Omit `turn` if the foot should follow the limb.
  Without `point`, the path steers the terminal bone origin, usually above
  the sole; do not put that bone at y=0 just because the foot touches the floor. For a finite [scene object](motion-environment.md#hold-directly-onto-an-object), `to:"scene:NAME"` instead defaults to the sole, with named face/point in metres and sole alignment when neither the hold's `turn` nor its custom grip `point` is supplied. Specify `turn:"sole"` explicitly to align a custom grip, or `true`/`false` for authored facing.
- With explicit root travel, goals already include the scene displacement.
  Do not subtract travel from a plant. In a straight traveling loop, the
  final goal of a full-cycle foot path is the first plus the cycle's travel;
  local body tracks close. A stance across the seam must be constant on each
  side in its respective cycle's scene coordinates.

### An upright two-legged body

Illustrative fragments, not a complete clip: a 1.4-second cycle, 0.42 units
of travel, with the foot origin 0.04 units above its sole.

```json
{"rootMotion":[[0,0,0,0,0],[1.4,0,0,0.42,0]],
 "tracks":{"bone:pelvis.translation":{"interpolation":"continuous",
   "keys":[[0,0,-0.03,0],[0.17,0.021,-0.045,0],[0.43,0.03,-0.02,0],
           [0.7,0,-0.03,0],[0.87,-0.021,-0.045,0],[1.13,-0.03,-0.02,0],
           [1.4,0,-0.03,0]]}}}
```

```json
{"id":"leftFoot","op":"hold","limb":"leg_L","to":"scene","turn":true,"end":1.4,
 "at":[[0,0.094,0.04,0.063],[0.868,0.094,0.04,0.063],
       [1.0,0.094,0.116,0.163],[1.2,0.094,0.111,0.393],
       [1.4,0.094,0.04,0.483]]}
```

The left foot stays at z=0.063 until 0.868 s, then travels through its
lifted arc and lands 0.42 units farther forward. Draw a separate path for
the right foot: in this example, retain its previous touchdown through
0.168 s, lift, plant at 0.7 s and stay there to the cycle end. Its endpoint
also advances exactly 0.42 units from its start. Include both holds and
their matching plant/release events, and declare the actual sideways
motion at the hips and body.

### A runnable four-legged example

This complete small rig and authored clip is the same as the
[`hold_loop_four_planted.json` loop regression fixture](../crates/gb-tools/tests/fixtures/hold_loop_four_planted.json).
It travels 0.34 recipe units in 1.16 s; each leg has its own timed path, with
equal spatial rows through its planted interval and a lifted passing point.
The local pelvis track closes and every scene-path endpoint advances 0.34
units. `ground:false` isolates the hold/loop test, not certification of ground
contact. These goals steer the terminal origins, so the y values are not sole
heights.

Copy the JSON into `walk.json` and run
`globberator try walk.json --clip walk --paths fore,hind --views side,front`,
or `globberator build walk.json --clips walk --out walk-export` to review the
actual export.

```json
{
  "format": "globberator.recipe",
  "version": 1,
  "name": "hold_loop_four_planted",
  "clay": {"voxel":0.02,"smoothing":2},
  "spine": [{"id":"r0","y":0.3,"z":-0.35,"w":0.12,"h":0.1},{"id":"r1","y":0.3,"z":0.35,"w":0.12,"h":0.1}],
  "rig": {"spine":[{"name":"pelvis","station":"r0"},{"name":"chest","station":"r1"}],"constraints":{"fore_0_L":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"fore_0_R":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"fore_1_L":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"fore_1_R":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"fore_end_L":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"fore_end_R":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"hind_0_L":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"hind_0_R":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"hind_1_L":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"hind_1_R":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"hind_end_L":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"hind_end_R":{"type":"free","forward":[0,0,1],"up":[0,1,0]},"pelvis":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]},"chest":{"type":"free","forward":[0,0,1],"up":[0,1,0],"translation":[[-1,1],[-1,1],[-1,1]]}}},
  "body": {"part":"spine_body","params":{"caps":"taper"}},
  "limbs": [{"uid":"fore","generator":"chain","role":"leg","mount":{"bind":["r0","r1",0.9],"theta":-15,"depth":0.8},"segments":[[0.2,-0.08,-0.03],[0.05,-0.2,0]],"radii":[0.06,0.045,0.035]},{"uid":"hind","generator":"chain","role":"leg","mount":{"bind":["r0","r1",0.1],"theta":-15,"depth":0.8},"segments":[[0.2,-0.08,0.03],[0.05,-0.2,0]],"radii":[0.06,0.045,0.035]}],
  "parts": [],
  "motion": {"fps": 30, "clips": {"walk": {
    "from": "rest",
    "ground": false,
    "length": 1.16,
    "loop": true,
    "rootMotion": [[0,0,0,0,0],[1.16,0,0,0.34,0]],
    "tracks": {"bone:pelvis.translation":{"interpolation":"continuous","keys":[[0,-0.025,-0.012,0],[0.29,0,-0.012,0],[0.58,0.025,-0.012,0],[0.8699999999999999,0,-0.012,0],[1.16,-0.025,-0.012,0]]}},
    "ops": [
      {"id":"hind_L","op":"hold","limb":"hind_L","to":"scene","turn":true,"end":1.16,"at":[[0,0.343,0.0305,-0.1225],[0.87,0.343,0.0305,-0.1225],[1.015,0.343,0.0955,0.0475],[1.16,0.343,0.0305,0.2175]]},
      {"id":"fore_L","op":"hold","limb":"fore_L","to":"scene","turn":true,"end":1.16,"at":[[0,0.343,0.0305,0.1225],[0.145,0.343,0.0955,0.2925],[0.29,0.343,0.0305,0.4625],[1.16,0.343,0.0305,0.4625]]},
      {"id":"hind_R","op":"hold","limb":"hind_R","to":"scene","turn":true,"end":1.16,"at":[[0,-0.343,0.0305,-0.2925],[0.29,-0.343,0.0305,-0.2925],[0.435,-0.343,0.0955,-0.1225],[0.58,-0.343,0.0305,0.0475],[1.16,-0.343,0.0305,0.0475]]},
      {"id":"fore_R","op":"hold","limb":"fore_R","to":"scene","turn":true,"end":1.16,"at":[[0,-0.343,0.0305,0.2925],[0.58,-0.343,0.0305,0.2925],[0.725,-0.343,0.0955,0.4625],[0.87,-0.343,0.0305,0.6325],[1.16,-0.343,0.0305,0.6325]]}
    ]
  }}}
}
```

The six-legged [`hold_loop_six_cross.json` fixture](../crates/gb-tools/tests/fixtures/hold_loop_six_cross.json)
is another complete runnable recipe. It travels 0.24 units in 1.16 s; three
swing paths cross the loop boundary while their first and final goals agree
after adding travel. From the repository root, for example:

```sh
globberator build rust/crates/gb-tools/tests/fixtures/hold_loop_six_cross.json --clips walk --out six-leg-export
```

Both examples use authored timing, `ground:false` and deliberately simple
test geometry, not a stock motion or prescribed support order for other creatures. Full-loop
sliding holds bake at least 65 keys (or more at higher fps) and preserve
matching endpoints through the seam. A pose that reaches its scene goals
is not necessarily anatomically plausible or free of ground penetration.
For a grounded clip, declare the actual ground intervals, measured contact
points and any intended plant/release events; inspect the exported skin.

If a hold misses, inspect the actual foot paths in `try --clip ACTION
--paths LIMB[,LIMB]`, the grip point, joint limits, body height and reach.
A `turn` goal may be unreachable with the required orientation, even if
the position can be reached. Inspect `holds`, `missedHolds`, support
slide/sink, joint limits and whole-mesh floor checks on the final export;
watch the skin and body transfer at normal speed, not just the gates.

## Coordinate a walk to the body

Author the body transfer with keyed joints or [body controls](motion-controls.md#pose-the-whole-body).
Holds solve specified limb goals, not a body trajectory. `motion.massCenter`
may specify a recipe-space center of mass for diagnostic measurements.
If a joint cannot reach the next plant, inspect its declared axis, allowed range
and actual reach rather than widening it arbitrarily.

```sh
globberator motion plan RECIPE --clips ACTION
globberator try RECIPE --clip ACTION --views side,front --paths leg,body
globberator motion balance RECIPE --clip ACTION --out balance
```

The optional ground check can report measured
`gates.behavior.clips.ACTION.ground.support` in the saved report; `motion balance`
measures an authored clip, not a target the clip must satisfy. Watch the body and
skin at normal speed through weight transfer and contact.

## Secondary motion

Explicit `dynamics` or [swing](swing.md) can add follow-through; none is
inherited from a clip name.

## Review a stride or stroke

Compare local pose closure, travel, body transfer and skin at normal speed.
Use [motion audit](motion-audit.md) on the final export.
