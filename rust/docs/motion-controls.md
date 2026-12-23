# Direct bone controls

Use `globberator describe RECIPE.json` to find the exact bone names. A bone on
a limb, an attached part or the spine can receive the same local offset on a
ground, flight or swimming clip. The scene root is reserved for root motion.

For a named clip in `motion.clips`, supply `base` and `overlay` to layer
offsets on a supported procedural clip. This fragment applies a traveling
bend to a dog's spine.

```json
{
  "base": "walk",
  "overlay": {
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
  `overlay`, time and delay are fractions of the recorded clip (0 to 1).
  For a new action, omit `base` and put the keys in `tracks` in seconds.
  Its default duration includes the last child's delay. Explicit `length`
  can trim or extend the recording. A looping action plays over an idle that
  fits whole breaths into it, or holds still when it lasts under 3 seconds. Actions are limited to eight million
  bone samples across all frames.
- Rotation adds right-handed local Euler angles in degrees, applying Z,
  then X, then Y. Translation adds a vector in the parent's frame in recipe
  units. The baker eases each component between keys. For fast turns use
  enough frames to keep consecutive rotations below 180 degrees.
- `bone:NAME.slide` moves a part that has a [slide](rig-controls.md#slide-a-part-along-a-line)
  along its line. Its keys are `[t, distance]`, within the part's limits.
- `bone:NAME.glide` moves a limb's root over the body, if it has a [glide](glides.md). Its keys
  are `[t, along]` or `[t, along, across]`.
- `driver:NAME` moves many bones from one 0 to 1 value. See [drivers](drivers.md).
- `shape:NAME` swells or reshapes the skin by a value from 0 to 1. See [shapes](shapes.md).
- A plain array addresses one bone. The object form optionally repeats the
  curve down a list of direct children in the exported hierarchy. Each step
  adds the given nonnegative delay, default zero. Loops wrap the delay and
  close on the first pose. Write matching endpoints for a smooth seam.
  One-shot clips hold the nearest key outside the specified times.
- Direct offsets compose in recipe order, with `tracks` first and
  `overlay` second. They follow procedural posing and IK, and precede spring
  dynamics. A bone moves its descendants. Offsets can change segment lengths,
  break foot planting or exceed joint limits. Footfall events still describe
  the underlying gait. Review the rendered strip and run `check` on the
  exported motion before accepting changes.

## Start from a generated clip

`idle`, `walk`, `run`, `hop`, `fly`, `glide`, `swim` and the others that `animations list` offers are
generated from the skeleton. They are starting points. They know the legs' lengths, not the animal's
character, so watch each one at normal speed, then change its `style`, layer tracks on it with `base` and `overlay`, or
[write the gait](motion-ops.md) yourself.

- **Give the creature its real size** with `scale`, for example `{"measure": "height", "meters": 0.12}`. Then
  small animals step, flap and swim faster than large ones. Without it, one recipe unit counts as a metre.
- **`motion.walkSpeed`** is the walk's speed in recipe units per second. A slower walk takes fewer and shorter
  steps. A tortoise needs it, because its short legs would otherwise scurry. If `style.frequency` is set, it decides
  how often the legs step, and only the length of the step follows the speed. A speed the legs
  cannot reach is lowered, and the clip's `dispatch.controls.walkSpeed` says to what and why.
- **`style.bob`** scales how far the body rides up and down. With five legs or more it also rocks and sways. Use 0
  for a body that glides level.
- **In flight the legs fold up along the belly.** For another pose, such as a heron's trailing legs, give the limb
  an `air` pose in `articulation`.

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
- **`every`** is about how long it goes one way before it turns: seconds, or a share of the clip when it has a
  `base`. It is at most half the clip. A heavy animal needs a longer one.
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
| `[[from, to], ...]` | Checks only those times. They are seconds, or 0 to 1 in a clip with a `base`. |
| left out | Checks the whole clip and only warns, unless an op in it plants a foot. |

- A clip with a `base` follows it: `walk` is on the ground and `swim` is not. Set `ground` to change that.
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
| `copy` | The clip to play, built in or authored. It can be a copy itself, and it need not be exported. |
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
  (`motion.mirrorUneven`). `pf rust try --clip` lists these under `warnings`.
- **`timing` keeps its rows exactly.** Each row, footfall, event and grip gets its own key, and the source's own keys are
  added where it plays faster than the frame rate. Between keys, a change of pace is a series of straight steps.
- **Travel has its own times.** When the keys are uneven, `travelTimes` in the clip's metadata gives the second of each `travel` row.
  Without it, the rows are evenly spaced.
- **Events are told each time the clip reaches them.** A clip that waits on one tells it once, on arrival.
- A copy takes no `overlay` or `ops`.

## IK controls

Use `KEY.hand` for a target in limb lengths, or `UID.hand` for a mirrored
pair, on ground-pose arms, fins and generic appendages. A weight needs a
matching hand target. Ground legs accept swivel only. Swivel requires an
intermediate joint. Wings, tails, free-motion poses (flight and swimming)
and regrip use their own posing logic. Use direct bone controls for those
poses. Unsupported limb channels return an error naming the affected track.

## Secondary motion on coordinated walks

Set `motion.wholeBody` to `true` to use coordinated walking on a rig with
three or more walking legs. It applies to `walk` and clips based on `walk`.
The gait owns its supports, and the procedural pose owns the arms and folded
wings. Direct bone overlays reserve their affected bones and their ancestors
so a spring cannot move the keyed pose. `tail_lift`, `flap` and matching limb
overlays reserve the corresponding appendage channels.

The existing `dynamics` settings still choose spring chains. Tails use
springs by default. Other limb and chained `prims` parts opt in with a
`dynamics` object. The baker tests one blend for the entire chain and cycle,
then reduces it if the result exceeds rotation, speed, length or clearance
bounds. The cumulative angular deviation across the chain is capped at 30
degrees. Added joint speed is capped at 150 degrees per second. At keys and
midpoints, the check compares segment lengths and checks against the floor
and bone capsules for nearby limbs and the trunk. Existing overlaps at
mounts can remain. Use the exported deformation check for surface clearance.

The clip report lists channel owners, accepted blend, and observed bounds
under `secondary`. `secondarySupportCheck` records contact changes after
springs. `wholeBodyCorrection` reports the walk solver's reach, contact and
clearance measurements before the overlays and spring pass.

## Gaits and strokes

Review the actual named clip in each exported GLB. Select `gallop` for the
dedicated canine gait and `run` for the general one.

### Canine gallop

The canine gallop follows a [slow-motion greyhound](https://commons.wikimedia.org/wiki/File:Slow_motion_of_running_greyhound.webm)
at 4.6–8.0 display seconds and [Muybridge's mastiff](https://commons.wikimedia.org/wiki/File:Dog_Dread_galloping_(rbm-QP301M8-1887-707).jpg).
Use these proxies for the order of poses. Period and excursions are
authored choices. Look for hind drive, suspended extension,
staggered forepaw loading and a second suspension with paws gathered.
Check chest continuity at full reach and paw orientation before landing.

Set `motion.clips.gallop` to a gait specification without a base or tracks.
The engine merges top-level fields over the quadruped defaults. Older recipes
without a named gallop retain the settings under `motion.clips.run`.
The offsets advance each leg by a fraction of a cycle. Duty is the fraction
spent planted. Under `legs.foreleg` or `legs.hindleg`, `foldEnd` ends paw
curl, and `reachStart` starts lower-leg extension (defaults to `foldEnd`).
Both use fractions of swing. `reachPastern` is the peak angle in degrees
subtracted from the pastern during reach, returning to zero at touchdown.
Check slide and sink using the reported forward speed for in-place motion.

### Shoulder travel and limb folding

The quadruped solver accepts upper and lower links ending directly in a
paw, or a separate pastern between the lower link and paw. Pastern controls only affect limbs with that extra link.
For an offset paw pivot in `rig.pivots`, the solver compensates for paw
rotation so the tip attachment follows the swing path. Use `curl` for the
fold during recovery and `reach` for the opposite rotation before landing.

A gait can use a limb's existing `girdle` bone to carry its root. In
`legs.foreleg` or `legs.hindleg`, set `girdleCycle` to at least three
evenly spaced `[rise, advance, pitch]` samples starting at that leg's
touchdown. Omit the duplicate end key. The periodic cubic interpolator
moves the shoulder along its parent's Y and Z axes in recipe units and
rotates the blade about X in degrees. The pivot translation compensates for
rotation, so editing pitch preserves the shoulder path. This is applied
before the paw solve. The resulting translation and rotation are baked
into the GLB. The general animator's `girdleFollow` is a separate control.

For quadruped gaits, `headNod.bias` sets the steady pitch in degrees
under the cyclic nod. Positive values lower the muzzle. The neck shares
half the rotation and the head takes the rest. It defaults to zero.
Use it to lower the gaze without pitching the chest
or changing the paw targets.

Optional gait `bendLimits` are minimum and maximum flexion of the first
inner joint in degrees from straight. They use the rest hinge plane to
stabilize the bend direction. Reaching a limit can move a paw off its target.
Review stance errors and the exported contact report. `pasternEnd` sets the
fraction of swing at which the lower segment finishes folding, default 0.85.

For legs with a separate pastern, the default trot follows the paw through
stance and swing. It adds `pasternBias + pasternFollow * pitch` to the swing
angle before solving for the knee or elbow. Pitch measures the line from the
moving hip or shoulder to the paw target in the YZ plane, in degrees from
down toward the rear. Both controls default to zero when omitted. Tune bias
for the resting segment and follow for the amount of rotation over a stride.
The default trot travels 0.36 recipe units during stance at 2 units per second.
Use the speed reported by the clip to move the character in game.

An authored `pasternCycle` replaces both the follow and swing
controls with at least three evenly spaced angles in degrees, starting at
touchdown. Positive angles rotate the resting segment about the lateral
axis toward the rear for a vertical segment. The paw target stays fixed
during this rotation. Use it to keep the hock behind the
knee as the paw moves forward under the body.

These parameters are authored per gait. No species limits are imposed.

### Paired fin stroke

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

## Check dispatch before recording

Run `globberator motion plan RECIPE --clips walk` or use the MCP tool
`motion` with action `plan`. This assembles the rig but records no frames.
Use `--strict` to reject unused clip fields. Normal builds keep the legacy
selection and include the decision in each clip's report under `dispatch`.

For example, `{"walk":{"period":1}}` under `motion.clips` leaves the stock
animator in charge and reports `/motion/clips/walk/period`. Use a base and
style for a restyled walk. An authored track selects the animator too.
Fallback gait controls only apply when the quadruped engine is selected.
The report covers clip-level fields and direct style names. Accepted fields
may have no visible effect on a particular rig. Use the baked report for
actual timing, footfall events and speed in metres per second.

### Preview an adaptive walk

On an axial creature with three or more ground supports, set
`motion.wholeBody` to `true` and include `walk`. Two-legged walks keep
their existing solver. `motion.walkSpeed` requests a positive forward
speed in grounded recipe units per second, and the step rate follows it. To move at 0.7 m/s on a rig
scaled to 0.5 m per unit, request 1.4. `motion.massCenter` overrides the
uniform-density mesh estimate with a grounded [x, y, z] in recipe units.
Use `motion plan` after changing the scale, stance, mass or supports.

Review `schedule.footfallOrder`, the per-limb phases, duty, requested
and selected speeds, effective reach, limiting limb and `stability`.
The planner searches deterministic candidate orders, duty values and
strides. It scores footprint overlap and support at contact changes and
throughout the cycle. The slow screen requires three supports. At a
squared Froude speed v²/(gh) of 0.12 or above the planner checks a
predicted capture point against current and impending contacts and
requires two supports. Both screens approximate balance on level ground.
They use the resolved scale to convert gravity. Compare them to the
independent exported marker observations from `check`. The two support
polygons can differ because the planner models foot width.

`--strict` rejects an infeasible plan. Otherwise the plan warns and
remains reviewable. Look at `controls` for style sources, overrides,
duty and speed adjustments. Numerical corrections run in stable limb
order for at most four passes. `wholeBodyCorrection.sweepPair` and
`sweepEndFrame` locate the worst residual capsule overlap. The proximal
span of a shared hip or shoulder gets its rest overlap allowance.
These tapered proxies cannot certify clearance of every skin triangle.

For dynamic candidates, the support-transfer amplitude is attenuated by
the inverted pendulum response at stride frequency. Capture prediction
includes both forward speed and the derivative of the proposed transfer.
Compare the resulting estimate to `behavior.clips.walk.ground.support`
on the actual exported file. The estimate assumes level ground, a single
effective height and a steady gait.

When knees on the same side approach, the solver reserves one of the
four passes to adjust the bend plane about the line between the hip and
ankle. The correction leaves the foot frame fixed. It skips limbs with
dependent limbs or a restricted root, caps the rotation at 55 degrees and
limits the change to 12 radians per second after initialization. Review
`maxKneeSwivelDeg` alongside `maxSweptPenetration`. A large swivel can
keep a foot planted while distorting the skin around a joint.

To pin one leg while leaving the remaining sequence to the planner,
use e.g. `"style":{"offsets":{"fore_L":{"walk":0.18}}}` inside
`motion`. Values are fractions of a cycle added to the gait clock.
The planner keeps the authored offsets, searches cyclic orders consistent
with them and distributes free legs between successive anchors using
footprint spacing and reach. A UID applies to both sides unless a side
key takes precedence. `motion plan --strict` also reports invalid style
values that would otherwise fall back to an inherited setting.

During slow load transfer, feet near mid-stance have more influence than
feet about to lift. When their combined pressure falls below two fully
loaded feet, lateral response increases smoothly, still bounded by 6% of
leg length. Dynamic walks instead discount future contacts by
`exp(-delay / captureTime)`, where capture time is the square root of
height over gravity. The resulting region assumes the current contacts
can remain loaded until touchdown. Inspect each exported sample's
`captureWeight` and `horizonComplete` before relying on the worst margin.

Knee correction starts from the previous pose's swivels. For same-side
leg spans it can begin at a gap of 4% of the shorter leg's length.
The report uses unexpanded capsule radii. Tails get a distributed
phase lag along the chain. Free appendages and grounded wing settling
follow nearby support timing. Review these poses visually, particularly
on long appendages where a small local rotation moves distant children.
