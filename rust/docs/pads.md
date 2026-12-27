# Rest a body on the ground

A pad is skin that carries weight. Where a clip presses it into the ground, it goes flat and the
skin beside it bulges out. Use pads for a crawling seal's belly, a sleeping dog's flank or a snake's underside.
For skin that the creature's own limbs press, use [soft skin](soft.md).

```json
"pads": {"belly": {"depth": 0.04}},
"motion": {"clips": {"nap": {"length": 4, "ground": true, "tracks": {},
  "ops": [{"op": "settle", "id": "down", "end": 4, "ramp": 0.8, "tilt": true}]}}}
```

## Choose the pad

| Key | Default | What it does |
| --- | --- | --- |
| `depth` | required | How far the skin can be pressed in, up to 0.4 of the thickness of the skin it covers. |
| `mask`, `frame`, `radius`, `protect` | the whole trunk | Which skin, as in [sculpting](sculpting.md). |
| `falloff` | six voxels, or twice the depth | How far the pad fades out. |
| `down` | `[0, -1, 0]` | The way the pad faces the ground, in the rest pose. `[1, 0, 0]` is a left flank. |
| `bulge` | 1 | How much of the flattened volume comes out beside it. 0 is none. |
| `count` | 4 | Separate stretches along the body, 1 to 16. More follow a crawl's wave better. |
| `pair` | false | Adds the mirrored side. |

One pad runs along one nearly straight stretch of body. Give a coiled snake several.

## Lower the body onto it

The skin flattens only where the clip takes it below the ground. You can key that, or let a
`settle` op in the clip's `ops` find the height:

| Key | Default | What it does |
| --- | --- | --- |
| `on` | every pad | The pad it rests on, or a list. |
| `press` | 0.5 | The share of the pad's depth that is pressed in. |
| `tilt` | false | `true` also pitches the body until its front and rear both rest. Leave it off when the front is held up. |
| `start`, `end`, `ramp` | the whole clip | When it rests. The ramp lowers the body at the start and raises it at the end, so it can lie down and get up. |

- **It works only while the clip is on the ground.** With `"ground": [[1, 2]]` the body comes down from 1 s on, over
  the op's `ramp`, is up again by 2 s, and is left exactly as posed outside. Start the time when it should begin to
  go down. A clip with `"ground": false` can't have a `settle` op.
  Without `ground`, the op itself says the clip is on the ground. An aquatic or airborne action that meets the ground should declare its ground intervals.
- **It moves the whole body,** after tracks and springs. Pose the legs and spine as they should be when lying.
- **Holds come after it.** A foot [held](holds.md) to the scene stays there while the body goes down.
- **It stays down at the clip's ends.** An op that begins with the clip starts at rest, and one that runs to the end
  has no ramp there. A clip that loops needs both or neither.
- **Skin where the pad fades out holds nothing up.** If the root of a flipper sinks in, pose the flipper.
- **It doesn't roll or bend the body.** Key those.
- **The ground is flat and at height 0.** A pad won't wrap over an edge or a rock.

## Read the result

Each clip in the report has a `pads` row:

- **`pressed`** and `time`: how far on the most flattened stretch was, and when. 1 is the whole depth.
- **`touches`**: the share of the clip's keys with the pad on the ground.
- **`stillUnder`**: how far skin is still below the ground, and when. Raise `depth`, or raise the body.

`settled` has how far each `settle` op moved the body, and `tiltDeg`. `offTheGround` means none of the op's time
is in the clip's `ground` times, so it did nothing.

Pads may overlap. They are worked out together, so skin that two share is lifted only once.

A clip's [`ground`](motion-controls.md) times decide when pads work. With `"ground": false`, nothing is
flattened. Pads are exported as morph targets, `pad_NAME_1` and on, and only store the skin they move.
