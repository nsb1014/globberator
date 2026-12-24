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

## Canine gallop

Select `gallop` for this gait and `run` for the general one.

This gait has two moments in the air. The hind legs drive the body into a long stretch, the
front paws land one after the other, and then the body flies again with its paws gathered. Watch
that the chest stays whole at full reach, and that the paws turn level before they land.

Set `motion.clips.gallop` to a gait specification without a base or tracks.
The engine merges top-level fields over the quadruped defaults.
`offsets` move each leg along the cycle, and `duty` is the share of it spent planted. Under `legs.foreleg` or `legs.hindleg`, `foldEnd` ends paw
curl, and `reachStart` starts lower-leg extension (defaults to `foldEnd`).
Both use fractions of swing. `reachPastern` is the peak angle in degrees
subtracted from the pastern during reach, returning to zero at touchdown.

## Shoulder travel and limb folding

Pastern controls work only on legs with a pastern between the lower leg and the paw. `curl`
folds the paw as it swings forward, and `reach` turns it back before landing.

A gait can use a limb's existing `girdle` bone to carry its root. In
`legs.foreleg` or `legs.hindleg`, set `girdleCycle` to at least three
evenly spaced `[rise, advance, pitch]` samples starting at that leg's
touchdown, without repeating the first. The first two are recipe units along the parent's
Y and Z, and `pitch` is degrees. The paws stay where they were.

`headNod.bias` lowers the muzzle by so many degrees, half in the neck and half in the
head. The chest and paws don't move.

`bendLimits` in a gait are the least and most the first inner joint bends, in degrees from
straight. A paw may miss its place when a limit is met, so check the feet. `pasternEnd` is
the share of the swing at which the pastern finishes folding, 0.85 by default.

For legs with a separate pastern, the default trot follows the paw through
stance and swing. It adds `pasternBias + pasternFollow * pitch` to the swing
angle before solving for the knee or elbow. Pitch measures the line from the
moving hip or shoulder to the paw target in the YZ plane, in degrees from
down toward the rear. Both controls default to zero when omitted. Tune bias
for the resting segment and follow for the amount of rotation over a stride.
Move the character in game at the speed the clip reports.

An authored `pasternCycle` replaces both the follow and swing
controls with at least three evenly spaced angles in degrees, starting at
touchdown. Positive angles rotate the resting segment about the lateral
axis toward the rear for a vertical segment. The paw target stays fixed
during this rotation. Use it to keep the hock behind the
knee as the paw moves forward under the body.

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

For example, `{"walk":{"period":1}}` under `motion.clips` leaves the stock
animator in charge and reports `/motion/clips/walk/period`. Use a base and
style for a restyled walk. An authored track selects the animator too.
Gait fields work only where the plan names the `quadruped` engine.
