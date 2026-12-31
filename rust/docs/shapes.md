# Change the shape of the skin

Skin morphs use weight 0 for rest, 1 for full deformation; ordinary shapes add no bones.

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
    "croak": {"from": "rest", "ground": false, "length": 2, "loop": true, "tracks": {"shape:throat": [[0, 0], [0.5, 1], [1.5, 0], [2, 0]]}},
    "faces": {"from": "rest", "ground": false, "length": 2, "loop": true, "tracks": {"driver:mood": [[0, 0], [1, 1], [2, 0]]}}
  }
}
```

## Write a shape

- `ops`: [sculpt operations](sculpting.md) `inflate`, `deflate`, `grab`, `flatten`, `bend`, `twist`, `taper`, `crease`, `ridge`, `pinch`, `folds`. Same masks, frames, falloff and protect; optional id. `smooth`, `noise`, `envelope` rework clay so are refused. Ops run in order; masks always read resting skin.
- `pair: true` mirrors the left shape. `shape:smile` drives both; `shape:smile_L`/`_R` drive one.
- Provide `ops`, `moves` or `stretch`; a shape moving nothing is an error.

## Place by place

```json
"shapes": {"elbow": {"moves": {"reach": 0.05, "at": [[0.4, 0.41, -0.1, 0, 0.02, 0], [0.4, 0.46, -0.1, 0, 0, 0]]}}}
```

`moves` (also written by [motion mend](mend.md)) specifies up to 400 rest-skin `at` rows: `x,y,z,dx,dy,dz`. Skin blends nearby same-facing moves within `reach`; zero displacement pins it. `ops` add to these.

For a round swelling, use a small `radius` with a wide `falloff`. A wide `radius` with a
short `falloff` lifts a flat patch with steep sides.

## Stretch and squash

```json
"shapes": {
  "reach": {"stretch": {"bones": ["trunk_0", "trunk_1", "trunk_2", "trunk_3"], "by": 1.5}},
  "land": {"stretch": {"bones": ["pelvis", "spine1", "spine2", "chest"], "by": 0.75}}
}
```

- `by`: length multiplier, 0.3–3 at full shape. Author separate shapes for shortening and lengthening.
- `volume`: retained volume fraction (default 1); 0 changes length only. Thickness eases at adjoining skin, full at free tips.
- Name all affected bones, including both ends of a trunk; `describe` lists names. Omit `_L` for pairs.
- Attached bones move along at their own size; unjointed parts stretch with skin. Joint an eye/plate to preserve its form.
- Simultaneous stretches add; a zero/negative resulting length is rejected with bone, shape and time.
- Bone-point holds retain their point, not stretching skin; hold a nonstretching bone. For feet drifting as trunk length changes, hold them to the scene with crouch for reach.

Stretch shapes move skin and downstream joint translations, not bone scales. Import translations as well as rotations. Thickness is exact at weights 0 and 1; intermediate error is under 2% of radius at `by: 1.5`, about 5% at 2 and 12% at 3.

## Folds that come with a bend

`follow` activates a shape with joint turns from tracks, drivers, explicit support schedules, springs or holds, in every applicable clip.

```json
"shapes": {
  "nape": {"follow": {"bones": ["neck", "head"], "by": [-45, 0, 0]}, "ops": [
    {"op": "folds", "size": 0.07, "strength": 0.02, "radius": 0.05, "falloff": 0.06,
     "mask": {"path": [[0, 0.72, 0.5], [0, 0.86, 0.66]]}}]}
}
```

- `by`: rest-relative XYZ degrees in recipe axes (regardless of world facing). Half turn gives half shape; opposite turn gives none.
- `from`: share of `by` where shape begins (0–0.95), useful for a second shape at deep bends.
- `bones`: turns add across joints. With `pair`, right follows mirrored turn.
- Adds to shape tracks; skin holds follow deformed skin, and `rom` shows follow shapes. Stretch cannot follow because it moves joints.

[`folds`](sculpting.md#folds-and-rolls) creates rolls, `inflate` bulges, `crease` cuts a line. For collapse on an otherwise correct bend, [`motion mend --bone BONE --form`](mend.md) can restore form but may saturate or refuse. A shallow copy in `sculpt` creates rest folds.

## Flex a muscle and tense it

Build the resting mass with [volumes](volumes-and-membranes.md). For the moving skin, place an elongated `path` along the muscle, not a round swelling. Example for paired arms with declared elbow ranges; fit the points to your resting surface:

```json
"shapes": {
  "arm_bend": {"pair": true, "follow": {"bones": ["arm_1"], "by": [-45, 0, 0]}, "ops": [
    {"op": "inflate", "mask": {"path": [[0.16, 0.39, 0.25], [0.19, 0.34, 0.25], [0.2, 0.29, 0.25]]},
     "radius": 0.018, "falloff": 0.06, "strength": 0.015}]},
  "arm_effort": {"pair": true, "ops": [
    {"op": "inflate", "mask": {"path": [[0.16, 0.39, 0.25], [0.19, 0.34, 0.25], [0.2, 0.29, 0.25]]},
     "radius": 0.018, "falloff": 0.06, "strength": 0.008}]}
},
"motion": {"clips": {"flex": {"from": "rest", "ground": false, "length": 2, "loop": false, "tracks": {
  "bone:arm_1_L.rotation": [[0, 0, 0, 0], [1, -45, 0, 0], [1.5, 0, 0, 0], [2, 0, 0, 0]],
  "bone:arm_1_R.rotation": [[0, 0, 0, 0], [1, -45, 0, 0], [1.5, 0, 0, 0], [2, 0, 0, 0]],
  "shape:arm_effort": [[0, 0], [1, 1], [1.5, 0.7], [2, 0]]}}}}
```

Separate effort from bend to retain straight-joint tension without saturating a shape at 1. An opposing `deflate` balances swelling. This is authored deformation, not simulated muscle/tendon force.

## Move it

- `"shape:NAME": [[t, value], ...]` works in a clip's `tracks` or `overlay`, and as a move in a
  [driver](drivers.md). One driver can open a jaw and fill a pouch together.
- Everything that moves a shape adds up, held between 0 and 1. Shapes that are on together
  add their movements.
- The skin moves first, then bends with its bones, so a pouch follows the head.
- The report lists each clip's `shapes` with their lowest and highest values.

## Check it

Morphs interpolate in straight lines, so a large turn (e.g. eyelid over an eye) cuts the corner. Use a bone or add an intermediate shape.

Renders and the checks on clips use the changed skin. `rom` bends joints with only the
shapes that `follow` them on, and baked shading keeps the resting form.

## In the exported file

Shapes are standard glTF morph targets, named in `mesh.extras.targetNames`, on every
detail level. Only the vertices that move are stored. The Blender [handoff](../../docs/local-handoff.md)
brings them in as shape keys with their animation, and the handoff checks both on the way back.
