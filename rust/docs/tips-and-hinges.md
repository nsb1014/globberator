# Tips and hinged pieces

## Give a limb a tip

Author `limbs[].tip` with your own shapes:
```json
{"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.035,0.025,0.06]}]}}
```
Tips support hinges; branched digits: [joint trees](skeleton.md). `tip:null` removes tip. Stock shapes sized to limb end: `cap`, `hoof`, `foot`, `pad`, `claw`, `bird_foot`, `paw_digitigrade` (toe-walking; `size`, `dewclaw`).

Custom shapes: `describe --part prims`; origin last joint, Y up/Z forward.

`tip.forward` (default `[0,0,1]`) aligns Z; `tip.up` (`[0,1,0]`) approximates Y. Shapes, hinges, contacts and `params.offset` turn together; `params.pitch/yaw/roll` inside turned frame. Author left, right mirrors.

## Move a piece on a hinge

`params.hinges` gives a part or tip moving pieces. Bind a shape to one with
`"hinge": NAME`. This grip opens 35 degrees:

```json
{"part": "prims", "params": {
  "hinges": {"grip": {"pivot": [0, 0.03, 0.02], "axis": [1, 0, 0], "angle": 35, "role": "grip"}},
  "shapes": [
    {"type": "cone", "a": [0, 0, 0], "b": [0, 0.1, -0.02], "r": [0.03, 0.01]},
    {"type": "cone", "hinge": "grip", "a": [0, 0.03, 0.02], "b": [0, 0.1, 0.03], "r": [0.015, 0.008]}]}}
```

`role`: jaw, grip, digit, fin, gill, spine, lure or eye. `rig resolve` gives actual hinge; animate via track/op within declared range, no automatic clip. `params.cap:"mouth"` only for explicit `hand_to_mouth`; `params.joint:true` adds joint to unchained part.

## Choose where a foot touches

The heel, sole and toe points decide where a foot plants. For your own shapes,
set `tip.contactMode`:

- **Omit it** to sample the end of the leg.
- **`tipMesh`** measures the lowest 15% of the tip's visible clay. The build
  fails if fewer than three vertices qualify.
- **`anatomical`** uses `params.contacts`, which must name `heel`, `sole` and
  `toe`. They follow the shapes when the tip turns or mirrors.

Neither mode proves that the whole moving foot clears the ground. Review the
posed foot in the export.
