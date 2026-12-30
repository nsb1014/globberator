# Put right the skin that a pose spoils

Generate editable corrective [shapes](shapes.md) for volume loss, pinching or intersecting skin while preserving authored joint transforms. Unlike [clear](clear.md), `motion mend` does not repair the pose or change resting anatomy. The input recipe stays unchanged.

```sh
globberator motion mend RECIPE --clip fold --bone hind_1_L --out DIR      # a joint that bends
globberator motion mend RECIPE --clip press --between fin_L,body --out DIR   # two parts that press
globberator try RECIPE DIR/ops.json --clip fold --compare                 # look at the whole clip
globberator apply RECIPE DIR/ops.json                                     # keep it
```

## Ask first if it is the right tool

| What is wrong | Use |
| --- | --- |
| The pose itself: a limb in the wrong place, or a joint past its limit | Change the clip, or [`motion clear`](clear.md) |
| Skin pinches at small bends | Inspect [weights](rig-controls.md), pivot placement and rest geometry; fix the actual cause |
| A soft belly that any limb may press, in any clip | [`soft`](soft.md) |
| One joint whose bend or twist spoils skin | `motion mend --bone` |
| A limb that gets thinner or loses its form as a joint bends | `motion mend --bone`, with `--form` |
| One clip in which two parts press together | `motion mend --between` |

If the joint is past its limit, the report says so under `first`. A shape would only hide that.

## A joint, or two parts

- **`--bone`** fits the furthest bend with other joints at rest; adds a `follow` shape for that bend in all clips, mirrored if possible. It checks other clips/sides and restricts use where harmful (`plays`). Angle is rest-relative, even for bent standing poses.
- **`--between`** measures overlapping keys and midpoints, preserving built seat depth. A clip-specific shape track eases in and out by 0.25 s around contact; regenerate after motion changes.

## Keep the form of a shoulder or hip

For a flattened shoulder or hip in an otherwise correct pose, try this before hand-authoring visible muscle definition. It aims to reconstruct the clay contour at that bend and slide the existing skin over it, rather than moving the joint or widening the resting body.

```sh
globberator motion mend RECIPE --clip hang --bone arm_0_L --form --out DIR
```

- `--bone` may fall back to this reconstruction; `--form` requests it directly.
- `offClay` measures the same visible skin against reconstructed clay at `deg`; `turnedAway` is the share facing into the crease (maximum 0.1); `unevenDeg` measures the worst tenth of local normal variation.
- `leaves` is the share in creases, inside other skin or fused joins, left to bones. A large value can indicate an infeasible pose.
- Set anatomical mount, radii and blend before fitting; regenerate if these change. Supports root/joints of `chain` limbs, not trunk joints or multi-surface skin around the joint. Unrelated separate surfaces are fine. Glided roots retain placement.

## Options

| Option | What it does |
| --- | --- |
| `--form` | Only give what shows the form it was built with. |
| `--from S`, `--to S` | Look at this part of the clip only. |
| `--shapes N` | At most this many shapes, 1 to 6. 3 if left out. |
| `--id NAME` | What to call them. `mend_` and the bone or parts if left out. |
| `--voxel V` | Clay size to work on. |

## Read the result

- **`before`** and **`after`** are the worst time, read from the changed recipe after it is built again:

  | Metric | Healthy reference (not a guarantee) | Meaning |
  | --- | --- | --- |
  | `pressedTo` | above 0.5 | the share of its area that the most pressed skin keeps |
  | `pulledTo` | below 1.7 | how many times as long the most pulled skin is |
  | `intoM` | 0 | how deep it goes into the other skin, in metres. With `--form` it leaves out the worst hundredth and the skin that is held |
  | `deepestM` | 0 | how deep the worst single point goes, held or not. Whether parts go into each other is for `motion touch` to say |
  | `turnedOver` | 0 | the share of the skin that has folded over |
  | `volume` | 0.9 to 1.08 | what is left of the volume round the joint |

- `plays`, `narrowed`, `otherSide`: where the shape can run, why use was restricted, and whether a separate fit is needed on the other side.
- `checked`: clips and sample counts including soft recovery. Over 160 samples are spread out (`of` is total); brief faults may be missed. `not` lists clips excluded by `motion.include`. New/changed clips and actual export LODs are not tested.
- `foldsDeeper`: worsened join folds; `formToo`: sound skin but flattened contour (`--form` may help).
- `holdsTo`, `pastIt`: saturation bend and maximum bend before/after. `stopped`, `because`, `before`, `after`, `offClay`: first bend without acceptable fit and its metrics. A hand-authored shape can still work; for a persistently held bend, `clip` is the angle measured.
- `heldBack`: skin left untouched to protect contact; `stillInto`: remaining overlap for motion repair; `flattened`: weights leave too little influence (fix weights).
- `offM`, `betweenM`, `elsewhereM`: fit error, error between shapes, unintended movement elsewhere.

If `fits` is false, no compact acceptable shape was found and nothing is written. `worseAt` or `because` identifies rejection, `next` suggests alternatives. The fit rejects measured new pinching, stretching, folding or penetration; sampled success does not certify all skin.

## Edit it

```json
"shapes": {"mend_hind_1_1": {"mend": {"clip": "fold", "bone": "hind_1_L"}, "pair": true, "follow": {"bones": ["hind_1"], "by": [42, -1, -8]},
  "moves": {"reach": 0.054, "at": [[0.17, 0.46, -0.41, 0.004, 0.01, 0.012]]}}}
```

`mend` says what it was made for. The same command again replaces it, with any edits you made. Take `mend` out to keep it as your own.
A shape without it, or one made for another clip or joint, is never replaced: use `--id` for a second one.

It is a normal shape. [Move, add or remove places](shapes.md#place-by-place), change `by` or the track, or delete it.

## Limits

- It is a good shape for skin and not an anatomy. It draws no kneecap, tendon or fold. Add those with `ops` in a shape of your own.
- It counts what the clip's other shapes do, and adds to them.
- Skin that a recipe [protects](sculpting.md), and skin that an eye, a claw or a plate sits on, isn't moved.
- Only clay moves. Where a limb is folded so far that its two sides have no room, it is likely to find no shape.
- With `--between`, round a limb's own root little can move, since both parts are one skin there.
  It can leave a small pit where the limb leaves the body. Look at the picture, and take out the places there if it shows.
