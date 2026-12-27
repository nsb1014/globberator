# Tune a walk, a gallop or a fin stroke

Settings for the clips the engine generates. To set which feet move together and how fast, see [gaits](gaits.md).
To layer keys on top, see [bone controls](motion-controls.md).

## Coordinate a walk to the body

On a creature with three or more walking legs, set `motion.wholeBody` to `true` and include
`walk`. The engine then chooses the order of the feet, the stride and how the body leans, so
that the weight stays over the feet. It applies to `walk` and to clips based on it.

| Set in `motion` | To |
| --- | --- |
| `walkSpeed` | Ask for a speed, in recipe units a second. On a rig at 0.5 m per unit, 1.4 is 0.7 m/s |
| `massCenter` | Say where the weight is, `[x, y, z]` from the ground, when the body isn't evenly heavy |
| `style.offsets` | Pin when a leg steps, as in `{"fore_L": {"walk": 0.18}}`, a share of the cycle. The engine fits the other legs around it |

Run `motion plan RECIPE --clips walk` after each change to scale, stance, weight or legs. It
shows the order of the feet, the speed you asked for and got, the leg that holds it back
and the `stability`. With `--strict` a walk that can't work is refused, not only warned of.

Then look at the clip. Its report has:

- **`wholeBodyCorrection`:** how far legs still pass through each other
  (`maxSweptPenetration`) and how far knees turned out to avoid it (`maxKneeSwivelDeg`, up to
  55). A large turn can twist the skin round the joint.
- **`behavior.clips.walk.ground.support`,** from `check`: the balance measured in the exported
  file. `motion plan` only predicts it, on level ground.

## Secondary motion on a coordinated walk

Tails swing by default. Other limbs, and `prims` parts with a chain, swing when they have
[`dynamics`](loose.md). The engine turns the swing down when it would go too far (30° over the
chain), move too fast (150° a second), or push a bone into the ground, the trunk or a
leg. The report's `secondary` shows how much was kept.

A bone that you key yourself doesn't swing, and nor do the bones above it.

## Author other locomotion

Start with the action's actual support timing. The generic [gait schedule](gaits.md)
sets support groups, touchdown phases, duty, frequency, stride and optional
aerial intervals. For distinctive motion, use direct joint
[tracks and typed operations](motion-controls.md) with the actual declared
joint axes and ranges. The former role-based quadruped gallop and its per-role
girdle/pastern fields are retired. There is no automatic dog-specific fallback.

## Paired fin stroke

Both fins lift together. Each successive section trails its parent. In front
view the tips should finish the previous stroke as the roots reverse. In top
view the disc should narrow as the fins rise without sweeping back like oars.

Fit the stroke to your own fin chain. A `swim`
base on a paddling rig can opt into `finWave`. Its `limb` names a paired fin.
Supply one angle per segment from root to tip, excluding the terminal bone.
`bend` sets lift, `harmonic` shapes the stroke at twice the frequency and
`feather` twists the local section. `lag` and `harmonicLag` delay each successive
joint. Angles and phase lags are degrees. Body `pitch` uses degrees and
`heave` uses recipe units. Optionally supply a `tail` UID with `tailPitch`
and `tailYaw` per segment.
Keep at least 24 samples per stroke. Plain swim clips retain the paddle motion.

## See which settings a clip uses

Run `globberator motion plan RECIPE --clips walk`. It lists the settings that do nothing, and
`--strict` refuses them. A build says the same in each clip's `dispatch`.

For a restyled walk use a base and style; put explicit timing in `gait`.
A top-level legacy period or role-specific motion field is refused with an
actionable path, rather than silently selecting another animator.
Gait fields work only where the plan names the `quadruped` engine.
