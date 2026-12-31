# Bend the trunk in three dimensions

```json
{"id":"mid","x":0.03,"y":0.2,"z":0,"w":0.12,"h":0.18,"roll":10}
```

## Station fields

| field | meaning/default |
| --- | --- |
| id | unique required |
| x,y,z | recipe units +X left,+Y up,+Z forward; 0 |
| w,h | half-width/height required unless both sides given |
| left,right | +/− lateral, default w |
| dorsal,ventral | above/below, default h |
| exponent | 1–16, 2 ellipse, higher square |
| roll | right-handed degrees tangent, positive left up, 0 |
| contour | polygon [u,v] replaces extents, none |

The maximum station turn is 150 degrees. spine.reversal suggests an intermediate point. spine.foldover means the bend is tighter than the body thickness; widen the bend or slim the stations.

## The ends of the trunk

body.params.caps accepts taper (default, continues slope; rounded when widening), round (half ellipse; narrowing may form a knob or crease), or flat (no cap). An object sets start and end independently (omitted=taper); each takes a mode string or {"mode":"taper","extent":0.035}. A single mode/extent object applies to both; mode defaults to taper, extent to automatic. Automatic rounded extent is at most min(w,h), shorter when narrowing; equal or widening radii may dome. Explicit extent is in recipe units along the authored axis. Zero extent or radius creates no extra rings; positive flat extent is invalid. Shortening preserves slope where possible; extension can limit slope to maintain a monotone profile. samples is an integer from 2 to 4096, default 64. Boolean modes are invalid. describe frames.caps and rig inspect spine.caps report sampled endpoints, radii and slopes; automatic, requested and emitted extent; final center and rounded or limited slope flags. These are pre-blend measurements, not final bounds; meshing and scale can change them. Stations and authored mounts remain fixed, but surface mounts, holds, pressure, sculpting and mesh-derived pivots can move. The report gives pivots; [rig.pivots](rig-controls.md#override-a-joint-pivot) fixes an ungrounded recipe position.

## Closed section contours

```json
{"id": "mid", "x": 0.35, "y": 0.63, "z": 0,
 "contour": [[0.16, 0.0], [0.06, 0.24], [-0.06, 0.24], [-0.16, 0.0], [-0.08, -0.15], [0.08, -0.15]]}
```

contour gives [u lateral left, v up] in recipe units and joins last to first. It needs at least three points around [0,0] without self-crossing. Neighboring contours may differ in point count and starting point. theta is the angle from the curve, depth 1 is the outermost surface, and a notch has depth below 1. surface X Y Z measures a point.

## Which way is up

The smooth trunk transports up without twisting. A rising and turning bend may lean; adjust roll.

## Mounts on a bent trunk

Mounts rotate and mirror about the local middle. rootOffset and offset use XYZ outward, up and forward. frame:world retains world axes. rig edit --delta uses world axes.

## An upright body

For a straight, unrolled hip-to-head trunk, theta 0 points left (right on the mirror), 90 points backward −Z, and −90 points forward +Z. h is half-depth; dorsal and ventral are back and front extents. Local mount XYZ are outward, backward and up. World XYZ remain unchanged. frame:world keeps segment and offset axes in world space (the right instance mirrors X), and orient:native preserves procedural shape axes. theta and depth still use the local section. No walk or joint ranges are implied.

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

rig inspect writes spine.png with front, side and top views, center line, stations, section and mount directions. Orange shows lateral, teal up and dark the tangent. describe RECIPE reports frames. forwardSpan, lateralSpan and verticalSpan measure projected dimensions; axialLength measures along the bend.
