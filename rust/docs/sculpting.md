# Sculpting the clay

Ordered local clay edits; pivots stay fixed ([cage](cages.md) moves both). Adapt station/joint names:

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

Unique id [letters,digits,_]; enabled:false skips; note free text; target REGION confines to export region; stage field(default), mesh refused sculpt.unsupportedStage. radius/falloff default 2 voxels; crease/ridge/pinch line radius, falloff 4 voxels.

## Frames and masks

frame joint/station/socket [anchor](volumes-and-membranes.md); surface anchor refused. Local points/vectors/normals; no frame=world rest. Exactly one mask:
- sphere [x,y,z], capsule [a,b], curve [a,b,...]; optional radius.
- path [a,b,...]: nearest skin points, smooth line on one connected surface; radius optional. Sculpt pre-stack clay, other tools finished skin incl plates/imports. on:REGION disambiguates; ambiguity/gap → sculpt.pathJumps.
- plane point+normal: behind plane; region NAME / bone NAME: closest region/owned primitives.
- union/intersect/invert. Lone plane/inversion unbounded → sculpt.unboundedMask; intersect bounded mask.
Full inside, falloff fades outside.

## Mirroring

mirror:"pair" → ID_L/ID_R, right frame and local X mirror (not world on bent/rolled trunk). Unqualified names per-side. noise.size >4 voxels for matching sides. No mirror=one side; frame {"station":"r1","side":"L"} selects left.

## Protected zones

protect list: {"membrane":UID} seated rails, radius=2×thickness+voxel; {"region":NAME} both sides; {"mask":MASK,"frame":ANCHOR} bounded. band fade=2 voxels; movement/removal → sculpt.protectedMoved.

## Look at it

```sh
globberator sculpt list RECIPE
globberator sculpt preview RECIPE --out DIR [--op ID] [--voxel V] [--size 800x600]
```

list sides/frame/box; preview per-op before/after, mask/displacement, whole displacement_*.png. build/check/keep --sculpt off unsculpted; ops may double build time; maintainer --sculpt dense slower equivalent.

<!-- core-end -->

## Detailed operations

### Mouth lines, lids, wrinkles and seams

```json
{"id": "mouth", "op": "crease", "strength": 0.02, "falloff": 0.035,
 "mask": {"path": [[-0.1, 1.03, 0.68], [0, 1.02, 0.84], [0.1, 1.03, 0.68]]}}
```

crease/ridge path smooth surface line; falloff (each side) >strength, ends fade (closed none), pinch=0 plain groove. About 4 voxels falloff. crease/ridge/pinch require mask middle: path/curve/capsule/sphere, union all members with middle; intersect trims. [Shapes](shapes.md) animate these folds.

### Folds and rolls

```json
{"id": "collars", "op": "folds", "size": 0.09, "strength": 0.025, "uneven": 0.4, "seed": 2,
 "mask": {"capsule": [[0, 0.6, 0.35], [0, 0.75, 0.6]]}, "radius": 0.2}
```

Across capsule/curve/path; capsule through neck radius past skin gives rings, surface path roll length radius+falloff (≥size avoids beads). size=8 voxels adjusted to whole number; strength≤size/2; uneven 0–1/.3 varies width/height/wander; seed changes pattern. [Follow shape](shapes.md#folds-that-come-with-a-bend).

### Envelopes

```json
{"id": "skin", "op": "envelope", "group": ["crest"], "strength": 0.018, "falloff": 0.016}
```

group region list instead of mask (optional narrower mask); offset strength then relax half-strength iterations times. Gaps <~2×offset close; only own group joins. mirror:pair per-side name, otherwise unqualified both.

## Repair checks

report.sculpt.repair vs no sculpt; selected pieces fails on faults. Reach=mask+falloff+3 voxels.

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

Faults name op/suggest half strength (leak half falloff); sculpt.noEffect warning mask buried/off skin; station w/h half-extents, surface X Y Z locates skin. Connections/membranes may fail separately, naming ops.

## Editing the stack

apply op IDs:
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

sculptSet replaces field, null removes; set whole mask.

## Fine detail

<2 voxels may disappear. Fine patterns/color via [material](material.md); finer-build normal map or [Blender](blender.md) for pores/wrinkles; Blender edits don't change recipe.
