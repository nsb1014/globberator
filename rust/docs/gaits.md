# Author support timing, and see what a rig can do

Optional periodic support scheduler; author actual footfall timing, travel and pose. No named gait. Other actions: [bone controls](motion-controls.md), [ops](motion-ops.md).

## See what a rig can do

`motion list RECIPE`: declared routes; `blocked` = unavailable/malformed. `available`/`provisional` are not baked verification; may need explicit limits/reachable targets. `motion plan` explains route; `rig resolve` reports declared intent.

```sh
globberator motion plan RECIPE [--clips a,b] [--strict]
```

`capability`: chains, bones, effectors, contacts, bend axes/rest angles/limits, spine/tail, supports, pairs (tail-to-head), symmetry/topology. `clips`: engine/reason, schedule/feasibility, ops/diagnostics. Bake/list/plan share routing; export `dispatch` repeats it.

### Routes

Export requires `motion.clips` declaration; names have no routing effect.

| Route | When |
| --- | --- |
| authored tracks | Explicit tracks, ops, drift or a root journey from rest; `tracks: {}` is a still clip. |
| support groups | A declared `supportSchedule` with actual groups, phases, duration/rate and stride. |
| copy | The named source is another declared clip. |
| error | An undeclared name, retired generator field, or malformed clip is refused with its path. |

### Turned trunks

Scheduler plans along +Z; rotates rig, keys/travel/root motion back if layout preserves joint positions (local mounts). `heading` = degrees +Z toward +X; `motion.trunkHeading` info. World mounts/uneven bone scales may prevent rotation and gait may crab. `mountLateral`: chain's rest lateral; swing clearance follows posed-spine axis (world X for world mounts).

### Authored supports

Custom tree tip: heel+toe and ≥2 joints from tree top → support keyed by tip name; otherwise `authoredContacts` with `support:false`. Markers: `socket_KEY`, `contact_KEY_heel`, `contact_KEY_toe`, `contact_KEY_NAME` (NAME letters/digits). Width observes heel-toe roll; radius = farthest point from sole. Solves heel/sole/toe, checks extra markers as `markerDrift`. No pressure/load. Game-LOD contact recheck generated legs only. Support definitions apply to direct motion too. Declare signed limits; undeclared rotation = 0.

## Write a support schedule

```json
"stride_long": {"supportSchedule": {"groups": [["fore_L","hind_R"],["fore_R","hind_L"]], "touchdownPhases": [0,0.5], "duty": 0.6, "frequencyHz": 1.2, "stride": 0.55}}
```

| Key | Meaning |
| --- | --- |
| `groups` | Required list of groups of actual support keys. Every support needs exactly one group. No predefined grouping. |
| `touchdownPhases` | Required array of one cycle fraction per group, in group order, each finite and in [0, 1). 0 is the start of the cycle; 0.25 lands a quarter cycle later. Groups may share a phase. |
| `duty` | The fraction of the cycle each foot is planted. Values outside 0.05–0.95, the range the walk solver bakes, are refused rather than clamped. |
| `frequencyHz` or `period` | The cycle rate. |
| `stride` | Ground travel per cycle, in grounded recipe units. The speed is `stride × frequencyHz`. |
| `footRoll` | Scales heel strike and toe-off (default 1). |
| `aerial` | Allows intervals with no foot down. Without it, such an interval is an error naming the interval. Intervals are found exactly, at each support's touchdown and liftoff phase, so two alternating groups at duty 0.4999 report both 0.0001-cycle gaps. This allows scheduling flight, not solving airborne dynamics or guaranteeing a feasible landing: the walk planner may still report infeasibility. |

Schedule sets limb phase offsets/duty/rate/speed; whole-body planning defaults on for ≥3 supports.
- Root displacement is applied once. With `--root-motion` it is on the root; otherwise the clip runs in place.
- With a schedule, explicit `style` and phase `overlay` may refine the result. The schedule owns its timing and distance; a competing setting is reported by the plan.
- The plan reports the smallest group, the low-support intervals and the schedule's minimum support count. `supportSchedule.touchdownPhases` records the requested timing. The exported events reflect sampled contact timing.

### Choose the remaining motion, not just the contact timing

Scheduler generates swing arcs, settling, bob, lateral transfer and lean. Author these controls in clip `style`, alongside `supportSchedule`:

| Style key | Default | What it changes |
| --- | --- | --- |
| `lift` | 1 | Multiplier on the generated swing height. The walking base is 11% of the reference leg length for the humanoid branch, 16% otherwise, capped before scaling by 35% of the shortest support height. Choose clearance from the actual leg and motion. |
| `bob` | 1 | Multiplier on periodic body bob (the main vertical contribution scales with 5% of leg length and stance/swing phase); also scales the extra many-support rocking when uncoordinated. Set 0 to suppress those bob terms, not all vertical or lateral motion. |
| `settle` | 0 | Extra body settling as a fraction of leg length; geometric standing clearance and solver adjustments can still lower the body when 0. |
| `wholeBody` | true for three or more supports unless explicitly set | Enables coordinated support/body transfer; false does not remove all generated sway or leaning. |

A clip-local style overrides the shared `motion.style` where applicable;
`motion plan` reports the effective `lift`, `bob` and `settle` values and their
sources under `controls`.
`supportSchedule.footRoll` (default 1 unless set in style) controls heel strike
and toe-off. The two-support route also estimates sideways shift and roll from
swing phase and stance width; changing `bob` does not control that independently.
The schedule owns timing and travel, so setting a different style frequency or
stride is not a way to change them.

Precise motion: [direct body tracks and paths](walks.md).
