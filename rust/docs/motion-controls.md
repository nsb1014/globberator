# Move a creature

To pose the whole body or place a hand, see [Pose the whole body](#pose-the-whole-body) and
[Move the end of a limb](#move-the-end-of-a-limb).

## Move single bones

Use `globberator describe RECIPE.json` to find the exact bone names. A bone on
a limb, an attached part or the spine can receive the same local offset on a
ground, flight or swimming clip. Declare its [joint intent](skeleton.md#constraints) before requesting motion. Undeclared rotation/translation ranges are zero; use the scene root's separate root motion path for travel.

For a named clip in `motion.clips`, supply `base` and `overlay` to layer
offsets on a supported procedural clip. This fragment applies a traveling
bend to explicitly declared spine joints.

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
  `length` can trim or extend it. A looping action on an idle underlay breathes, unless it lasts under 3 seconds.
  Then it stands still and looks straight ahead.
- Rotation is in degrees about the bone's own axes, applied Z, then X, then Y. Translation is in
  recipe units along the parent's axes. Motion eases between keys. Keep each turn between two
  keys under 180 degrees.
- `bone:NAME.slide` moves a part that has a [slide](rig-controls.md#slide-a-part-along-a-line)
  along its line. Its keys are `[t, distance]`, within the part's limits.
- `bone:NAME.glide` moves a limb's root over the body, if it has a [glide](glides.md). Its keys
  are `[t, along]` or `[t, along, across]`.
- `driver:NAME` moves many bones from one 0 to 1 value. See [drivers](drivers.md).
- `shape:NAME` swells or reshapes the skin by a value from 0 to 1. See [shapes](shapes.md).
- `chain` repeats the keys down the bones that follow, each `delay` later than the one before.
- In a loop, make the last key match the first.
- These offsets go on top of the clip's own pose, and springs run after them. They can lift a
  planted foot; baked joint ranges are verified, not a proxy for natural motion.
  Inspect the clip and run `check` on the final export.

### Carry motion through intermediate keys

Array tracks ease to each key (the pose-blocking default). For a moving
translation, orientation or morph that should not pause at every key, opt into a
continuous track:

```json
"tracks": {
  "bone:head.translation": {"interpolation":"continuous",
    "keys":[[0,0,0,0],[0.5,0,0.02,0],[1,0,0.04,0]]},
  "shape:pouch": {"interpolation":"continuous",
    "keys":[[0,0],[0.5,0.4],[1,0.8]]}
}
```

Continuous translation and shape values use the same shape-preserving
component curves as an authored root journey. Moving middle keys carry
speed; a held value or reversal still brakes, and the ends of a one-shot
ease in/out. Each component stays between adjacent keyed values. Use
`"interpolation":"eased"` (or ordinary arrays) for pose-blocking keys; the
default is unchanged. `tracks` remain seconds, `overlay` remains phase
0–1, and translation chains/delay still follow those time units. A
continuous local loop must start and end at the same value; if its keys
cover the full cycle, the tangent carries through the seam, otherwise the
unkeyed time holds. These are local authoring curves, sampled at the clip
rate; exported interpolation still uses the baked keys, and other motion
constraints can alter the final motion.

Rotation tracks may also use `"interpolation":"continuous"`. Key values
remain degrees in the existing local Euler convention, but each keyed
orientation becomes a unit quaternion. The curve carries a shared physical
angular tangent through intermediate keys, with time-aware speed limits;
equal orientations hold and reversals brake. It follows the shortest turn
between each pair of keyed orientations, including across +180/-180.
To author an intentional spin, give intermediate orientations with every
relative turn strictly less than 180 degrees; exact half-turn pairs are
ambiguous and refused. A 0-to-360 pair alone is a hold, not a spin. A
rotational loop closes on the same physical orientation (0 and 360 can
match), not necessarily the same Euler numbers. The curve's derivative
bound must fit the baked sample rate; raise fps or spread the keys if
the turn moves too far per saved interval.

Implicit and explicit eased rotations retain the original Euler
pose-blocking sampler. Drivers, slide/glide and procedural body tracks do
not take this option. Continuous clips work on the same axial and spineless
direct bone and shape routes; continuous angular curves do not infer
anatomically correct joint motion or replace pose/contact review.

For a loop with a chain delay, set length to the time of the last key. Without it, the delay is added to the loop and the motion pauses at the seam.

## Start at the rig's rest pose

An authored clip can choose its underlay with `from`: `rest` (the default),
`idle`, `walk`, `run` or `crawl`. A walking underlay keeps stepping while
the authored tracks play. `rest` starts directly from the resolved bind pose,
without the stock stand, breathing, looking, gait, planted-foot IK or default
tail spring. Direct bone, shape and driver tracks, typed ops and explicitly
requested secondary chains still work; use `hold` to place a limb. Procedural
body and hand tracks require a procedural underlay, not `rest`. The plan
and exported clip report the actual underlay. The scene root is still
reserved for the optional scene journey below; without one this route is in place.

```json
"roll_head": {"from":"rest", "length":2, "loop":true,
  "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,0,15],[2,0,0,0]]}}
```

Rest clips do not infer footfall timing from a default gait. A plant/release
op asserts the contact of the authored motion; other support timing is unknown.
Ground clearance remains independent of that intent. Set `ground` to the
actual ground intervals if known.

A body with no spine can also author rest motion on its actual hierarchy:
core, radial arms, socket attachments and custom joint trees. Use rotation and
translation bone tracks, direct shapes, timed keys or phase overlays, and
optionally the root path below. Named/retimed copies work as before. No fake
spine or procedural stroke is used; no footfall intent is inferred. This
direct spineless route does not yet support drivers, procedural body/limb
controls, slides, typed ops (including holds and plants), glides or layering.
Joint limits and actual skin clearance can still be inspected; the tracks
themselves are not IK or a contact solver. For a still rest clip give
`"tracks": {}`, optionally with a length. Stock core idle and stroke clips are
unchanged.

## Travel along an authored path

For a rest clip (the default underlay), including a spineless core, add
`rootMotion` as timed rows
`[seconds, x, y, z, yawDegrees]`. Positions are displacements in recipe
units (scaled once on export); positive yaw turns +Z toward +X. Begin
with `[0,0,0,0,0]` and end at the clip length (inferred if not given).
Path keys carry velocity through intermediate samples and brake at holds
or reversals. One-shots ease in/out at the endpoints; cyclic paths carry
velocity through the displaced seam, keeping constant-speed keys at
constant speed. Equal moving middle keys on a local bone track and path
need not cancel. Matching continuous translation keys and root travel without
yaw can share the same numerical curve, but use a scene hold for a fixed
foot on a rig that supports
hold ops. Both are baked at the
clip's sample rate; yaw is authored unwrapped.
The scene-root track is exported even without `--root-motion`, which
still controls the old nominal-speed export for procedural clips.

```json
"step": {"from":"rest","loop":true,
  "rootMotion":[[0,0,0,0,0],[1,0,0,0.2,0],[2,0,0,0.4,0]],
  "tracks":{"bone:head.rotation":[[0,0,0,0],[1,0,0,8],[2,0,0,0]]}}
```

A traveling loop closes its **local** pose, not the root displacement.
Repeat by composing the cycle's translation once per cycle; a regular
GLB mixer restarts its root track when the clip loops. The first version
requires matching start/end height and facing for looping journeys;
one-shots may turn or climb. On axial rigs, scene holds are solved in the
traveling frame, and authored plant/release events verify rather than invent
contact. Release a fixed scene hold before translating through the
seam. Copying a clip with a scene-fixed hold and a root journey requires
reauthoring its destination anchors, rather than guessing how to rebase
them. Pose/shape tracks remain root-relative internally; previews and
path drawings display the explicitly authored journey, as does the
exported GLB. A cyclic path does not by itself drive the existing passive
loop spring model; use explicit motion refinement if desired. No path or
predefined gait is required.

## Pose the whole body

Choose a procedural underlay such as `from: idle` for these tracks. They move the body and let the planted feet, knees and arms follow. Use them for a squat, a lean or a
reach, and single bones for what they don't cover. Keys are `[t, value]`, in `tracks` or `overlay`:

```json
"squat": {"from": "idle", "length": 2, "loop": true, "tracks": {
  "crouch": [[0, 0], [0.8, 0.3], [1.3, 0.3], [2, 0]],
  "body_pitch": [[0, 0], [0.8, 12], [1.3, 12], [2, 0]],
  "arm.hand": [[0, 0.3, -0.8, 0.1], [0.8, 0.35, -0.3, 0.6], [1.3, 0.35, -0.3, 0.6], [2, 0.3, -0.8, 0.1]]}}
```

| Track | Unit | Above 0 |
| --- | --- | --- |
| `crouch`, `body_lift` | leg lengths | `crouch` lowers the body and `body_lift` raises it. The feet stay. |
| `jump` | 0 to 1 | Lifts the whole creature, feet too, by up to about 0.8 of its height at the hips. |
| `body_pitch` | degrees | The front goes down and the rump up, about the hips. |
| `body_roll` | degrees | Its left side goes up. |
| `spine_arch` | degrees over the spine | Both ends go down, which makes a hump. Below 0 the back sags. |
| `spine_bend` | degrees over the spine | Both ends go to its left. |
| `spine_twist` | degrees | The front of the trunk rolls left side up, and the hips stay. The head turns part of the way back. |
| `head_pitch` | degrees | The face goes down. The neck and chest share the turn. |
| `head_yaw` | degrees | The face goes to its left. The body turns a quarter as far with it. |
| `head_tilt` | degrees | The left of the head goes up. |
| `tail_lift` | degrees over the tail | The tail goes up. |
| `mouth` | 0 to 1 | Opens the jaws, as far as their own angle. |
| `arms_up`, `reach` | 0 to 1 | Every arm goes up, or out in front. |
| `wave`, `hand_to_mouth` | 0 to 1 | The first arm waves, or goes to the mouth. |
| `shake`, `flap`, `coil` | 0 to 1 | The head shakes, parts with `cap` `flap` beat, or a legless body coils up. |

`grasp`, `finger_curl`, `hold`, `lift_hand`, `release` and `spread` work only in the generated clips `grasp`, `regrip`
and `display`. To hold on to something, use a [hold](holds.md).

A `crouch` deeper than the legs can fold is cut short, and one that is lifted too far leaves the feet behind. Look at
the clip's planted feet.

## Move the end of a limb

| Track | Keys | What it does |
| --- | --- | --- |
| `LIMB.hand` | `[t, x, y, z]` | Puts the end of an arm, fin or other free limb at a point, and bends the joints to reach it. |
| `LIMB.weight` | `[t, 0 to 1]` | How much of `hand` counts, against what the clip does with the limb. |
| `LIMB.swivel` | `[t, degrees]` | Turns the elbow or knee about the line from the root to the end. Above 0, one that points forward goes outward and one that points back goes inward. |
| `LIMB.hand_pitch`, `hand_yaw`, `hand_roll` | `[t, degrees]` | Turns the limb's last bone. |

- **The point** is counted from the limb's own root, in lengths of the whole limb: `x` out to the limb's own side,
  `y` up and `z` forward. It turns with the bone that carries the limb. `[0, -1, 0]` is an arm that hangs straight,
  and `[0, 0, 0.7]` a hand held in front of its shoulder with the elbow bent.
- **`arm_L.hand`** moves one side and `arm.hand` both, mirrored.
- **The way there** is the shortest turn between two keys. Add a key where a hand must go around the body.
- **To touch a place on the body,** use a [hold](holds.md#hold-onto-skin) on its skin. It needs no numbers for the hand.
- **Legs that stand** take only `swivel`. Their feet are placed by the gait, or by [motion ops](motion-ops.md).
- **Wings, tails, and any limb in flight or swimming** take none of these. Move their bones instead.

`globberator describe --motion RECIPE.json` gives this creature's limbs with their lengths, its leg length and the
clips it can play.

## Start from a generated clip

`idle`, `walk`, `run`, `hop`, `fly`, `glide`, `swim` and the others that `motion list` offers are
generated from the skeleton. They are starting points. Use `motion.include` to select them for export
(or `--clips` for a one-off command). With no include list, only names declared in
`motion.clips` are exported; a recipe with neither exports its rig and mesh without animation.
`motion list` still lists the available generated clips. They know the legs' lengths, not the animal's
character, so watch each one at normal speed, then change its `style`, layer tracks on it with `base` and `overlay`, or
[write the gait](gaits.md) yourself. For a supported stock animator clip, `motion.clips.walk.style`
is shorthand for the same style on `motion.clips.walk` with `base: "walk"`. Generic scheduled clips and spineless core clips do not use this shorthand;
use explicit gait controls or direct tracks instead.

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
  (`motion.mirrorUneven`). `globberator try --clip` lists these under `warnings`.
- **Travel has its own times.** When the keys are uneven, `travelTimes` in the clip's metadata gives the second of each `travel` row.
  Without it, the rows are evenly spaced.
- **Events are told each time the clip reaches them.** A clip that waits on one tells it once, on arrival.
- A copy takes no `overlay` or `ops`.

### Checking an exported joint contract

The standard GLB includes the versioned resolved joint motion contract in
scene extras. `check` and `check --glb` measure actual parent-local rotation,
translation and scale against that frozen contract, at each channel's own
keys, adjacent midpoints and held endpoints (including omitted bind channels).
The existing clip check reports the source declaration, observed value,
excess and worst time; undeclared zero range is distinct from explicit fixed.
A changed supplied rig/geometry declaration source is a mismatch, not a new
limit applied retroactively to an old file. Rebuild to use the changed intent.
An external file without the contract is explicitly unmeasured for this check;
a pass on its other clip checks does not verify joint limits.

The scene journey is separate from anatomical rotation/translation: only its
specific exported channels match the recorded journey provenance. Native linear
slides are measured on their declared axis and range. Native surface glides
retain keyed UV provenance and exact carrier-channel identity, but the original
surface patch is not reconstructed from a GLB; the surface constraint remains
partially unmeasured. None of these checks establishes lifelike motion.
