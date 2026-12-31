# Change the shape of the skin

Morph weight 0 is rest and 1 is the full shape. Morphs add no bones.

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

ops uses [sculpt](sculpting.md) inflate, deflate, grab, flatten, bend, twist, taper, crease, ridge, pinch and folds, with the same masks, frame, falloff and protect; id is optional. smooth, noise and envelope are refused because they rework clay. Ops apply in order and read rest masks. pair:true mirrors a shape; shape:smile drives both sides, _L/_R one side. Provide ops, moves or stretch. Zero movement is an error.

## Place by place

```json
"shapes": {"elbow": {"moves": {"reach": 0.05, "at": [[0.4, 0.41, -0.1, 0, 0.02, 0], [0.4, 0.46, -0.1, 0, 0, 0]]}}}
```

moves.at accepts up to 400 rest-skin rows [x,y,z,dx,dy,dz]. Nearby moves within reach on similarly facing skin blend; zero displacement pins the skin. ops add to them. [Mend](mend.md) writes moves. A small radius with wide falloff creates a rounded bulge; the reverse creates a flat patch.

## Stretch and squash

```json
"shapes": {
  "reach": {"stretch": {"bones": ["trunk_0", "trunk_1", "trunk_2", "trunk_3"], "by": 1.5}},
  "land": {"stretch": {"bones": ["pelvis", "spine1", "spine2", "chest"], "by": 0.75}}
}
```

by sets a length multiplier from 0.3 to 3; use separate shapes for shortening and lengthening. volume is the retained volume fraction (default 1; 0 changes only length). Thickness fades at adjoining skin and is full at free tips. Name all affected bones, including trunk ends; omit _L for pairs. Attached bones retain their size and unjointed parts stretch. Stretches add; nonpositive length produces an error with bone, shape and time. A bone-point hold keeps the point, not the stretching skin; use a nonstretching bone, or a scene foot hold with crouch. Stretch changes skin and downstream joint translations, not scale. Import translations too. Thickness is exact at weights 0 and 1; intermediate error is under 2% of radius at by:1.5, about 5% at 2 and 12% at 3.

## Folds that come with a bend

```json
"shapes": {
  "nape": {"follow": {"bones": ["neck", "head"], "by": [-45, 0, 0]}, "ops": [
    {"op": "folds", "size": 0.07, "strength": 0.02, "radius": 0.05, "falloff": 0.06,
     "mask": {"path": [[0, 0.72, 0.5], [0, 0.86, 0.66]]}}]}
}
```

follow responds to tracks, drivers, support, springs and holds in every applicable clip. by uses rest-relative XYZ degrees in recipe axes; half the turn gives half the shape and the opposite turn gives none. from is the onset fraction (0–0.95); bone turns sum and pair mirrors. Follow adds to tracks, and skin holds and rom see it. Stretch cannot use follow because it moves joints. A shallow sculpt copy creates rest folds. For a collapsed but otherwise correct bend, [mend --form](mend.md) may saturate or refuse.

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

Separating effort from bend allows tension in a straight joint; weight clamps at 1. An opposing deflate balances swelling. This is authored deformation, not muscle or tendon simulation.

## Move it

Use shape:NAME [[t,value],...] in tracks, overlay or a [driver](drivers.md). Contributions sum and clamp to 0–1; simultaneous deformations add. Morphs apply before skin bends. The clip report gives minimum and maximum shapes values.

## Check it

A linear morph can cut corners (for example, an eyelid). Use a bone or intermediate shape. Renders and clip checks use deformed skin; rom uses follow shapes only. Shading is baked in rest pose.

## In the exported file

glTF morphs use mesh.extras.targetNames at all LODs and store only moved vertices. [Blender handoff](../../docs/local-handoff.md) imports animated shape keys and checks the round trip.
