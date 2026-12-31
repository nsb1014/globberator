# Move a creature

Clip names no mechanical meaning. [Ops](motion-ops.md), [holds](holds.md), [schedules](gaits.md). `describe RECIPE`: exact bones; [constraints](skeleton.md#constraints), undeclared rotation/translation=0.

## Move single bones

Direct-rest clip in `motion.clips`:

```json
{"from":"rest","length":1.24,"loop":false,"ground":false,"tracks":{
 "bone:spine1.rotation":{"keys":[[0,0,0,0],[0.25,0,5,0],[1,0,0,0]],"chain":["spine2","chest"],"delay":0.08},
 "bone:head.translation":[[0,0,0,0],[0.5,0,0.01,0],[1,0,0,0]]}}
```

- [t,x,y,z] increasing t; tracks/delay seconds, schedule overlay 0–1 phases; length trims/extends. Rotation local degrees order Z/X/Y, translation parent axes recipe units. Default eased, adjacent turns <180°. Loop match first/last.
- `bone:NAME.slide` [slide](rig-controls.md#slide-a-part-along-a-line) [t,distance]; `bone:NAME.glide` [glide](glides.md) [t,along,(across)]; `driver:NAME` [driver](drivers.md)/`shape:NAME` [shape](shapes.md) 0–1.
- chain repeats keys on followers delay apart. Offsets from rest/over schedule; springs after; may lift plant.

### Carry motion through intermediate keys

`"bone:head.translation":{"interpolation":"continuous","keys":[[0,0,0,0],[0.5,0,0.02,0],[1,0,0.04,0]]}`
Continuous translation/shape carries velocity, preserves range; holds/reversals brake, one-shot ends ease; full loop matches endpoint/tangent, unkeyed holds. Rotation Euler→unit quaternion, time-aware angular tangent shortest turn incl ±180°; equal/reversed poses brake. Spins require relative turns <180° (half-turn refused; 0→360 alone holds). Physical loop closure not necessarily Euler; fps↑/spread keys for derivative-bound error. Direct axial/spineless bone/shape sampled at fps; later constraints alter. Array/eased = pose-blocking Euler. No continuous drivers/slides/glides/body controls. Delayed chain loop length=last key or delay adds pause.

## Start at the rig's rest pose

Omit from/rest: no implicit stand/breathe/look/gait/IK/spring; explicit tracks/ops/secondary/holds, no journey=in-place. Plant/release checks, no inferred timing.
Spineless/radial/custom trees: only direct rotation/translation, shapes/root path/copy; no drivers/body/limb controls/slide/glide/typed ops (holds/plants)/layering. `tracks:{}` still, optional length.

## Travel along an authored path

`"rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0],[2,0,0,0.4,0]]`: [seconds,x,y,z,yawDegrees], recipe units scaled once; +yaw +Z→+X; first zero, last length (infer if absent), unwrap yaw. Carries velocity, constant-speed cyclic, brakes holds/reversals/eases one-shot ends. Eased local keys may not cancel; continuous translation without yaw can share curve. Baked at fps, explicit travel exports without --root-motion (schedule flag).
Travel loop closes local pose, height/facing not displacement; compose lap once (ordinary GLB restarts root). One-shot turns/climbs. Axial scene holds solve world; plant/release verify. Release fixed anchor before traveling seam; copy requires destination anchors. Pose/shapes root-relative; path alone doesn't drive passive springs.

- Whole-body tracks move several joints together: `crouch`, `body_lift`, `jump`, `body_pitch`,
  `body_roll`, `spine_arch`, `spine_bend`, `spine_twist`, `head_pitch`, `head_yaw`, `head_tilt`,
  `tail_lift`, `mouth`, `arms_up`, `reach`, `grasp`, `finger_curl` and `hand_to_mouth`. See
  [their units and directions](#pose-the-whole-body).
- `LIMB.CHANNEL` steers a limb's end: `hand`, `weight`, `swivel`, `hand_pitch`, `hand_yaw` and
  `hand_roll`. See [how each one works](#move-the-end-of-a-limb).

<!-- core-end -->

## Pose the whole body

Axial [t,value] tracks seconds/overlay phase. ground:true bind supports IK except explicit lifts; off-ground follow body.

| Track | Unit | Positive |
|---|---|---|
| `crouch`, `body_lift` | leg lengths | lower/raise |
| `jump` | 0–1 | raise body+feet by value×max(.6 mean support-chain length,.8 trunk hub vertical radius); ground:false airborne |
| `body_pitch`, `body_roll` | degrees | front down about hips, left up respectively |
| `spine_arch`, `spine_bend`, `spine_twist` | degrees | both ends down, both left, front left-up hips steady respectively |
| `head_pitch`, `head_yaw`, `head_tilt` | degrees | face down, left, left-up (adjacent trunk may share) |
| `tail_lift` | degrees | tail up |
| `mouth` | 0–1 | declared jaw hinge fraction |
| `arms_up`, `reach` | 0–1 | raise/reach forward |
| `grasp`, `finger_curl` | 0–1 | grip/digit hinges |
| `hand_to_mouth` | 0–1 | first arm to params.cap:"mouth" part with jaw hinge |

## Move the end of a limb

`LIMB.hand` [t,x,y,z] free chain target root frame, full chain lengths; X own-side Y up Z forward. `LIMB.weight` [t,0..1] requires hand. `LIMB.swivel` [t,degrees] elbow/knee around root-end line ≥3 joints; + outward forward-bend/inward backward. `LIMB.hand_pitch`, `LIMB.hand_yaw`, `LIMB.hand_roll` [t,degrees] terminal. arm_L one, arm mirrored; leg only swivel (foot via keys/holds/schedule). [Hold/helper](holds.md#steer-position-and-facing-with-a-helper-joint): precise path/facing. 
`describe --motion RECIPE`/`rig resolve`: bones/limbs/contacts/clips/limits. limbs.restJoints/contacts grounded recipe frame incl scene holds/joint rest. restFrame.recipeToGroundOffset=floor shift not cage/fit transform, export scale once. Construction sockets/layout/anatomy/joint offsets unlifted.

## Select authored clips

motion.include or --clips; omitted all, none rig without animation. motion list routes without bake.

## Small irregular motion

`"drift":{"bone:head.rotation":{"by":[1.5,3,1],"every":1.6},"shape:nostril":{"by":0.3,"every":0.8}}`
by maximum from middle in track units (degrees/recipe units/0–1 shape, driver, weight); every approximate direction duration seconds or schedule fraction ≤half clip; chain followers delayed and independent movement; seed deterministic alternate. Loop closes, one-shot own ends; joins tracks so holds/plants/springs see drift.

## Say when a clip is on the ground

`ground:true` checks skin penetration and planted slide/sink; false off-ground; [[from,to],...] only specified seconds/schedule fractions. Absent no name inference, ops/schedule supply intent. Copy retimes source; floor Y=0 (not water/ledge); [pads](pads.md) flatten belly/flank.

## Reuse a clip

`"snap":{"copy":"strike_L","mirror":true,"timing":[[0,0],[1,0.3],[1.1,0.6],[1.6,1.2]]}`
copy declared source even copy/not exported; mirror swaps sides/footfalls/grips; speed multiplier negative reverse OR length seconds fit OR timing [here,source] eased time rows, repeat source holds, trim interior; loop override. Source edits propagate; no overlay/tracks/ops on copy.
Springs retime, loose skin re-solves. Even pace footing preserved; uneven may slide (motion.unevenPace). Partners _L/_R or opposite unsided; unpaired still (motion.mirrorNoPartner); different placement misses (motion.mirrorUneven). travelTimes seconds per uneven travel row else evenly spaced. Event repeats each arrival, held once.

### Checking an exported joint contract

Versioned GLB scene extras; check/check --glb measure parent-local rotation/translation/scale own keys/mids/held endpoints incl bind omissions. Declaration/value/excess/worst time; undeclared zero≠explicit fixed. Changed rig/geometry mismatch needs rebuild, not retroactive constraints; external contract absent unmeasured. Journey separate, only matching channel provenance. Slides axis/range; glides keyed UV/carrier identity, host not reconstructed (partially unmeasured).

## Grade between two authored actions

`"medium":{"blend":["slow_step","fast_step"],"weight":0.5,"speed":1.2}`
Direct-rest same rig, both cyclic/one-shot, no corrections, both rootMotion or neither; sampled rotation/translation/scale/shapes. Weight 0–1, speed positive default 1; same-direction distance/mean speed interpolate, period=distance/speed; in-place interpolate duration; root/pose common phase.
Match footdown/up names/order/ground boundaries; normalized interior phasePairs e.g. [[0.3,0.4]], both increasing; simultaneous vs successive/opposite incompatible single clock. Unequal pairs vary instantaneous speed. No nonlinear IK/support solve; incompatible topology or solved holds/glides/layers/settle/secondary need separate transition. Half-turn/winding ambiguity refused. Source edits propagate; baked named variants, no runtime tree.
