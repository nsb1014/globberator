# Bend the trunk in three dimensions

Shape a curved, asymmetric trunk with spine stations. Example station:
```json
{"id":"mid","x":0.03,"y":0.2,"z":0,"w":0.12,"h":0.18,"roll":10}
```
`globberator describe RECIPE` reports frames; `rig inspect RECIPE --out DIR` draws them.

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

- Automatic rounded caps extend at most the smaller of `w` and `h`, shorter on a narrowing trunk. Equal or widening radii have no inward taper and may form a dome. Change the station if its section is wrong; otherwise change cap extent without moving a fitted station.
- Zero extent or a zero-radius point emits no extra rings; flat with positive extent is invalid. Explicit shortening preserves the inward slope where feasible; extension can limit it to keep a monotone profile.
- Caps extend along the authored axis, including upright trunks. `samples`: integer 2–4096, default 64. Use named modes, not booleans.
- `describe RECIPE` (`frames.caps`) and `rig inspect` (`spine.caps`) report sampled endpoints, adjacent radii, taper slopes, automatic/requested/emitted extent, final ring center and flags for rounded taper or limited slope. These are pre-blend primitive measurements, not final mesh bounds; meshing and length-based scaling can change them.
- The authored stations and mounts stay fixed, but surface-projected mounts, holds, pressure, sculpting and mesh-derived root pivots may change. Check `pivots` and the affected motion. [`rig.pivots`](rig-controls.md#override-a-joint-pivot) can preserve a fitted joint position (recipe units before grounding).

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

## An upright body

For a straight, unrolled trunk whose stations run from the hips upward to the
head, the local section turns with the trunk. Recipe/world coordinates are
still +X left, +Y up and +Z forward.

| Field or axis | On this upright trunk |
| --- | --- |
| `theta: 0` | Left side (right on the mirrored instance) |
| `theta: 90` | Back (-Z) |
| `theta: -90` | Front (+Z) |
| `h`, `dorsal`, `ventral` | Front-to-back depth: half-depth, back extent, front extent |
| Local mount X, Y, Z | Outward, backward, upward |

These directions assume no roll or sideways bend; inspect the actual frame if
the trunk is curved. To hang limbs down or build a face pointing forward on an
upright body, it is usually easier to put `"frame": "world"` inside each mount.
This keeps segment and offset coordinates in world directions (the right
instance still mirrors X). On a procedural part, use `"orient": "native"` to
keep its shape axes too; seating modes deliberately turn it. The world frame
does not change where `theta` and `depth` place the root on the local section.

Save this small rest-pose blockout as `upright.json`. The arm pair extends
outward and down, the leg pair descends, and a simple face sits on the front
of the head. No walking motion or joint ranges are implied.

```json
{
  "format": "globberator.recipe", "version": 1, "name": "upright",
  "clay": {"voxel": 0.02},
  "spine": [
    {"id":"hips", "y":0.65, "z":0, "w":0.13, "h":0.10},
    {"id":"chest", "y":1.05, "z":0, "w":0.18, "h":0.12},
    {"id":"neck", "y":1.23, "z":0, "w":0.075, "h":0.075},
    {"id":"head", "y":1.37, "z":0, "w":0.10, "h":0.10}
  ],
  "rig": {"spine":[
    {"name":"pelvis","station":"hips"}, {"name":"chest","station":"chest"},
    {"name":"neck","station":"neck"}, {"name":"head","station":"head"}
  ]},
  "body": {"part":"spine_body","params":{"caps":"round"}},
  "limbs": [
    {"uid":"arm","role":"arm","generator":"chain","mirror":true,
     "mount":{"bind":["chest","neck",0.1],"theta":0,"depth":0.8,"frame":"world"},
     "segments":[[0.20,-0.10,0],[0.12,-0.15,0]],"radii":[0.055,0.04,0.03]},
    {"uid":"leg","role":"leg","generator":"chain","mirror":true,
     "mount":{"bind":["hips","chest",0.03],"theta":0,"depth":0.7,"frame":"world"},
     "segments":[[0.025,-0.28,0.03],[0,-0.28,-0.03]],"radii":[0.07,0.045,0.035],
     "tip":{"part":"foot","forward":[0,0,1],"up":[0,1,0]}}
  ],
  "parts": [
    {"uid":"face","part":"prims","orient":"native",
     "mount":{"bind":["head","head",0],"theta":-90,"depth":0.8,"frame":"world"},
     "params":{"shapes":[{"type":"ellipsoid","center":[0,0,0.02],"radii":[0.085,0.065,0.045]}]}}
  ]
}
```

```sh
globberator try upright.json --views side,front,three_quarter
globberator rig inspect upright.json --out upright-frames
```

## Inspect the frame

`rig inspect RECIPE --out DIR` draws `spine.png`: the clay from the front, side and top, with the
centre line, the stations and their axes (orange sideways, teal up, dark along the trunk), each
section, and which way each mount faces. `describe RECIPE` lists the same as `frames`.

Compare a bent trunk with a reference by its `forwardSpan`, `lateralSpan` and `verticalSpan`, the
sizes you can see. `axialLength` is measured along the bend.
