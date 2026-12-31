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

Max turn 150°; spine.reversal suggests intermediate point; spine.foldover bend tighter than thickness → wider bend/slimmer stations.

## The ends of the trunk

body.params.caps: taper(default, slope; widening rounded), round(half ellipse, narrowing can knob/crease), flat(no cap). Object start/end (omitted=taper), each mode string or {"mode":"taper","extent":0.035}; single object applies both (mode default taper, extent automatic). Rounded automatic extent ≤min(w,h), shorter when narrowing; equal/widening dome. Explicit extent recipe units along authored axis; 0/zero-radius no rings; flat positive invalid; shortening retains slope if possible, extension limits slope for monotone profile. samples integer 2–4096 default64; no bool modes. describe frames.caps / rig inspect spine.caps: sampled endpoints/radii/slopes, auto/requested/emitted extent, final center, rounded/limited slope flags (preblend, not bounds; mesh/scale affects). Stations/authored mounts fixed; surface mounts, holds, pressure, sculpt and mesh-derived pivots may move; report pivots, [rig.pivots](rig-controls.md#override-a-joint-pivot) fixes ungrounded recipe position.

## Closed section contours

```json
{"id": "mid", "x": 0.35, "y": 0.63, "z": 0,
 "contour": [[0.16, 0.0], [0.06, 0.24], [-0.06, 0.24], [-0.16, 0.0], [-0.08, -0.15], [0.08, -0.15]]}
```

contour [u lateral left,v up] recipe units, closed last→first; ≥3 points around [0,0], non-self-crossing; neighboring counts/starts vary. theta angle from curve, depth1 outermost, notch <1. surface X Y Z measures point.

## Which way is up

Smooth trunk transports up without twisting; rising+turning may lean, adjust roll.

## Mounts on a bent trunk

Mounts rotate/mirror about local middle; rootOffset/offset XYZ outward/up/forward. frame:world keeps world axes. rig edit --delta world-axis.

## An upright body

Straight unrolled hip→head: theta0 left (mirror right), 90 back −Z, −90 front +Z; h half-depth, dorsal back, ventral front; local mount XYZ outward/backward/up. World XYZ unchanged; frame:world segments/offsets (right mirrors X), orient:native procedural axes; theta/depth still local. No default walk/ranges.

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

rig inspect → spine.png front/side/top, center/stations/orange lateral/teal up/dark tangent/sections/mount directions; describe RECIPE frames. forwardSpan/lateralSpan/verticalSpan dimensions, axialLength along bend.
