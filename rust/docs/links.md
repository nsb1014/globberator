# Linked joints

Mechanical loops (jaw, piston, folding linkage) leave the skeleton open at a pin; `follow` bars solve closure within their range.

```json
"skeleton": {"joints": [
  {"id": "crank", "parent": "chest", "at": [0, -0.1, 0.1],
   "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": 0, "max": 45}},
  {"id": "rod", "parent": "crank", "at": [0, -0.12, 0.02],
   "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": -35, "max": 0}},
  {"id": "beak", "parent": "chest", "at": [0, 0.05, 0.2],
   "constraint": {"type": "hinge", "axis": [1, 0, 0], "min": 0, "max": 25}}]},
"rig": {"links": {
  "jaw": {"axis": [1, 0, 0], "follow": ["rod", "beak"],
          "pins": [{"at": [0, 0.33, 0.78], "joins": ["rod", "beak"]}]}
}},
"motion": {"clips": {"bite": {"from": "rest", "ground": false, "length": 1, "loop": true, "tracks": {
  "bone:crank.rotation": [[0, 0, 0, 0], [0.5, 40, 0, 0], [1, 0, 0, 0]]}}}}
```

Four bars on `chest`: track drives crank, link solves rod and beak. Merge `rig.links` into existing rig.

## Write a link

- `pins`: two bones (`joins`) meet at rest at `at` (recipe-space point or bone name). Joint placement determines bar lengths.
- `follow`: bars solved (two per pin in flat loops); omit the driven bar, move with tracks/[drivers](drivers.md).
- `axis`: recipe-space rotation axis; [hinge](skeleton.md#constraints) uses own axis/limits, [slide](rig-controls.md#slide-a-part-along-a-line) its line.
- `"pair": true`: mirror; omit `_L`/`_R`.

Follow overrides keys and carrying [holds](holds.md); a gripping limb follows the bar. Driving holds solve before downstream grips.

Bone scale changes bar lengths. Links may drive one another; place mutually dependent pins and bars in one link.

## Read the result

Clip `links`: `moves` (degrees or recipe-unit length), widest pin `gap` including between keys, unwrapped `solverCoordinateRange`. `rig pose` closes links too.
- `open` (time, check warning): driver exceeds reach; bar lengths unchanged. Reduce driver or lengthen bar.
- `betweenKeys`: closure at keys, drift between. Raise `motion.fps` or slow clip.

## Limits

- Mount both ends on the same bone; bending separate hosts pulls pins sideways.
- One axis or straight slide per bar; no freely twisting 3D loops.
- At aligned bars the prior bend direction persists. Loop ends on opposite branch: `flipped` and check warning; stop short.
- A [glide](glides.md) can't go over a part that a link moves.
- `rom` turns one joint at a time and leaves loops open.

## In the exported file

Ordinary bones, baked keys; a runtime driving the bar must solve closure itself.
