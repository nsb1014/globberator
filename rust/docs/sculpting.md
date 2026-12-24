# Sculpting the clay

`sculpt` is an ordered list of local edits to the clay: ridges, grooves,
smoothing, sunken eyes and scars. Each has a name, a place and a reach, and can be
turned off. The joints stay where they would be without it.

To change the proportions of a whole region, with its eyes and joints, use a
[cage](cages.md) instead.

```json
"sculpt": {
  "protect": [{"membrane": "web"}],
  "ops": [
    {"id": "ridge", "op": "inflate", "frame": {"station": "mid"},
     "mask": {"curve": [[0.132, 0.102, -0.1], [0.132, 0.102, 0.1]]},
     "radius": 0.008, "falloff": 0.016, "strength": 0.012},
    {"id": "orbit", "op": "deflate", "mirror": "pair", "frame": {"station": "r1"},
     "mask": {"sphere": [0.088, 0.074, 0.1]}, "radius": 0.018, "strength": 0.014},
    {"id": "finsmooth", "op": "smooth", "mirror": "pair", "frame": {"joint": "fin_mid"},
     "mask": {"sphere": [0, 0, 0]}, "radius": 0.035, "strength": 1, "iterations": 6}
  ]
}
```

## Operations

| `op` | Effect | `strength` | Extra fields |
| --- | --- | --- | --- |
| `inflate`, `deflate` | Moves the surface out or in | Distance, default one voxel | |
| `smooth` | Relaxes the field toward its neighbours | 0–1, default 0.5 | `iterations` (default 2) |
| `grab` | Moves the surface by a vector | Multiplier, default 1 | `vector` in the op's frame |
| `flatten` | Pulls the surface toward a plane through the frame origin | 0–1, default 1 | `normal` in the op's frame |
| `bend`, `twist` | Rotates about the frame's x or z, ramping along z | Degrees, default 15 | `length` |
| `taper` | Scales across the frame's z | Scale, default 0.8 | `length` |
| `noise` | Smooth value noise | Distance, default half a voxel | `size`, `seed` |
| `crease`, `ridge` | Cuts or raises a sharp line, and draws the skin in beside it | Depth or height, default two voxels | `pinch`, 0–0.9 (default 0.5) |
| `pinch` | Draws the surface toward the middle of the mask | 0–0.9, default 0.5 | |
| `folds` | Broad, round rolls side by side along the mask's line | Height, default a quarter of `size` | `size`, `uneven`, `seed` |
| `envelope` | A soft outer envelope over a group of regions: offsets their clay, then relaxes it | Offset, default two voxels | `group`, `iterations` (default 2) |

Every op has an `id` made of letters, digits and `_`. Ids are unique in the
stack. Optional fields:

- `enabled: false` keeps the op in the recipe but out of the build.
- `note` is free text for review.
- `target: REGION` confines the op to the clay of one export region.
- `stage` is `field`, the default. `mesh` is refused with
  `sculpt.unsupportedStage` (see [Fine detail](#fine-detail)).

`radius` and `falloff` default to two voxels. `crease`, `ridge` and `pinch` have a line's
`radius` and a `falloff` of four voxels.

### Mouth lines, lids, wrinkles and seams

Draw a `crease` or a `ridge` along a `path`. Give a few points near the skin, and the
build joins them with a smooth line laid on it:

```json
{"id": "mouth", "op": "crease", "strength": 0.02, "falloff": 0.035,
 "mask": {"path": [[-0.1, 1.03, 0.68], [0, 1.02, 0.84], [0.1, 1.03, 0.68]]}}
```

- `falloff` is the width on each side, and must be more than `strength`.
- The line fades out at both ends over the length of `falloff`. A path that ends where it
  starts has no ends.
- `pinch` draws the skin on both sides toward the line, which tightens the edge. Use 0 for
  a plain groove.
- A line needs a `falloff` of about four voxels to look clean. For a finer one, use
  [finer clay](clay-detail.md) there, or the Blender stage.
- `crease`, `ridge` and `pinch` need a mask with a middle: a `path`, `curve`, `capsule`
  or `sphere`. A union works
  only when every member has one. Use `intersect` to cut the mark short.
- In a [shape](shapes.md) they make a fold that comes and goes, such as a frown.

### Folds and rolls

`folds` raises rounded rolls with a valley between each, such as neck collars, a fat belly or a
rhino's skirts. For fine wrinkles use `crease`.

```json
{"id": "collars", "op": "folds", "size": 0.09, "strength": 0.025, "uneven": 0.4, "seed": 2,
 "mask": {"capsule": [[0, 0.6, 0.35], [0, 0.75, 0.6]]}, "radius": 0.2}
```

- The rolls lie across a `capsule`, `curve` or `path` mask, from one end to the other. A capsule
  through the middle of a neck, with a `radius` past the skin, makes full rings. A path on the skin
  makes rolls as long as its `radius` and `falloff` are wide.
- Keep a roll longer than it is wide, or a row of them looks like beads: `radius` and `falloff` together
  at least as large as `size`.
- **`size`** is how wide a roll is, default eight voxels. It is adjusted a little so that a whole number fits.
- **`strength`** is the height, at most half of `size`.
- **`uneven`**, 0–1 (default 0.3), varies the widths and heights and lets the rolls wander. Change
  `seed` for another set.
- In a [shape](shapes.md#folds-that-come-with-a-bend) they can appear only when a joint bends.

### Envelopes

An `envelope` takes `group`, a list of region names, instead of a mask.
Its mask is the clay of those regions, and an optional `mask` narrows it.
The op moves that surface out by `strength`, then relaxes it at half
strength `iterations` times. Gaps and creases in the group narrower than
about twice the offset close into one surface:

```json
{"id": "skin", "op": "envelope", "group": ["crest"], "strength": 0.018, "falloff": 0.016}
```

With `mirror: "pair"` each name means that side's region. Otherwise a name such as
`fin` covers both sides. An envelope may join the regions of its own group, but not
anything outside it.

## Frames and masks

`frame` is an anchor, as in [volumes and membranes](volumes-and-membranes.md):
a `joint`, a `station` or a `socket`. A `surface` anchor is refused, because
the mask already puts the edit on the surface. Mask points, vectors and
normals are given in the frame's local axes. Without a frame they are in
world rest space.

A mask names exactly one of:

- `sphere: [x, y, z]`, `capsule: [[a], [b]]` or `curve: [[a], [b], ...]`,
  each with an optional `radius`.
- `path: [[a], [b], ...]`, a smooth line on the skin through the places nearest the points,
  with an optional `radius`. A sculpt op reads the clay it edits, as it is before the stack.
  Everything else reads the finished skin, plates and imported meshes included. The line
  stays on one connected surface. If the points are nearest to different ones, name a part
  of the one you want with `on: REGION`. The build stops with `sculpt.pathJumps` when it
  can't tell, or when the line would jump a gap.
- `plane: [x, y, z]` with a `normal`, the half-space behind the plane.
- `region: NAME`, the clay nearer that region's primitives than any other.
- `bone: NAME`, the clay nearer the primitives that bone owns.
- `union`, `intersect` or `invert`, combining masks.

A plane or an inversion on its own is unbounded and is refused with
`sculpt.unboundedMask`. Intersect it with a bounded mask.

An op works fully inside its mask and fades out over `falloff` outside it.

## Mirroring

`mirror: "pair"` builds the op once per side as `ID_L` and `ID_R`. The right
copy resolves its frame on the right side and mirrors local x, the same way
an anchor's `at` mirrors. On a bent or rolled trunk the pair is the local
mirror, not a world reflection. Names such as `fin_mid`, and regions such as
`fin`, mean each side's copy. Keep the `size` of `noise` above four voxels, or the two
sides won't match.

Without `mirror` an op is on one side. To put it on the left, give the frame
`"side": "L"`, as in `{"station": "r1", "side": "L"}`.

## Protected zones

`protect` lists zones that no op may move:

- `{"membrane": UID}` covers each rail of the membrane where it is seated
  in the clay. The default radius is twice the sheet thickness plus a voxel.
- `{"region": NAME}` covers a region's clay, on both sides.
- `{"mask": MASK, "frame": ANCHOR}` covers a bounded mask.

`band` is the distance over which protection fades, default two voxels. A
protected vertex that moves anyway is a `sculpt.protectedMoved` fault.

## Look at it

```sh
globberator sculpt list RECIPE
globberator sculpt preview RECIPE --out DIR [--op ID] [--voxel V] [--size 800x600]
```

`sculpt list` shows each op by side, with its frame and box. `sculpt preview` draws a
sheet for each op, with the surface before and after, the mask, and how far the skin
moved, and `displacement_*.png` for the whole creature. The skin should move only
inside the mask, and not in the areas around it.

`build`, `check` and `keep` take `--sculpt off` to build without the stack. A build with
ops takes about twice as long as one without. `--sculpt dense` is a slower way to the
same result, for testing the program itself.

## Repair checks

Each build is compared with one that has no sculpting. `check` and `keep` fail on what
is in this table, and `report.sculpt.repair` has the details. An op's reach is its mask,
its falloff and three voxels more.

| Code | Meaning |
| --- | --- |
| `sculpt.leak` | Surface beyond every op's reach moved |
| `sculpt.protectedMoved` | A protected zone moved, or its surface was removed |
| `sculpt.topologyChanged` | The clay gained or lost pieces or handles |
| `sculpt.bridged` | Two regions now touch that did not |
| `sculpt.collapsedFaces` | Moved triangles became degenerate |
| `sculpt.foldover` | Moved triangles turned against their normals |
| `sculpt.contactChanged` | A named contact moved or changed height, or the ground shift moved |
| `sculpt.weightsEscaped` | Skin weights changed outside every reach |

Each fault names the op and carries a `suggest`: half the strength, or half the falloff
for a leak. Apply it and build again, more than once if you must.

- **`sculpt.noEffect`** is a warning: the op moved nothing. Its mask is usually inside the
  clay or off it. A station's `w` and `h` are half the width and height. Find the skin
  with `surface X Y Z` before you place a mask.
- **A sculpt can pass and still pull the body away from a part.** Then `connections` or
  `membranes` fails, and names the ops that moved that skin.

## Editing the stack

`apply` takes these operations by op id:

```json
[
  {"op": "sculptAdd", "item": {"id": "scar", "op": "inflate", "mask": {"sphere": [0, 0, 0]}}, "index": 0},
  {"op": "sculptSet", "id": "ridge", "field": "strength", "value": 0.006},
  {"op": "sculptToggle", "id": "groove", "enabled": false},
  {"op": "sculptMove", "id": "scar", "index": 3},
  {"op": "sculptRemove", "id": "orbit"},
  {"op": "set", "path": "sculpt.protect", "value": [{"membrane": "web"}]}
]
```

`sculptSet` replaces one field of the op, and `null` removes it. To change a mask, set
the whole `mask`.

## Fine detail

Sculpting holds shapes two or more voxels wide, at every detail level. Anything
narrower breaks up. For small scales, short fur and color, add a [material](material.md). It is baked
into the game textures. For pores and fine wrinkles:

- bake a normal map from a finer build, or
- sculpt in Blender (see the [Blender stage](blender.md)).

Blender edits don't update the recipe.
