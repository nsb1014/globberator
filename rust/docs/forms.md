# Choose the shapes a part is made of

Choose shapes for a `prims` part's `shapes` array. For example, an ellipsoid:
```json
{"type":"ellipsoid","center":[0,0,0],"radii":[0.1,0.15,0.2]}
```
`globberator describe --part prims` lists fields and axes.

| `type` | Use it for |
| --- | --- |
| `ellipsoid` | Rounded masses: a skull, a cheek, a muscle, an eyeball |
| `cone` | Anything that tapers straight between two points: a snout, a toe, a short horn |
| `loft` | A form whose width and thickness change along it: a jaw, a flipper, a tail fin |
| `sweep` | One round tube on a curved line: a horn, a tusk, a tentacle, a spiral shell |
| `plate` | Thin, stiff things with a sharp edge: a scale, a feather, a claw blade. See [rows](rows.md) |
| `mesh` | A shape [made elsewhere](import.md) |

- A loft's ring tangent must have a width direction perpendicular to `across` (default x). If a ring's tangent is zero or runs along `across`, move or remove the offending ring, or choose a different `across`. Curved lofts are fine; closely spaced rings along the path are not an error.
- `blend` rounds the join to preceding shapes within the part, distinct from host blend. Use less for sharp edges.
- `subtract` cuts the shell, e.g. a nostril or open mouth.
- Clay features thinner than two voxels may disappear: use a `plate` or [finer clay](clay-detail.md).
- Use [volumes](volumes-and-membranes.md) for masses following multiple bones, [sculpting](sculpting.md) for surface edits.

## Blend shapes without a ring

Positive shapes are combined in the order listed. Each incoming shape's own
`blend` rounds it into the accumulated shapes, not an average of the two radii.
The first positive shape has no earlier shape to blend into within that part.
A narrow blend on a later shape can leave a visible ring even when the shape
before it has a wide blend.

For example, in an independent `prims` part with `clay.voxel` set to 0.008,
this `params.shapes` array leaves a sharp circular seam:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0,0,-0.07], "radii": [0.14,0.14,0.14], "blend": 0.12},
  {"type": "ellipsoid", "center": [0,0,0.13], "radii": [0.14,0.14,0.14], "blend": 0.001}
]
```

Reverse just the order, keeping the shapes and blend values the same:

```json
"shapes": [
  {"type": "ellipsoid", "center": [0,0,0.13], "radii": [0.14,0.14,0.14], "blend": 0.001},
  {"type": "ellipsoid", "center": [0,0,-0.07], "radii": [0.14,0.14,0.14], "blend": 0.12}
]
```

The incoming shape now has the wider blend, giving this pair a smoother waist.
Compare your own shape in both orders with `try` or `render`, keeping everything
else fixed. Neither widest-first nor widest-last is a rule for an entire stack:
subtraction and intersection also depend on what came before. Keep the authored
order; don't sort shapes by blend.

## Sweep a shape along a line

A `sweep` makes one curved tube instead of a string of cones.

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
