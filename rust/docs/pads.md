# Rest a body on the ground

Geometric flatten/bulge below flat ground; no pressure solver. Limb contact: [soft skin](soft.md). Merge fields into blank trunk, preserve rig spine/declare carrier rotation and translation ranges.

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

Pad covers nearly straight stretch; multiple for curved/coiled.

## Lower the body onto it

Height tracks or settle op: on=name/list (all pads), press=.5 depth fraction, tilt=false (pitch both ends), start/end/ramp=seconds (whole clip defaults). Ground intervals e.g. [[1,2]] ramp down at 1/up by 2, outside unchanged. ground:false forbids; omitted ground lets settle declare contact. After tracks/springs, before scene [holds](holds.md); no automatic limb/spine/roll posing. Start/end at clip boundaries stays down; loop both or neither. Mask fade bears no weight; sinking limb roots require authored pose. Flat Y=0 only.

## Read the result

Clip pads: pressed (1 full)/peak time, touches (fraction keys grounded), stillUnder (residual depth/time: raise body or adjust depth), settled movement/tiltDeg, offTheGround (no grounded overlap). Overlaps shared skin lifts once. Ground intervals govern activity. GLB morphs pad_NAME_1 onwards, no runtime simulation.
