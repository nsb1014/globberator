# Sculpting the clay

A version 2 recipe can carry a `sculpt` stack. It is an ordered list of
local edits to the clay field: ridges, grooves, smoothing, recessed orbits
and scars. Each edit is bounded, named and reversible. The build applies the
stack after layout and before meshing, then checks what moved against an
unsculpted build of the same recipe.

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

A version 1 recipe ignores `sculpt`. In version 2 an unknown key anywhere in
the stack fails at its JSON Pointer, for example `/sculpt/ops/2/radus`.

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
- A line needs a `falloff` of about four voxels to look clean. For a finer one, use a
  smaller `clay.voxel` or the Blender stage.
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

In a paired op each name resolves to that side's region. In a one-sided op
a name such as `fin` covers both sides. The repair checks allow an envelope
to join the regions of its own group and to merge pieces of the clay. It
still may not add a handle or bridge to a region outside the group. When the
stack also holds other ops, the checks build the envelopes alone. Joins and
merges that build shows are allowed. Any other change in pieces, handles or
touching regions is laid on the other ops, so an envelope cannot excuse a
cut or bridge elsewhere in the stack.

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

An intersection of bounded masks that do not overlap selects nothing. Such
an op changes nothing in either mode, the build matches the build without
it, and the repair check gives it a `sculpt.noEffect` warning.

An op's weight at a point is 1 inside its mask. Over `falloff` outside the
mask it eases to 0, then multiplies by one minus each protected zone's
weight. Beyond the op's box the weight is exactly 0 and the field is not
touched.

### When weights are sampled

Field operations never read skin weights. The clay is sculpted before the
mesh exists, and skin weights are computed from the sculpted mesh afterward.
A `bone` or `region` mask picks the primitives that the bone or region
owns at rest. Sculpting does not change ownership. The repair check
reports `sculpt.weightsEscaped` when an unmoved vertex outside every op's
reach changes its skin weights by more than 0.01.

## The skeleton

Sculpting changes the clay and never the skeleton. A build with ops also
builds the recipe without them, and takes every joint from that build,
including the pivots that are centred on the skin. Skin weights are then
computed on the sculpted surface. The repair checks reuse the unsculpted
build, so a build with ops takes about twice as long as one without.

## Mirroring

`mirror: "pair"` builds the op once per side as `ID_L` and `ID_R`. The right
copy resolves its frame on the right side and mirrors local x, the same way
an anchor's `at` mirrors. On a bent or rolled trunk the pair is the local
mirror, not a world reflection. Names such as `fin_mid` or `orbit`, and
regions such as `fin`, resolve to each side's copy.

`noise` samples its pattern in the op's frame, so the two copies of a pair
with one `seed` are mirror images. Patterns finer than about four voxels
alias differently on each side of the grid; keep `size` above that for a
symmetric result.

A one-sided op uses `mirror: "none"`, the default. To put it on the left
side of a paired frame, give the frame `"side": "L"`. The swimmer's scar
uses `{"station": "r1", "side": "L"}`.

## Protected zones

`protect` lists zones that no op may move:

- `{"membrane": UID}` covers each rail of the membrane where it is seated
  in the clay. The default radius is twice the sheet thickness plus a voxel.
- `{"region": NAME}` covers a region's clay, on both sides.
- `{"mask": MASK, "frame": ANCHOR}` covers a bounded mask.

`band` is the distance over which protection fades, default two voxels. A
protected vertex that moves anyway is a `sculpt.protectedMoved` fault.

## Build modes

Every build applies the stack. `build`, `check` and `run finish` take
`--sculpt MODE`, and the default is `--sculpt bounded`. Each op visits only the cells of its own box. Two other
modes are available:

- `--sculpt dense` visits every cell. It is the slow reference, and the
  bounded build must match it byte for byte.
- `--sculpt off` builds without the stack. Its output is identical to the
  same recipe with every op disabled or removed.

When a recipe has ops, the grid is sampled densely, so that edits work on
real distances rather than the far-field placeholder. The report's `sculpt`
section lists the mode, the time taken and each resolved op, with its frame,
axes and box. Each applied op also records the cells visited, the cells
changed, the largest change and the changed bounds.

## Review

```sh
pf rust sculpt list RECIPE
pf rust sculpt preview RECIPE --out DIR [--op ID] [--voxel V] [--size 800x600]
```

`sculpt list` shows the stack as resolved: each op by side, its frame
origin and axes, and its box. `sculpt preview` writes:

- `displacement_side.png`, `displacement_front.png` and `displacement_top.png`
  show the whole creature's displacement from the unsculpted surface.
- `op_NAME.png` is a sheet per op (or only the one named by `--op`). It
  shows the surface before and after, the mask weight on the unsculpted
  surface, and the op's own displacement within its reach.

Check that each sheet's displacement stays inside its mask weight, and that
the neighbouring surfaces and protected zones stay cold.

## Repair checks

A build with ops rebuilds the recipe with the stack off and compares the two
rest meshes. The result is `report.sculpt.repair` and the blocking `sculpt`
gate of `check`. A vertex counts as moved when it is more than 0.05 voxel from
the unsculpted surface. Both directions are checked: sculpted vertices
against the unsculpted surface, and unsculpted vertices against the sculpted
one, so surface that an op removed is caught even when what replaces it
lies elsewhere. An op's reach is its mask plus falloff plus a band of
three voxels.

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

Each contact is checked on its own. A fault names the `contact`, with its
rest position and height before and after, so lifting one foot is reported
while another still holds the lowest point.

An op that moved no surface at all gets a `sculpt.noEffect` warning in
`repair.warnings` and in the gate's detail. The build still passes. This
usually means the mask sits inside the clay or off it. Station `w` and `h`
are half-extents, so probe the surface with `surface X Y Z` before placing
a mask in a station frame.

Each fault names the op responsible (`op`, with its pointer `path`) and the
bounds it affected. It also carries a `suggest` edit to try. That is half the
strength, or half the falloff for a leak, written as a `sculptSet` you can
apply. Apply it and build again, because one halving may not be enough.
Attachment faults in `report.connections` are annotated as well. A failing
connection lists the sculpt ops that moved its own or its targets' surface
and the moved bounds, for example an `attachment.detachedPiece` on a barbel
that a deep pinch cut from the body.

In a run, `run candidate` records the repair result under `sculpt` in the
candidate's entry in `RUN/run.json`. For a sculpted recipe it also records
the `membranes`, `sculpt` and `connections` gates under `seams`. `run accept`
refuses a candidate whose stack fails or whose seam gates fail, and the last
accepted candidate stays current. A sculpt can pass its own checks and still
pull the body away from an overlapping part. Apply the smaller edit and
submit a new candidate, or `run reject` to return to the last accepted one.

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

An unknown id fails with `sculpt.unknownId` and lists the ids in the stack.
`sculptSet` replaces one top-level field of the op, and a `null` value
removes it. To change a mask, set the whole `mask`. The applied recipe
builds the same bytes as the same stack written by hand.

## Fine detail

Field operations hold features two or more voxels wide. Those features keep
their region and depth when the clay voxel changes, and they survive the
game detail levels. Detail narrower than about a voxel aliases on the grid
and is lost unevenly on reduced LODs, so the stack does not promise it.
For small scales, short fur and color, add a [material](material.md). It is baked
into the game textures. For pores and fine wrinkles:

- bake a normal map from a finer build, or
- sculpt after `pf rust handoff` in Blender (see the
  [Blender stage](blender.md)).

Neither path is part of the engine's release claim. Blender edits don't
update the recipe.
