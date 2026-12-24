# Choose the shapes a part is made of

A `prims` part is a list of `shapes` that blend into one clay skin. Block in with two or three
big ones, look at the outline from the side, front and top, and only then add detail.
`globberator describe --part prims` lists every field.

| `type` | Use it for |
| --- | --- |
| `ellipsoid` | Rounded masses: a skull, a cheek, a muscle, an eyeball |
| `cone` | Anything that tapers straight between two points: a snout, a toe, a short horn |
| `loft` | A form whose width and thickness change along it: a jaw, a flipper, a tail fin |
| `sweep` | One round tube on a curved line: a horn, a tusk, a tentacle, a spiral shell |
| `plate` | Thin, stiff things with a sharp edge: a scale, a feather, a claw blade. See [rows](rows.md) |
| `mesh` | A shape [made elsewhere](import.md) |

- **`blend`** rounds the join with the shapes before it. Give a soft form such as a cheek a large
  one, and a hard edge such as a brow or a beak a small one.
- **`subtract`** cuts a shape away, for a nostril, an eye socket or an open mouth.
- **Nothing thinner than two voxels** survives as clay. Use a `plate`, or give
  the part [finer clay](clay-detail.md).
- A mass that follows several bones, such as a belly, is easier as a
  [volume](volumes-and-membranes.md). For ridges and creases on finished clay, use
  [sculpting](sculpting.md).

## Sweep a shape along a line

A `sweep` is one round tube along a smooth line. Use it for a horn, a tusk, a
tentacle, a spiral shell or a raised ridge, in place of a string of cones.

```json
{"type": "sweep", "path": [[0,0,0], [0,0.1,0.02], [0,0.15,0.1]], "r": [0.03, 0.004], "ridges": {"count": 9, "height": 0.15}}
{"type": "sweep", "coil": {"turns": 2.9, "radius": 0.165, "shrink": 0.52, "rise": 0.1}, "r": 0.125}
```

- `path` passes through every point. `r` is one radius, `[start, end]`, or one for each point.
- `coil` starts at the shape's `center` heading along z, and curls up toward y. `shrink` is
  the size of each turn next to the one before, and `r` shrinks with it. `rise` is how far
  the first turn climbs along x; a negative one climbs the other way, for a coil of the
  other hand. Turn it with `pitch`, `yaw` and `roll`.
- A shorter coil is the start of a longer one. To hollow a shell, add the same coil
  with fewer `turns`, a smaller `r` and `"subtract": true`.
  With `[start, end]`, a taper runs over the turns given, so give the shorter coil the
  radius the longer one has where it stops.
- `ridges` are rings around the tube. `height` is a share of the radius.
- On a part with a `chain`, a sweep bends smoothly with the bones, as other shapes do.

## Keep only where shapes overlap

Add `"intersect": true` to a shape to keep only what the shapes before it, in the same
part, have inside it. Use it for a form with a sharp rim or a flat face:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024]},
  {"type": "ellipsoid", "center": [-0.06, 0.075, 0], "radii": [0.11, 0.15, 0.024], "intersect": true}
]
```

These two flat shapes overlap in a leaf with a pointed tip, for an ear. To cut one side of
a head flat, as on an owl's face, use an ellipsoid far wider than the head.

- **Order matters.** It cuts the shapes before it as one blended form. Shapes after it are
  added whole.
- **Clay only.** A `plate` or a kept mesh before it is an error, so put those after it.
- **Only this part changes.** `subtract` cuts everything in its shell instead.
- `blend` on it rounds the new edge. The default is 0, as sharp as the voxel allows. A rim
  thinner than two voxels comes out ragged, so round it or use a `plate`.
