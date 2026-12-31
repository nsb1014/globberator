# Change the shape of the skin

Morph weight 0 rest, 1 full; no added bones.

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

ops: [sculpt](sculpting.md) inflate/deflate/grab/flatten/bend/twist/taper/crease/ridge/pinch/folds; same masks/frame/falloff/protect, id optional. smooth/noise/envelope refused (rework clay). Ordered ops read rest masks. pair:true mirrors; shape:smile both, _L/_R one side. ops/moves/stretch required; zero movement error.

## Place by place

```json
"shapes": {"elbow": {"moves": {"reach": 0.05, "at": [[0.4, 0.41, -0.1, 0, 0.02, 0], [0.4, 0.46, -0.1, 0, 0, 0]]}}}
```

moves.at ≤400 [x,y,z,dx,dy,dz] rest-skin rows; same-facing within reach blend, displacement zero pins; ops add. [mend](mend.md) writes moves. Small radius/wide falloff rounded bulge, reverse flat patch.

## Stretch and squash

```json
"shapes": {
  "reach": {"stretch": {"bones": ["trunk_0", "trunk_1", "trunk_2", "trunk_3"], "by": 1.5}},
  "land": {"stretch": {"bones": ["pelvis", "spine1", "spine2", "chest"], "by": 0.75}}
}
```

by .3–3 length multiplier; separate shorten/lengthen shapes. volume share=1 (0 length only); thickness fades at adjoining skin, full tips. All affected bones incl trunk ends, omit _L for pair; attached bones remain size, unjointed parts stretch. Combined stretches add; nonpositive length error names bone/shape/time. Bone-point hold not stretching skin; nonstretching bone/scene foot hold+crouch. Skin and downstream joint translations, not scale; import translations too. Thickness exact weights 0/1; intermediate error <2% radius by1.5, ~5% by2, 12% by3.

## Folds that come with a bend

```json
"shapes": {
  "nape": {"follow": {"bones": ["neck", "head"], "by": [-45, 0, 0]}, "ops": [
    {"op": "folds", "size": 0.07, "strength": 0.02, "radius": 0.05, "falloff": 0.06,
     "mask": {"path": [[0, 0.72, 0.5], [0, 0.86, 0.66]]}}]}
}
```

follow from tracks/drivers/support/springs/holds; every applicable clip. by rest-relative XYZ degrees in recipe axes (half turn half shape, opposite none), from onset fraction 0–.95, bones turns sum; pair mirrors. Adds to tracks; skin holds/rom see follow. No stretch follow (moves joints). Rest fold via shallow sculpt copy. Collapsed otherwise-correct bend: [mend --form](mend.md) may saturate/refuse.

## Flex a muscle and tense it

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

Effort separate from bend allows straight-joint tension; clamp at 1. Opposing deflate balances swelling. Authored deformation, not muscle/tendon simulation.

## Move it

shape:NAME [[t,value],...] in tracks/overlay or [driver](drivers.md); contributions sum/clamp 0–1, simultaneous deformations add. Morph before skin bends. Clip report shapes min/max.

## Check it

Linear morph can clip corners (eyelid): bone/intermediate shape. Renders/clip checks use deformed skin, rom follow shapes only; baked shading rest.

## In the exported file

glTF morphs mesh.extras.targetNames all LODs, moved vertices only. [Blender handoff](../../docs/local-handoff.md) animated shape keys, checked roundtrip.
