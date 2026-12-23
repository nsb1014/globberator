# Change the shape of the skin

A shape is a second form of the finished skin, such as a full throat pouch, a smile or a
flexed muscle. A clip turns it on by a value from 0 (at rest) to 1. No bones are needed.

```json
"shapes": {
  "throat": {"ops": [
    {"op": "inflate", "mask": {"sphere": [0, 0.21, 0.33]}, "radius": 0.01, "falloff": 0.2, "strength": 0.15}]},
  "smile": {"pair": true, "ops": [
    {"op": "grab", "mask": {"sphere": [0.13, 0.31, 0.42]}, "radius": 0.02, "falloff": 0.08, "vector": [0.035, 0.055, -0.02]}]},
  "frown": {"pair": true, "ops": [
    {"op": "grab", "mask": {"sphere": [0.13, 0.31, 0.42]}, "radius": 0.02, "falloff": 0.08, "vector": [0, -0.06, 0]}]}
},
"motion": {
  "drivers": {"mood": {"pair": true, "moves": {
    "shape:smile": [[0, 1], [0.5, 0]], "shape:frown": [[0.5, 0], [1, 1]]}}},
  "clips": {
    "croak": {"length": 2, "loop": true, "tracks": {"shape:throat": [[0, 0], [0.5, 1], [1.5, 0], [2, 0]]}},
    "faces": {"length": 2, "loop": true, "tracks": {"driver:mood": [[0, 0], [1, 1], [2, 0]]}}
  }
}
```

## Write a shape

- **`ops`** are the [sculpt ops](sculpting.md) that move a surface: `inflate`, `deflate`,
  `grab`, `flatten`, `bend`, `twist`, `taper`, `crease`, `ridge`, `pinch` and `folds`. Masks, frames, `falloff` and `protect` work the same way. `id`
  is optional. `smooth`, `noise` and `envelope` rework the clay, so they are refused.
- **Ops run in order,** and each starts from where the last one left the skin. Masks are
  always read on the resting skin.
- **`"pair": true`** writes the left side and mirrors it. `shape:smile` moves both sides, and
  `shape:smile_L` or `shape:smile_R` moves one.
- **`stretch`** makes part of the creature longer or shorter. A shape needs `ops`, `moves` or a
  `stretch`.
- A shape that moves nothing is an error.

## Place by place

```json
"shapes": {"elbow": {"moves": {"reach": 0.05, "at": [[0.4, 0.41, -0.1, 0, 0.02, 0], [0.4, 0.46, -0.1, 0, 0, 0]]}}}
```

`moves` is for a form that no op makes. [`motion mend`](mend.md) writes it. Each row of `at` is a place on the resting
skin and how far it goes: `x, y, z, dx, dy, dz`, at most 400 rows. The skin between goes by a mix of the places within
`reach` that face the same way. A row of zeros holds the skin there. `ops` in the same shape are added to it.

For a round swelling, use a small `radius` with a wide `falloff`. A wide `radius` with a
short `falloff` lifts a flat patch with steep sides.

## Stretch and squash

```json
"shapes": {
  "reach": {"stretch": {"bones": ["trunk_0", "trunk_1", "trunk_2", "trunk_3"], "by": 1.5}},
  "land": {"stretch": {"bones": ["pelvis", "spine1", "spine2", "chest"], "by": 0.75}}
}
```

- **`by`** is how many times as long the skin on those bones gets at 1, from 0.3 to 3.
- **`volume`** is how much of its volume it keeps by growing thinner or fatter. The default
  is 1. Use 0 to change only the length.
- **Name every bone that should change.** To squash a whole trunk, include the first and last
  bones. `describe` lists the names. With `pair`, leave out `_L`.
- Thickness eases in where other skin carries on, and stays full at a free tip.
- What hangs from those bones, such as a head or a leg, is carried along at its own size. A
  part with no joint of its own stretches with the skin it sits on. Give an eye or a plate a
  joint to keep its shape.
- To go both ways, write two shapes, one with `by` above 1 and one below.
- Stretches that are on together add their changes. Two that shorten the same bones to 0.5
  leave nothing, so the build stops and names the bones, the shapes and the time.
- A `hold` with a `point` keeps that point fixed to its bone. If the bone's own skin
  stretches, the skin slides away from it, so hold with a bone that doesn't stretch.
- Feet slide when the trunk between them changes length. [Hold](motion-ops.md) each foot to
  the `scene`, with some `crouch` so the legs can reach.

No bone is scaled. Game engines often shear or drop a bone's uneven scale, so the skin
moves as a shape and the joints after it move along. An engine that plays only rotations
loses the joint movement. Turn on translations when you import. Thickness is exact at 0 and 1.
Between them it is off by under 2% of the radius for `by` 1.5, about 5% for 2 and
12% for 3.

## Folds that come with a bend

Skin bunches on the inside of a bend. Give the shape a `follow`, and it comes on as the joint
turns, in every clip that turns it: tracks, drivers, gaits, springs and holds alike.

```json
"shapes": {
  "nape": {"follow": {"bones": ["neck", "head"], "by": [-45, 0, 0]}, "ops": [
    {"op": "folds", "size": 0.07, "strength": 0.02, "radius": 0.05, "falloff": 0.06,
     "mask": {"path": [[0, 0.72, 0.5], [0, 0.86, 0.66]]}}]}
}
```

- **`by`** is the turn from rest at which the shape is fully on, in degrees about x, y and z as in a
  `bone:NAME.rotation` track. Half the turn gives half the shape. A turn the other way gives none.
- **`from`** is the share of `by` at which the shape starts, 0 to 0.95. Use it for a second shape that takes over in a deep bend.
- **`bones`** lists the joints that share the bend. Their turns add up.
- With `pair`, the right side follows the mirrored turn, so `"by": [0, 30, 0]` folds the left side on a
  turn to the left and the right side on a turn to the right.
- It adds to the shape's own tracks. A `stretch` can't follow, because it moves joints itself.
- `by` is a turn about the recipe's own axes, whichever way the body faces.
- A [`hold`](motion-ops.md) on skin is solved before that skin follows. If the shape then moves the grip's place, the
  hold's row has `reached: false` and `skinFollows`.
- `rom` shows it too, so you can judge a bend without writing a clip.

[`folds`](sculpting.md#folds-and-rolls) makes a set of rolls. `inflate` makes one bulge, and `crease`
one line. For a bend that thins or pinches the limb, let [`motion mend`](mend.md) work it out. To show the folds a little at rest, put a shallow copy in `sculpt`.

## Move it

- `"shape:NAME": [[t, value], ...]` works in a clip's `tracks` or `overlay`, and as a move in a
  [driver](drivers.md). One driver can open a jaw and fill a pouch together.
- Everything that moves a shape adds up, held between 0 and 1. Shapes that are on together
  add their movements.
- The skin moves first, then bends with its bones, so a pouch follows the head.
- The report lists each clip's `shapes` with their lowest and highest values.

## Check it

Render the clip at 0, 0.5 and 1. The skin travels in a straight line between its two forms,
so a big turn, such as an eyelid closing over an eye, cuts the corner. Use a bone for that,
or add a second shape for the halfway form.

Renders and the checks on clips use the changed skin. `rom` bends joints with only the
shapes that `follow` them on, and baked shading keeps the resting form.

## In the exported file

Shapes are standard glTF morph targets, named in `mesh.extras.targetNames`, on every
detail level. Only the vertices that move are stored. The Blender [handoff](../../docs/local-handoff.md)
brings them in as shape keys with their animation, and the handoff checks both on the way back.
