# Bend the trunk in three dimensions

Spine stations can move sideways, roll the cross-section and give each side
its own extent.

## Station fields

| Field | Meaning | Default |
| --- | --- | --- |
| `id` | Unique station name | required |
| `x`, `y`, `z` | Centre in recipe units. +X is the creature's left, +Y up, +Z forward | 0 |
| `w`, `h` | Half-width and half-height | required unless both sides are given |
| `left`, `right` | Half-width on each side, toward +lateral and -lateral | `w` |
| `dorsal`, `ventral` | Half-height above and below the centre | `h` |
| `exponent` | Section shape: 2 is an ellipse, higher is squarer (1 to 16) | 2 |
| `roll` | Degrees about the trunk tangent, right-handed: positive turns the left side up | 0 |
| `contour` | A closed section polygon of `[u, v]` points, replacing the extents (see below) | none |

The trunk can't turn more than 150 degrees at a station. `spine.reversal` gives a point to add in
between. `spine.foldover` means that a bend is tighter than the body is thick: make the bend
wider or the stations slimmer.

## The ends of the trunk

The trunk goes on past its first and last station. `caps` in `body.params` says how. A single mode applies to both ends; an object sets them independently in authored spine order:

| `caps` | The end |
| --- | --- |
| `"taper"` | Default. Continues the slope of inward-tapering sections; widening radii use the rounded profile instead |
| `"round"` | Intentionally rounded end (half a ball or ellipse). Where the trunk narrows it can leave a crease and a knob |
| `"flat"` | Flat (no added cap) |
| `{"start":"taper","end":"round"}` | Independent modes at the first and final station; either omitted end defaults to taper |
| `{"start":{"mode":"taper","extent":0.035},"end":"round"}` | Set the start cap's actual axial extension to 0.035 recipe units, independently of the end station size |
| `{"mode":"round","extent":0.02}` | Same explicit cap on both ends. Omit mode for taper, or extent for the automatic length |

An automatically rounded end is at most as long as the smaller of the station's `w` and `h`, and shorter where the trunk narrows. For a fuller
rump or a blunter nose, make the end station bigger if the section itself is too small. Otherwise set the cap extent independently; do not move a fitted station just to remove its dome. With no explicit extent, equal or widening radii have no inward taper slope and can still produce a rounded dome. A zero extent emits no cap, just like flat; flat cannot have positive extent. A pointed end with a zero radius emits no extra rings even if requested. An explicit shortening keeps the inward-narrowing slope where feasible; a long extension can limit it to retain a monotone profile.

Changing an end mode or extent moves the skin at that end, not its stations or mounts defined on the spine. `describe RECIPE` (frames.caps) and `rig inspect` (spine.caps) report the exact sampled endpoint and adjacent radii, effective taper slopes, automatic/requested/emitted extent and final cap ring center before blending or meshing, alongside station/mount frames. The report flags a rounded taper and limited explicit slope; it is a primitive measurement, not the final GLB skin bound. Look again at what is held, pressed or sculpted there, including surface-projected mounts. The existing mesh-derived root-pivot fit may move an exported joint even when its authored mount frame is byte-for-byte unchanged; inspect the build report's `pivots` and recheck motion. To hold a specific fitted joint position intentionally, use the existing [rig.pivots](rig-controls.md#override-a-joint-pivot) control (in recipe units before grounding). This is a separate choice, not a required step for changing a cap. Meshing can shift sampled vertices slightly, and a length-based scale may rescale the result. Prefer the default taper; use `"round"` only for an intentionally rounded end. Caps extend along the authored spine axis, even on an upright creature. Replace obsolete boolean settings with `"round"` for true or `"flat"` for false. `samples` is an integer from 2 to 4096 (default 64).

## Closed section contours

Give a station a `contour` to shape its section with a polygon instead of an
ellipse. Each point is `[u, v]` in recipe units from the trunk curve, with
`u` along the section's lateral axis (toward the left) and `v` along its up
axis. The last point joins the first:

```json
{"id": "mid", "x": 0.35, "y": 0.63, "z": 0,
 "contour": [[0.16, 0.0], [0.06, 0.24], [-0.06, 0.24], [-0.16, 0.0], [-0.08, -0.15], [0.08, -0.15]]}
```

Neighbours can have any number of points, and start anywhere. A contour needs three or more
points, must go round the trunk curve (`[0, 0]`), and may not cross itself.

On a trunk with contours, a mount's `theta` is the angle from the curve, and depth 1 is the
outermost skin in that direction. The bottom of a notch is at a depth below 1. Ask `surface X Y Z`
for the values at a point.

## Which way is up

Between stations the trunk follows a smooth curve, and "up" is carried along it without twisting. A
bend that rises and turns at once can make the back lean. Set `roll` on the station to stand it up
again.

## Mounts on a bent trunk

Limbs and parts turn with the trunk where they are mounted, and a pair mirrors across the trunk's
own middle. `rootOffset` and `offset` use the same axes: x outward, y up, z forward. Set
`"frame": "world"` in the mount to keep the world's axes.

`rig edit --delta` moves along the world's axes, wherever the limb faces.

## Inspect the frame

`rig inspect RECIPE --out DIR` draws `spine.png`: the clay from the front, side and top, with the
centre line, the stations and their axes (orange sideways, teal up, dark along the trunk), each
section, and which way each mount faces. `describe RECIPE` lists the same as `frames`.

Compare a bent trunk with a reference by its `forwardSpan`, `lateralSpan` and `verticalSpan`, the
sizes you can see. `axialLength` is measured along the bend.
