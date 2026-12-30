# Design and refine locomotion

Author the trajectory, timing and body transfer for this rig and the brief.
Use direct [tracks and ops](motion-controls.md) or the exact foot paths below;
a [support schedule](gaits.md) is an optional generic generator, not the
starting motion. For flight or swimming set `ground:false`.

## Draw foot paths and let the rig solve the angles

On an axial rig you do not need a rotation key for every leg joint. Author a
clip from rest with a few body keys and one [`hold`](holds.md) op per foot,
each with `"to":"scene"` and an `at` path. The hold solves angles within
declared joint ranges after the body moves.

1. Use `globberator describe --motion RECIPE` to inspect the actual limb
   joints, contacts and ranges. Choose travel, support timing and swing height
   for the brief, not from a generic gait.
2. Add [`rootMotion`](motion-controls.md#travel-along-an-authored-path) for
   travel. Key body carriers with sparse local rotations/translations and
   `"interpolation":"continuous"` for uninterrupted motion through the keys.
   Include weight transfer over the supporting feet. A hip that only hinges
   fore-and-aft cannot compensate for a sideways body shift: declare a
   suitably framed swing cone and twist range where that hip moves sideways,
   and translation ranges on the moving carrier. Keep real anatomical limits.
3. Give each hold `at` rows `[seconds,x,y,z]`: touchdown, the **same position
   at liftoff**, lifted passing point(s), next touchdown. Equal spatial rows
   at different times keep a foot planted; intermediate rows draw the swing.
   Add the corresponding `plant`/`release` ops to verify actual support timing.
   They check contact; the hold path steers the foot.
4. Scene hold coordinates are **grounded recipe units** (x sideways, y up,
   ground at 0, z forward), not metres unless one unit is a metre.
   For a planted foot, use the measured sole in `limbs.contacts.sole` as
   `point` (its absolute grounded rest-frame position, not a local offset),
   draw the `at` path for that same point, and set `turn:true` to retain its
   starting direction relative to the scene. Pose that direction first, or [animate a helper joint](holds.md#steer-position-and-facing-with-a-helper-joint) for changing sole facing. Omit `turn` if the foot should follow the limb.
   Without `point`, the path steers the terminal bone origin, usually above
   the sole; do not put that bone at y=0 just because the foot touches the floor. For a finite [scene object](motion-environment.md#hold-directly-onto-an-object), `to:"scene:NAME"` instead defaults to the sole, with named face/point in metres and sole alignment when neither the hold's `turn` nor its custom grip `point` is supplied. Specify `turn:"sole"` explicitly to align a custom grip, or `true`/`false` for authored facing.
5. With explicit root travel, goals already include the scene displacement.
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

### A long, low four-legged body

Measure the different terminal heights, spread and ranges. For a forefoot
origin 0.055 units above its sole, down at 0.2 s and up at 0.9 s, these
interior path rows hold it still:
```json
[[0.2,0.11,0.055,0.31],[0.9,0.11,0.055,0.31]]
```

Draw the other paths individually, with pelvis/chest motion for deliberate load
transfer; this uses the same solver without a prescribed support order.

If a hold misses, inspect the actual foot paths in `try --clip ACTION
--paths LIMB[,LIMB]`, the grip point, joint limits, body height and reach.
A `turn` goal may be unreachable with the required orientation, even if
the position can be reached. Inspect `holds`, `missedHolds`, support
slide/sink, joint limits and whole-mesh floor checks on the final export;
watch the skin and body transfer at normal speed, not just the gates.

## Coordinate a walk to the body

The explicit schedule invokes the shared contact solver. On three or more
supports it coordinates body transfer. `motion.massCenter` may specify a
recipe-space center of mass when appropriate. Review the plan's support
intervals, requested/attainable travel and feasibility. If a joint cannot
reach the next plant, inspect its declared axis, allowed range and actual
reach rather than widening it arbitrarily.

```sh
globberator motion plan RECIPE --clips ACTION
globberator try RECIPE --clip ACTION --views side,front --paths leg,body
globberator motion balance RECIPE --clip ACTION --out balance.json
```

The report can show `wholeBodyCorrection` and the measured
`gates.behavior.clips.ACTION.ground.support` in the saved report. These are diagnostic observations,
not required pose targets. The body should move deliberately as weight shifts;
watch the actual result at normal speed.

## Secondary motion

Explicit `dynamics` or [swing](swing.md) can add follow-through; none is
inherited from a clip name.

## Review a stride or stroke

Compare local pose closure, travel, body transfer and skin at normal speed.
Use [motion audit](motion-audit.md) on the final export.
