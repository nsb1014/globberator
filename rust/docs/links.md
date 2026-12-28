# Linked joints

Some bones are joined in a closed loop, so turning one turns the rest. Many fish jaws and bird
beaks work this way, and so do pistons and folding machines. A skeleton can't hold a loop, so
leave one joint of it open and name it as a pin. The bars that `follow` are then turned until
the pin meets, in every clip.

```json
"skeleton": {"joints": [
  {"id": "crank", "parent": "chest", "at": [0, -0.1, 0.1],
   "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": 0, "max": 45}},
  {"id": "rod", "parent": "crank", "at": [0, -0.12, 0.02],
   "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -35, "max": 0}},
  {"id": "beak", "parent": "chest", "at": [0, 0.05, 0.2],
   "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": 0, "max": 25}}]},
"rig": {"links": {
  "jaw": {"axis": [1, 0, 0], "follow": ["rod", "beak"],
          "pins": [{"at": [0, 0.33, 0.78], "joins": ["rod", "beak"]}]}
}},
"motion": {"clips": {"bite": {"from": "rest", "ground": false, "length": 1, "loop": true, "tracks": {
  "bone:crank.rotation": [[0, 0, 0, 0], [0.5, 40, 0, 0], [1, 0, 0, 0]]}}}}
```

This fragment adds a loop of four bars to a trunk with a `chest` bone. The
crank has a driven track; the rod and beak have constrained motion determined
by the link. Merge the `rig.links` field into the existing rig.

## Write a link

- **`pins`**: where two bones meet at rest, and which two. `at` is a point in the recipe's space
  or the name of a bone whose joint is there. The two always meet in the rest pose, so their
  lengths come from where you put the joints.
- **`follow`**: the bars to solve for. In a flat loop, each pin settles two of them. Leave
  the bar you want to move out of the list, and move it with a track, a [driver](drivers.md) or
  anything else.
- **`axis`**: what the bars turn about, in the recipe's space. A joint with a `hinge`
  [constraint](skeleton.md#constraints) uses its own axis and stays within its limits. A part with a
  [slide](rig-controls.md#slide-a-part-along-a-line) moves along its line instead, as a piston does.
- **`"pair": true`** adds the mirrored side. Leave `_L` and `_R` off the bone names.

A clip's own keys on a bar that follows are replaced, and so is a [`hold`](holds.md) that
carries one. A limb can grip such a bar and moves with it. A hold that moves the driving bar is solved
before one that grips a bar further round the loop.

A clip that scales a bone makes its bars longer or shorter, and the loop closes with the lengths
they have then. One link can drive another. If two depend
on each other, put their bars and pins in one link.

## Read the result

Each clip in the report has a `links` row: how far each following bar `moves`, in degrees
or in length, and the widest `gap` at a pin, between keys too. `rig pose` closes loops as well.

If the driving bar goes further than the others can reach, the bars keep their lengths and the pin
comes apart. The row then says `open` with the time, and `check` warns. Move the driving
bar less, or make a bar longer.

`betweenKeys` means that the pin meets on every key and drifts between them, as a fast
wheel does. Raise `motion.fps`, or slow the clip.

The numbers are in the model's own units, before any scale to metres.

## Limits

- Hang both ends of a loop on the same bone. If they hang on two, such as the chest and the
  pelvis, the body bending between them can pull the pin sideways, where no bar can follow.
- Each bar turns about one axis or slides along one line. Loops whose joints twist freely in
  three dimensions, as some fish cheeks do, are not covered.
- When all the bars line up, a loop can bend either way. It keeps the way it was
  going, which may not be what you want. A looping clip that ends bent the other way is marked
  `flipped`, and `check` warns. Stop short of that point.
- A [glide](glides.md) can't go over a part that a link moves.
- `rom` turns one joint at a time and leaves loops open.

## In the exported file

The bars are ordinary bones with baked keys. An engine that turns the driving bar itself has to
solve the loop itself too.
