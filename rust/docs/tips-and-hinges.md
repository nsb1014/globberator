# Tips and hinged pieces

## Give a limb a tip

Author `limbs[].tip` with your own shapes:
```json
{"part":"prims","params":{"shapes":[{"type":"ellipsoid","center":[0,0,0],"radii":[0.035,0.025,0.06]}]}}
```
A tip can contain hinged pieces. For a more articulated digit hierarchy, use [authored joint trees](skeleton.md).
Explicit `tip:null` removes it. Optional stock shapes sized to the limb end: `cap`, `hoof`,
`foot`, `pad`, `claw`, `bird_foot`, or `paw_digitigrade` (toe-walking, with `size`, `dewclaw`).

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

The `role` identifies the actuator's anatomical function (jaw, grip, digit,
fin, gill, spine, lure or eye). Inspect the actual hinge in `rig resolve`;
author its motion with a bone track or typed op within that joint's declared
range. A hinge does not create a named animation. Mark a hinged jaw with
`params.cap:"mouth"` only if an explicit `hand_to_mouth` control needs to
identify that target. Use `params.joint:true`
to give an unchained part a joint for direct motion.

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
