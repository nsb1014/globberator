# Rest a body on the ground

Pads geometrically flatten and bulge skin below flat ground; they are not a pressure solver. For limb contact use [soft skin](soft.md). Merge these fields into a blank trunk, preserving its rig spine and declaring carrier rotation and translation ranges.

```json
"rig": {"constraints": {"pelvis": {"type": "hinge", "axis": [1, 0, 0], "min": -30, "max": 30,
  "translation": [[-0.005, 0.005], [-0.25, 0.3], [-0.15, 0.15]]}}},
"pads": {"belly": {"depth": 0.04}},
"motion": {"clips": {"nap": {"from": "rest", "length": 2, "ground": [[0.1, 2]],
  "tracks": {"bone:pelvis.translation": [[0, 0, 0.3, 0]], "bone:pelvis.rotation": [[0, -12, 0, 0]]},
  "ops": [{"op": "settle", "id": "down", "start": 0.1, "end": 2, "ramp": 0.5, "tilt": true}]}}}
```

## Choose the pad

Recipe units.

| key | default/meaning |
| --- | --- |
| depth | required indentation, ≤.4 local thickness |
| mask/frame/radius/protect | whole trunk; [sculpt](sculpting.md) selection |
| falloff | 6 voxels or 2×depth |
| down | [0,-1,0] rest direction, [1,0,0] left flank |
| bulge | 1 redistributed-volume share (0 none) |
| count | 4 axial stretches, 1–16; more follow crawl wave |
| pair | false mirror mask |

One pad covers a nearly straight stretch. Use multiple pads for curved or coiled bodies.

## Lower the body onto it

Use height tracks or a settle op. Set on to a pad name or list (default all pads), press to a depth fraction (0.5), and tilt to pitch both ends (false). Start, end and ramp are seconds, with the whole clip as default. Ground intervals such as [[1,2]] ramp down at 1 and up by 2, leaving outside poses unchanged. ground:false forbids settling; omitted ground lets settle declare contact. Settling runs after tracks and springs, before scene [holds](holds.md). No automatic limb, spine or roll posing occurs. Settling at a clip boundary stays down; a loop needs both boundaries or neither. Mask fade bears no weight; sinking limb roots require authored poses. Only flat Y=0 is supported.

## Read the result

Clip pads reports pressed (1 full depth) and peak time, touches (fraction of keys grounded) and stillUnder (residual depth and time; raise body or adjust depth). settled reports movement and tiltDeg. offTheGround means no overlap with grounded time. Overlapping pads lift shared skin once. Ground intervals govern activity. GLB morphs are named pad_NAME_1 onwards; there is no runtime simulation.
