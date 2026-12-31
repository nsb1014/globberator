# Author support timing, and see what a rig can do

Optional periodic scheduler (no named gait); author timing/travel/pose. Other actions: [tracks](motion-controls.md), [ops](motion-ops.md).

## See what a rig can do

`motion list RECIPE`: routes, blocked=unavailable/malformed; available/provisional≠baked verification. `rig resolve`: intent. `globberator motion plan RECIPE [--clips a,b] [--strict]`: capability chains/bones/effectors/contacts, bend axes/rest/limits, spine/tail, supports, pairs tail→head, symmetry/topology; clips engine/reason/schedule/feasibility/ops/diagnostics. Shared bake/list/plan routing in export `dispatch`.

### Routes

`motion.clips` declaration required; name has no effect. Authored tracks/ops/drift/root journey from rest (`tracks:{}` still); explicit support groups/phases/duration or rate/stride; declared copy. Undeclared name/retired generator/malformed clip refused with path.

### Turned trunks

Plans +Z; rotates rig/keys/travel back if local mounts preserve joints. `heading` degrees +Z→+X, `motion.trunkHeading` info; world mounts/uneven scale may crab. `mountLateral`: rest lateral; swing clearance posed-spine axis (world X for world mounts).

### Authored supports

Custom tip with heel+toe, ≥2 joints from top → support keyed by tip; else `authoredContacts` `support:false`. Markers `socket_KEY`, `contact_KEY_heel`, `contact_KEY_toe`, `contact_KEY_NAME` (letters/digits). Width heel-toe roll, radius farthest from sole. Solve heel/sole/toe; extra `markerDrift`; no load/pressure. Game-LOD recheck generated legs only; direct motion also uses definitions. Signed limits; undeclared rotation=0.

## Write a support schedule

```json
"stride_long":{"supportSchedule":{"groups":[["fore_L","hind_R"],["fore_R","hind_L"]],"touchdownPhases":[0,0.5],"duty":0.6,"frequencyHz":1.2,"stride":0.55}}
```

- Required `groups`: every actual support exactly once. Required `touchdownPhases`: one finite [0,1) fraction per group in order; phases may coincide.
- `duty`: planted fraction .05–.95 (outside refused); `frequencyHz` or `period` cycle rate; `stride`: grounded recipe units/cycle, speed=stride×Hz.
- `footRoll`: heel strike/toe-off, default 1 unless set in style.
- `aerial`: permits no-contact intervals, otherwise error with exact gaps (computed at touchdown/liftoff, e.g. alternating .4999 duty → two .0001 gaps). Not dynamics/landing feasibility guarantee.

Sets phase/duty/rate/speed; whole-body default ≥3 supports. `--root-motion` applies displacement once on root, else in place. Clip `style`/phase `overlay` refine, cannot override schedule timing/distance (plan reports competing setting). Plan smallest group/low-support intervals/minimum count; requested phases in `supportSchedule.touchdownPhases`, export events sampled.

### Choose the remaining motion, not just the contact timing

Clip `style` overrides shared `motion.style`; `motion plan` controls show effective values and sources:

- `lift`=1 height multiplier, base .11 reference leg (humanoid) or .16, capped before scaling at .35 shortest support height.
- `bob`=1 multiplier rhythmic body bob (.05 leg length main contribution by stance/swing) incl. extra uncoordinated multi-foot rocking; 0 suppresses those only.
- `settle`=0 extra lowering in leg-length fractions; standing clearance/solver can still lower.
- `wholeBody`=true for ≥3 supports unless set; coordinates transfer, false retains some sway/lean. Two-support sideways shift/roll from phase/stance width, not independently tied to bob.

Generated arcs, settling, lean, lateral transfer; see [direct paths](walks.md).
