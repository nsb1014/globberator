# Rest a body on the ground

Use pads to flatten and bulge clay skin where an authored clip presses it below flat ground: a crawling belly, a sleeping flank, or an underside. Use [soft skin](soft.md) for contact from the creature's own limbs. Pads are geometric response, not a ground-pressure or load solver.

```json
"rig": {"constraints": {"pelvis": {"type": "hinge", "axis": [1, 0, 0], "min": -30, "max": 30,
  "translation": [[-0.005, 0.005], [-0.25, 0.3], [-0.15, 0.15]]}}},
"pads": {"belly": {"depth": 0.04}},
"motion": {"clips": {"nap": {"from": "rest", "length": 2, "ground": [[0.1, 2]],
  "tracks": {"bone:pelvis.translation": [[0, 0, 0.3, 0]], "bone:pelvis.rotation": [[0, -12, 0, 0]]},
  "ops": [{"op": "settle", "id": "down", "start": 0.1, "end": 2, "ramp": 0.5, "tilt": true}]}}}
```

Merge these fields into a blank trunk recipe (retain its rig spine). Declare carrier rotation and translation ranges for the actual body and settle motion.

## Choose the pad

Lengths in recipe units.

| Key | Default | Meaning |
| --- | --- | --- |
| `depth` | required | Max indentation, capped at 0.4 of local thickness. |
| `mask`, `frame`, `radius`, `protect` | whole trunk | Skin selection ([sculpting](sculpting.md)). |
| `falloff` | 6 voxels or 2× depth | Fade distance. |
| `down` | [0,-1,0] | Rest-facing direction: [1,0,0] for left flank. |
| `bulge` | 1 | Share of flattened volume redistributed; 0 none. |
| `count` | 4 | Separate stretches along body, 1–16. More follow a crawl wave better. |
| `pair` | false | Mirror mask. |

One pad covers a nearly straight body stretch; use several for curved/coiled bodies.

## Lower the body onto it

Key the height yourself, or use a `settle` op:

| Key | Default | Meaning |
| --- | --- | --- |
| `on` | every pad | Pad name or list. |
| `press` | 0.5 | Fraction of pad depth pressed. |
| `tilt` | false | Pitch the body to rest both front and rear. |
| `start`, `end`, `ramp` | whole clip | Seconds for rest interval and lowering/raising ramps. |

- Works only while grounded: `"ground": [[1,2]]` lowers over the ramp from 1 s, raises by 2 s, and leaves pose outside unchanged. `ground:false` disallows settle and flattening; missing ground lets settle declare contact. Declare intervals explicitly for aquatic/airborne motions meeting ground.
- Settling moves the body after tracks/springs, before scene [holds](holds.md); author legs, spine and roll separately.
- Starts already down at clip start and stays down if ending at clip end; looping clips need both or neither, not a mismatched seam.
- Mask fade carries no weight. Pose flippers/limbs if their roots sink. Only flat y=0 ground is supported; no wrapping over rocks or edges.

## Read the result

Clip `pads` row: `pressed` (1 = full depth) and peak time, `touches` share of keys with pad grounded, `stillUnder` residual depth and time. Raise the body or adjust physically appropriate depth. `settled` contains movement and `tiltDeg`; `offTheGround` means the op never intersects grounded time.

Overlapping pads are evaluated together; shared skin lifts once. Ground intervals ([motion controls](motion-controls.md)) govern pad activity. Export has partial-skin morph targets `pad_NAME_1` onwards, not runtime simulation.
