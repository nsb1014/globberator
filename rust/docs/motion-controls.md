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
[write the gait](gaits.md) yourself.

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
