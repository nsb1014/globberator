# Sculpting the clay

The ordered stack edits local clay while pivots stay fixed ([cage](cages.md) moves both). Adapt the station and joint names:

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

| op | effect; strength/default | additional |
| --- | --- | --- |
| inflate,deflate | out/in distance; 1 voxel | |
| smooth | relax field; 0–1/.5 | iterations=2 |
| grab | vector move multiplier=1 | local vector |
| flatten | toward plane through origin; 0–1/1 | local normal |
| bend,twist | rotate local X/Z ramp along Z; degrees=15 | length |
| taper | scale across Z=.8 | length |
| noise | smooth value noise distance=.5 voxel | size,seed |
| crease,ridge | cut/raise with side draw; depth/height=2 voxels | pinch 0–.9/.5 |
| pinch | draw to mask middle; 0–.9/.5 | |
| folds | rounded rolls height=size/4 | size,uneven,seed |
| envelope | offset+relax group; 2 voxels | group,iterations=2 |

Each id must be unique, using letters, digits and underscores. enabled:false skips the op. note is free text; target REGION confines the edit to an export region. stage defaults to field; mesh is refused with sculpt.unsupportedStage. radius and falloff default to two voxels; crease, ridge and pinch use the line's radius and four voxels of falloff.

## Frames and masks

frame selects a joint, station or socket [anchor](volumes-and-membranes.md); surface anchors are refused. Points, vectors and normals use local axes. Without a frame, they use world rest space. Choose exactly one mask:
- sphere [x,y,z], capsule [a,b], or curve [a,b,...], each with optional radius.
- path [a,b,...] traces a smooth line through nearest skin points on one connected surface, with optional radius. Sculpt reads pre-stack clay; other tools read the finished skin, including plates and imports. Use on:REGION to disambiguate. An ambiguous surface or gap produces sculpt.pathJumps.
- plane uses a point and normal to select the half-space behind the plane. region NAME or bone NAME selects clay closest to that region's or bone's primitives.
- union, intersect or invert combines masks. A lone plane or inversion is unbounded and produces sculpt.unboundedMask; intersect it with a bounded mask.
The op acts fully inside the mask and fades over falloff outside it.

## Mirroring

mirror:"pair" creates ID_L and ID_R. The right side uses its own frame and mirrors local X, not world X on a bent or rolled trunk. Unqualified names select each side. Use noise.size greater than four voxels for matching sides. Omit mirror for one side; frame {"station":"r1","side":"L"} selects the left.

## Protected zones

protect lists protected zones: {"membrane":UID} covers seated rails with radius twice the thickness plus one voxel; {"region":NAME} covers both sides; {"mask":MASK,"frame":ANCHOR} protects a bounded mask. band fades protection over two voxels by default. Movement or removal produces sculpt.protectedMoved.

## Look at it

```sh
globberator sculpt list RECIPE
globberator sculpt preview RECIPE --out DIR [--op ID] [--voxel V] [--size 800x600]
```

List reports sides, frames and boxes. Preview draws each op before and after, its mask and displacement, and whole-model displacement_*.png. Build, check and keep accept `--sculpt off` for the unsculpted version. Ops may double build time. Maintainer-only `--sculpt dense` uses a slower equivalent route.

<!-- core-end -->

## Detailed operations

### Mouth lines, lids, wrinkles and seams

```json
{"id": "mouth", "op": "crease", "strength": 0.02, "falloff": 0.035,
 "mask": {"path": [[-0.1, 1.03, 0.68], [0, 1.02, 0.84], [0.1, 1.03, 0.68]]}}
```

A crease or ridge follows the smooth surface path. falloff on each side must exceed strength; open ends fade and closed paths have no ends. pinch=0 gives a plain groove. Allow about four voxels of falloff. Crease, ridge and pinch require a mask with a middle: path, curve, capsule or sphere; all union members need one. Intersect trims it. [Shapes](shapes.md) animate these folds.

### Folds and rolls

```json
{"id": "collars", "op": "folds", "size": 0.09, "strength": 0.025, "uneven": 0.4, "seed": 2,
 "mask": {"capsule": [[0, 0.6, 0.35], [0, 0.75, 0.6]]}, "radius": 0.2}
```

Rolls lie across a capsule, curve or path. A capsule through the neck with radius beyond the skin creates rings. A surface path produces rolls as long as radius plus falloff is wide; at least size avoids beads. size defaults to eight voxels, adjusted to fit a whole number of rolls. strength is at most half size. uneven ranges from 0 to 1 (default 0.3) and varies width, height and wander. seed changes the pattern. See [follow shape](shapes.md#folds-that-come-with-a-bend).

### Envelopes

```json
{"id": "skin", "op": "envelope", "group": ["crest"], "strength": 0.018, "falloff": 0.016}
```

group lists regions instead of a mask; an optional mask narrows the area. The op offsets the surface by strength, then relaxes at half strength for iterations passes. Gaps under about twice the offset close. Only regions in the group can join. With mirror:pair each name selects that side; otherwise unqualified names cover both.

## Repair checks

report.sculpt.repair compares against unsculpted geometry. The selected pieces diagnostic fails on these faults. Reach is the mask plus falloff and three voxels.

| code | meaning |
| --- | --- |
| sculpt.leak | beyond op reach moved |
| sculpt.protectedMoved | protected moved/removed |
| sculpt.topologyChanged | gained/lost pieces/handles |
| sculpt.bridged | new region contact |
| sculpt.collapsedFaces | degenerate moved triangles |
| sculpt.foldover | faces reverse |
| sculpt.contactChanged | named contact position/height or ground shift changed |
| sculpt.weightsEscaped | weights changed outside reach |

Faults name the op and suggest half strength (half falloff for a leak). sculpt.noEffect warns when a mask is buried or off the skin. Station w and h are half-extents; surface X Y Z locates the skin. Connections or membranes may fail separately and name the ops.

## Editing the stack

Apply uses op IDs:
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

sculptSet replaces a field; null removes it. Replace the whole mask to change it.

## Fine detail

Features under two voxels may disappear. [Material](material.md) represents fine patterns and color without changing silhouette; a normal map from a finer build or [Blender](blender.md) represents shading detail such as pores and wrinkles. Blender edits do not change the recipe.
