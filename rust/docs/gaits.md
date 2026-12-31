# Author support timing, and see what a rig can do

Optional periodic scheduler with no named gait. Author timing, travel and pose. For other actions, see [tracks](motion-controls.md) and [ops](motion-ops.md).

## See what a rig can do

`motion list RECIPE` reports routes. Blocked means unavailable or malformed; available and provisional do not confirm the baked result. `rig resolve` reports intent.

`globberator motion plan RECIPE [--clips a,b] [--strict]` reports:
- Capabilities: chains, bones, effectors, contacts, bend axes, rest angles, limits, spine and tail, supports, pairs (tail to head), symmetry and topology.
- Clips: engine, reason, schedule, feasibility, ops and diagnostics.

The bake, list and plan share routing; export `dispatch` repeats it.

### Routes

A `motion.clips` declaration is required; the name has no effect. A direct-rest clip can use authored tracks, ops, drift or a root journey (`tracks:{}` gives a still clip). A support schedule requires explicit groups, phases, duration or rate, and stride. A copy refers to another declared clip. Undeclared names, retired generator fields and malformed clips are refused with their path.

### Turned trunks

The scheduler plans along +Z, then rotates rig, keys and travel back if local mounts preserve joint positions. `heading` is in degrees from +Z toward +X. `motion.trunkHeading` gives information. World mounts or uneven scales may make the gait crab sideways. `mountLateral` gives rest lateral direction. Swing clearance follows the posed spine axis, or world X for world mounts.

### Authored supports

A custom tip with heel and toe, at least two joints from the top, becomes a support keyed by tip name. Otherwise `authoredContacts` has `support:false`.

Markers: `socket_KEY`, `contact_KEY_heel`, `contact_KEY_toe`, `contact_KEY_NAME` (letters or digits). Width measures heel-toe roll; radius is the farthest point from the sole. The solver uses heel, sole and toe, reporting extra markers as `markerDrift`. It does not solve load or pressure. Game-LOD rechecks cover generated legs only. Direct motion also uses support definitions. Declare signed limits; undeclared rotations are zero.

## Write a support schedule

```json
"stride_long":{"supportSchedule":{"groups":[["fore_L","hind_R"],["fore_R","hind_L"]],"touchdownPhases":[0,0.5],"duty":0.6,"frequencyHz":1.2,"stride":0.55}}
```

- `groups` is required. Include each actual support exactly once. `touchdownPhases` is required: one finite fraction in [0,1) per group, in group order. Phases may coincide.
- `duty` is the planted fraction, from 0.05 to 0.95. Other values are refused.
- `frequencyHz` or `period` sets cycle rate. `stride` is travel per cycle in grounded recipe units. Speed is stride times frequency in Hz.
- `footRoll` scales heel strike and toe-off. Default is 1 unless set in style.
- `aerial` permits intervals without contact. Otherwise the plan reports an error with exact gaps, calculated at touchdown and liftoff (for example, two groups alternating at duty 0.4999 leave two gaps of 0.0001 cycles). This does not solve airborne dynamics or guarantee landing feasibility.

The schedule sets phase, duty, rate and speed. Whole-body planning defaults on for at least three supports. `--root-motion` applies displacement once on the root; otherwise motion is in place.

Clip `style` and phase `overlay` refine the result but cannot override schedule timing or distance. The plan reports competing settings, the smallest group, low-support intervals and minimum support count. `supportSchedule.touchdownPhases` records requested phases; export events are sampled contact times.

### Choose the remaining motion, not just the contact timing

Clip `style` overrides shared `motion.style`. `motion plan` shows effective controls and sources.

- `lift` defaults to 1 and scales swing height. The base is 0.11 of reference leg length for a humanoid and 0.16 otherwise, capped before scaling at 0.35 of shortest support height.
- `bob` defaults to 1 and scales rhythmic body bob (main contribution is 0.05 of leg length by stance or swing phase) and extra uncoordinated multi-foot rocking. Zero suppresses those terms only.
- `settle` defaults to 0; extra lowering is measured in fractions of leg length. Standing clearance and solver adjustments can still lower the body.
- `wholeBody` defaults to true for three or more supports unless set. It coordinates transfer. False retains some sway and lean. Two-support sideways shift and roll derive from phase and stance width, not independently from bob.

The scheduler generates arcs, settling, lean and lateral transfer. See [direct paths](walks.md).
