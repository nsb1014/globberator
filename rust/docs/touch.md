# See where parts touch

Measure unintended clipping, deliberate contact and joint folds in a recipe or actual exported GLB. `motion touch` is read-only; it reports depths, times, skin locations and local joint-turn estimates.

```sh
globberator motion touch RECIPE --clips walk                                  # from a recipe, without building it
globberator motion touch GAME.glb --lod all                                   # every clip at every detail level
globberator motion touch GAME.glb --between hand_L,body --clips rest --out DIR --video
```

Without `--between`, it scans overlapping pairs and pairs with declared contact intent. Name a pair for more detailed sampling.

## Name the two sides

Use `globberator motion touch INPUT --list` for the full JSON list of exact
part names, groups (including row members), `bone:NAME` names and mirrored
aliases. Add `--lod N|all` for a GLB or `--recipe RECIPE` to restore row
names if needed. Listing reads the rest skin (assembling clay for a recipe),
but does not bake clips or measure contact. Use the returned names in
`--between`; don't combine listing with measurement or output options.

- A side is a part's `uid`: `body`, `hand_L`. Without `_L` or `_R`, a paired part is both.
- `bone:NAME` is the skin that a bone moves most. Use it for a piece of a part, such as `bone:hand_L,bone:thigh_L`.
- `+` joins several: `fore_L+paw_L,body`.
- The same name twice finds where a part folds into itself.
- To measure multiple pairs, repeat the option: `--between hand_L,body --between hand_R,body`.
- A [row](rows.md) of pieces is one part, by the row's `uid`. Name one piece as `scutes_3_L`.

Separate surfaces are included at each LOD. Foreign GLBs without part names use bone-owned skin; multiple meshes must be LODs named `NAME_LOD0`, `NAME_LOD1`, etc. Join other meshes first.

## Look at the skeleton first

`--out DIR` shows skeleton, whole creature and paired regions around the worst time, plus the first part alone. `--video` adds normal-speed playback beside the skeleton.

If pose is wrong, edit motion or use [bounded joint repair](clear.md) for small adjustments. If pose is right but skin needs compression or a corrective shape, use [soft](soft.md) or [mend](mend.md). Deep folds near joins are not necessarily intended.

## Read the report

Lengths are in meters. Each row of `pairs` is one pair in one clip and detail level.
Named pairs keep the worst violation first. In a broad scan, `reviewPriority` puts
observed new or deepened overlaps (`worsenedByM`, greater than the tolerance)
and authored violations (actual `byM`) first, then existing overlap and as-meant
contact. Uncertain depths go into a separate `estimates` array, with the reason
in each row's `worst.estimate`. Named-pair reports retain their original `pairs`
format, including any estimate. The original measurements, worst moments, coverage
and `asMeant` verdict stay intact.
A broad scan prints the first 12 measured pairs in full and `reviewCounts` for
all priorities and estimates. Use `--out DIR` for every measured row, estimate
and unmeasured finding in `DIR/touch.json`; `--like` reads that complete report.
Named pairs and receipt-selected pairs still print every row.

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

`seatFolds` ranks overlaps confined to joins; deep folds of fused skin go under `unmeasured`. For a mounted part, declared contact limits include the full seat depth. Rest overlap is allowed only at mounts or [connections](rig-controls.md#declare-how-each-connection-must-hold); older GLBs lacking mount metadata need rebuilding.

`asMeant` is null when nothing measured is wrong but intent remains unmeasured. Joint `degrees` is a linear estimate for one joint, ignoring limits, not a repair.

`lods[].coverage` includes keys, midpoints and events, with adaptive samples near contact transitions for named pairs. `ranOut` means narrow `--from`/`--to`; no continuous guarantee between samples.

For a broad native-GLB scan, deep overlaps of disconnected pieces wholly on
one joint with no morphs may reuse three agreeing real samples across the clip
(`rigidSamples` and `coverage.rigidPairs`); their sampled depths agree within
0.00001 m. Clear, uncertain, shared/seat, authored and named pairs still use
full sampling. The span describes constant relative geometry, not an exact
measurement at every time; name the pair for full sampling.

## Say what is meant

Without more, any overlap is `wrong` in motion touch. Ordinary recipe
[`check`](check.md) instead reviews newly buried skin, at exported LOD0 keys
and lower levels' LOD0 peak times; it respects the same applicable contact
depth and firm skin holds, but does not test missing contact or clearance.
Put the touches you want in the recipe:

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

- Depth and gap are in recipe units, times in seconds. Last matching row wins; omitted `clips` means all clips. Mounted pairs include seat depth.
- A [hold on skin](holds.md#hold-onto-skin) already counts as `rest` while it is firm. One with a `gap` or a `point`, or in a clip
  with a `base`, is under `unmeasured`: `check` measures its grip. Add a row if the whole limb should touch.
- With a GLB, add `--recipe RECIPE` to read these.
- The rows don't move or press anything. They change what is reported, and what [`motion clear`](clear.md) may move.

## Measure an edit

```sh
globberator motion touch EDITED.glb --like DIR/touch.json --out DIR2
```

It measures the same pairs, including those in a broad report's `estimates`,
clips and detail levels again. For each pair, `comparison` has:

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
- A web or fin with one side has no inside. The report gives the shorter way out and says that it is an estimate. Broad scans of detailed creatures can take minutes; naming the pair is often much faster.
- A wing or fin that is only a few triangles thick can seem to fold into itself where it bends. Look at the picture.
- A recipe is measured on its clay, which is finer and slower than the game mesh. Use `--clips` or a larger
  `--voxel` for a quick look, and the GLB for the last one.
