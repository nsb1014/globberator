# See where parts touch

`motion touch` finds which parts of a creature touch or go into each other in a clip: when, how deep, where on
each, and what a turn of each joint between them would do. It changes nothing.

```sh
globberator motion touch RECIPE --clips walk                                  # from a recipe, without building it
globberator motion touch GAME.glb --lod all                                   # every clip at every detail level
globberator motion touch GAME.glb --between hand_L,body --clips rest --out DIR --video
```

Without `--between` it looks through every pair of parts for ones that overlap, and measures every pair that the
recipe says something of. Then name a pair to see when they meet, how near they come, and what moves them.

## Name the two sides

- A side is a part's `uid`: `body`, `hand_L`. Without `_L` or `_R`, a paired part is both.
- `bone:NAME` is the skin that a bone moves most. Use it for a piece of a part, such as `bone:hand_L,bone:thigh_L`.
- `+` joins several: `fore_L+paw_L,body`.
- The same name twice finds where a part folds into itself.
- A [row](rows.md) of pieces is one part, by the row's `uid`. Name one piece as `scutes_3_L`.

Things with `surface: separate` are measured with the creature, at each of its detail levels.

A GLB from another tool has no part names, so each bone's skin is a part. If it has several meshes, they must be
detail levels, named `NAME_LOD0`, `NAME_LOD1` and so on. Join any others first.

## Look at the skeleton first

`--out DIR` draws the worst moment: the skeleton, the whole creature, the two parts just before, then, and after,
and the first part alone. `--video` adds the whole clip at its own speed, with the skeleton beside it.

- If the bones cross, or the limb is in the wrong place, the pose is wrong. Change the clip.
- If the bones are clear and only the skin overlaps, [`motion clear`](clear.md) can turn the joints just enough.
- If it is only a little, the pose can stay.

## Read the report

Lengths are in meters. Each row of `pairs` is one pair in one clip, the worst first:

| Key | What it says |
| --- | --- |
| `spans` | Each stretch of time that they touch, its deepest time and depth. |
| `worst.state` | `apart`, `touching` or `inside`. |
| `worst.depthM`, `gapM` | How far the deepest place is from the other's skin, or how far apart they are. Parts that are joined are always close beside the join, so `gapM` leaves that out. |
| `worst.wrong`, `byM` | How this differs from what was meant, and by how much. |
| `worst.places` | The place on each part: now, at rest, its triangle, and the bones that move it. |
| `worst.joints` | What one degree of each joint does here, and the degrees that would clear it alone. Joints that need more than 45 are left out. |
| `worst.shapes` | The shapes that are on there, and how far each moves the skin toward the other part. |
| `worst.estimate` | Why the depth is only an estimate, if it is. |
| `atRestM` | They overlap this far at rest. No clip can fix that: move a part, or say what is meant. |
| `worst.setInM` | How deep a part that is mounted on the other is set into it. Only a row of `motion.touches` can make it wrong. |
| `seatFold` | How much deeper skin goes in beside the join than at rest (`seatM`), when, and where. A little is normal where a joint bends. |

A look through everything also lists `seatFolds`, the deepest first: pairs that only fold in beside their join. They
aren't called wrong, but nor are they known to be fine, so look at the deep ones. For a mounted part, a row of
`motion.touches` holds the whole depth to its limit, seat and all. Parts that are one skin have no such limit at their
join. If the fold there is deep, it goes under `unmeasured`.

`asMeant` is `null` if nothing is wrong but something meant couldn't be measured. `unmeasured` lists it, and why.

Only parts that were built onto each other may overlap at rest: by a mount, or by
[`connect`](rig-controls.md#declare-how-each-connection-must-hold). Two parts that only came to overlap are `wrong`.
A GLB from before this was recorded says so under `mounts`: build it again.

`degrees` is a straight-line guess for that joint alone, without its limits. Turn part of the way, then measure again.

`lods[].coverage` says how many times were looked at: every key, the middle between every two, and events. For a named
pair it also looks closer wherever they are about to meet or part. `ranOut` means that it ran out of looks, so
narrow the time with `--from` and `--to`. It knows nothing about the time in between.

## Say what is meant

Without more, any overlap is `wrong`. Put the touches you want in the recipe:

```json
"motion": {"touches": [
  {"between": ["hand", "body"], "as": "rest", "clips": ["idle"]},
  {"between": ["fore_L", "body"], "as": "press", "depth": 0.03, "start": 0.4, "end": 1.2, "clips": ["nap"]},
  {"between": ["tail", "hind"], "as": "clear", "gap": 0.02}
]}
```

| `as` | It is wrong when |
| --- | --- |
| `clear` | They come closer than `gap`, 0 if left out. |
| `rest` | They are apart, or one goes in. |
| `press` | They are apart, or one goes in deeper than `depth`. |

- Lengths are in recipe units, and times in seconds. Without `clips`, a row holds for all of them.
- The last row that fits a pair and time counts.
- A row for a part and what it is mounted on counts the depth it is set in, too.
- A [hold on skin](motion-ops.md#hold-onto-skin) already counts as `rest` while it is firm. One with a `gap` or a `point`, or in a clip
  with a `base`, is under `unmeasured`: `check` measures its grip. Add a row if the whole limb should touch.
- With a GLB, add `--recipe RECIPE` to read these.
- The rows don't move or press anything. They change what is reported, and what [`motion clear`](clear.md) may move.

## Measure an edit

```sh
globberator motion touch EDITED.glb --like DIR/touch.json --out DIR2
```

It measures the same pairs, clips and detail levels again. For each pair, `comparison` has:

| Key | What it says |
| --- | --- |
| `before` | The worst moment last time. `byM` is how far it was from what was meant. |
| `sameTime`, `changeM` | The same moment now, and how `byM` changed. Less than 0 is better. |
| `worstNow`, `worstChangeM` | The worst moment now, which can be at another time. |
| `intentChanged`, `coverageChanged` | The recipe asks for something else, or other times were looked at, so the numbers can't be compared as they are. |
| `samePlacesApartM` | How far apart the same two places are now. If the mesh has changed, `samePlaces` says that they are stale. |

## Limits

- **`--seat M`** sets how far along the skin from a join the seat goes. By default it is as wide as the join.
- **`--tolerance M`** sets what counts as touching. By default it is a thousandth of the creature's height.
- A web or fin with one side has no inside. The report gives the shorter way out and says that it is an estimate.
- A wing or fin that is only a few triangles thick can seem to fold into itself where it bends. Look at the picture.
- A recipe is measured on its clay, which is finer and slower than the game mesh. Use `--clips` or a larger
  `--voxel` for a quick look, and the GLB for the last one.
