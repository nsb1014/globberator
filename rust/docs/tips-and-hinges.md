# Tips and hinged pieces

## Give a limb a tip

`limbs[].tip` is one of:

- a stock shape sized to the limb's end: `cap`, `hoof`, `foot`, `pad`, `claw`
  or `bird_foot`;
- `paw_digitigrade`, a toe-walking paw with `size` and `dewclaw`;
- your own shapes: `{"part": "prims", "params": {"shapes": [...]}}`.

Your own shapes use the fields in `describe --part prims`, with the origin at
the limb's last joint, y up and z forward.

`tip.forward` and `tip.up` turn a stock shape or your own shapes. The z axis
follows `forward` exactly, and the y axis stays as close to `up` as it can. They
default to `[0, 0, 1]` and `[0, 1, 0]`. Shapes, hinges, contact points and
`params.offset` all turn together, and any `pitch`, `yaw` or `roll` in `params` is
applied inside the turned frame. Write both for the left side. The right side is
mirrored.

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

The `role` says what drives it: `jaw` (bite, roar), `grip` or `digit` (grasp),
`fin`, `gill`, `spine`, `lure` or `eye`. An arm tip with a grip hinge can
`grasp`. A pair of them can `regrip`, which is not in the default exports. A
hand with no hinge gets neither.

`params.cap` says how clips move the whole part: `look`, `flop`, `flap`,
`sway`, `paddle`, `mouth`, `scan`, `hood` or `glide`.

A limb asks for the curl action with `"motionCap": "curl"`.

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
