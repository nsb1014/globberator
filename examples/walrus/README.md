# Hauled-out walrus

Neutral-clay likeness of an adult walrus from a side photograph of the animal prone on wet sand. The body is a metaball barrel with the belly on the ground, a blunt nostril snout, paired tusks, small side-set eyes, broad foreflippers, and short hind paddles. Width was not in the photo, so the cross-section is an estimate: a little wider than it is deep.

![Side](side.png)

![Front](front.png)

The reference is `reference.webp`. Tusks are shorter and straighter than in that photo so the whole cone sits outside the muzzle. A longer curved tusk buried in the head swung out into a strand when the neck moved. Whisker fibers were left off for the same reason: the stock fan stretched once a nearby bone moved. The snout stands in for the mystacial pad. Hind flippers are short trailing fins. A webbed hind foot with a large ankle hinge threw the blade up during the walk. Neck rings are the metaball skin, not sculpted wrinkles.

## Clips

`walrus.glb` and `walrus.blend` were exported from `recipe.json` with the accepted review in `review.json`. Open the GLB in an empty scene and play:

| Clip | What it is |
| --- | --- |
| `idle` | Hauled-out rest on the belly |
| `walk`, `run` | Low foreflipper haul. The run is the faster supported gait, not a real gallop |
| `swim`, `swim_turn` | Paddling. Foreflippers stroke and the short hind fins follow |
| `suction_feed` | Mouth pulse for suction feeding. The head does not drop to the bottom |
| `roar` | Head lifts and the mouth opens, a hauled-out bellow |
| `bite`, `scan`, `startle`, `hop`, `landing`, `walk_halt`, `peck` | Other clips the rig can play |

`walk.mp4` and `swim.mp4` are short side previews of those two clips.

Rebuild from this directory's recipe with Blender 4.3.2:

```sh
blender -b --python-exit-code 1 -P ../../pf.py -- build recipe.json \
  --review review.json --out out --formats glb,blend
```
