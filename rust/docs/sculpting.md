# Sculpting the clay

An ordered `sculpt` stack edits clay without moving joints (use [cages](cages.md) for both). Adapt example station/joint names.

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

Unique `id`: letters, digits, `_`. Optional fields:

- `enabled: false` keeps the op in the recipe but out of the build.
- `note` is free text for review.
- `target: REGION` confines the op to the clay of one export region.
- `stage` is `field`, the default. `mesh` is refused with
  `sculpt.unsupportedStage` (see [Fine detail](#fine-detail)).

`radius` and `falloff` default to two voxels. `crease`, `ridge` and `pinch` have a line's
`radius` and a `falloff` of four voxels.

## Frames and masks

`frame` is a [`joint`, `station` or `socket` anchor](volumes-and-membranes.md), not `surface`. Mask points, vectors and normals use local axes; omitted frame uses world rest space.

A mask names exactly one of:

- `sphere: [x, y, z]`, `capsule: [[a], [b]]` or `curve: [[a], [b], ...]`,
  each with an optional `radius`.
- `path: [[a], [b], ...]`: smooth line through nearest skin points, optional `radius`. Sculpt reads pre-stack clay; other tools read finished skin including plates/imports. One connected surface only; use `on: REGION` to disambiguate. Ambiguity or a gap yields `sculpt.pathJumps`.
- `plane: [x, y, z]` with a `normal`, the half-space behind the plane.
- `region: NAME`, the clay nearer that region's primitives than any other.
- `bone: NAME`, the clay nearer the primitives that bone owns.
- `union`, `intersect` or `invert`, combining masks.

A plane or an inversion on its own is unbounded and is refused with
`sculpt.unboundedMask`. Intersect it with a bounded mask.

An op works fully inside its mask and fades out over `falloff` outside it.

## Mirroring

`mirror:"pair"` creates `ID_L`/`ID_R`; right resolves its own frame and mirrors local X, not world X on bent/rolled trunks. Unqualified `fin_mid`/`fin` names select each side. `noise.size` must exceed four voxels for matching sides. Non-paired ops are one-sided; `{"station":"r1","side":"L"}` selects left.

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

`sculpt list` reports op sides, frames, boxes. `sculpt preview` draws before/after, mask, displacement per op and whole-creature `displacement_*.png`.

`build`, `check` and `keep` take `--sculpt off` to isolate the unsculpted version.
Ops may roughly double build time. The maintainer-only `--sculpt dense` uses a slower equivalent route.

<!-- core-end -->

## Detailed operations

### Mouth lines, lids, wrinkles and seams

Draw a `crease` or a `ridge` along a `path`. Give a few points near the skin, and the
build joins them with a smooth line laid on it:

```json
{"id": "mouth", "op": "crease", "strength": 0.02, "falloff": 0.035,
 "mask": {"path": [[-0.1, 1.03, 0.68], [0, 1.02, 0.84], [0.1, 1.03, 0.68]]}}
```

- `falloff` is the width on each side, and must be more than `strength`.
- Ends fade over `falloff` (closed paths have none).
- `pinch` tightens the edge; 0 gives a plain groove.
- Allow about four voxels of falloff or use [finer clay](clay-detail.md)/Blender.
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

## Repair checks

`report.sculpt.repair` compares unsculpted geometry; requested pieces diagnostic fails on these faults. Reach = mask + falloff + three voxels.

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

Faults name the op and `suggest` half strength (half falloff for leaks); placement, mask bounds, geometry, protection or weights may be the actual cause.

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

Details under two voxels may disappear. Use baked [material](material.md) for fine patterns/color. For pores or wrinkles:

- bake a normal map from a finer build, or
- sculpt in Blender (see the [Blender stage](blender.md)).

Blender edits don't update the recipe.
