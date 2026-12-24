# Put right the skin that a pose spoils

A joint that bends far loses volume and pinches its skin. Two parts that press together cut into each other.
`motion mend` works out where the skin should lie, and writes it as a [shape](shapes.md) that you can edit.
Your recipe stays as it was.

```sh
globberator motion mend RECIPE --clip fold --bone hind_1_L --out DIR      # a joint that bends
globberator motion mend RECIPE --clip press --between fin_L,body --out DIR   # two parts that press
globberator try RECIPE DIR/ops.json --clip fold --compare                 # look at the whole clip
globberator apply RECIPE DIR/ops.json                                     # keep it
```

It takes about 2 to 25 seconds, and up to a minute for a limb that lies far into the body.

## Ask first if it is the right tool

| What is wrong | Use |
| --- | --- |
| The pose itself: a limb in the wrong place, or a joint past its limit | Change the clip, or [`motion clear`](clear.md) |
| The skin is pinched at small bends already | Wider [weights](rig-controls.md), or move the joint to the middle of the limb |
| A soft belly that any limb may press, in any clip | [`soft`](soft.md) |
| One joint that spoils its skin when it bends far | `motion mend --bone` |
| A shoulder or hip that loses its roundness when the limb hangs or swings | `motion mend --bone`, with `--form` |
| One clip in which two parts press together | `motion mend --between` |

If the joint is past its limit, the report says so under `first`. A shape would only hide that.

## A joint, or two parts

- **`--bone`** looks at the furthest bend of that joint in the clip. The shape has a `follow`, so it comes on with the same
  bend in every clip, at any speed. Both sides get it if the other joint is a mirror image. It is worked out with this
  joint bent and the others at rest, and then checked on both sides and in every clip. Where it would do harm it is
  kept away: see [`plays`](#read-the-result). Bends count from the rest pose:
  a creature that stands with its knees bent wears part of the shape as it stands.
- **`--between`** looks at every key at which the two go into each other, and half way between keys. What is set into the skin as
  built stays, and only what goes deeper is put right. The same bend may meet nothing in another
  clip, so the shape gets a track in this clip only, which eases in for a quarter of a second before
  they meet and out after. Run it again if the clip changes.

## Keep the form of a shoulder or hip

A limb that is [built clear of the body](rig-workflow.md#build-it-in-a-clear-pose) has to come down in the clip, and its shoulder goes
flat. The clay knows better: turn the limb's own shapes with its bone, blend them again, and there is the shoulder as it would
have been built in that pose. The skin is laid on that, sliding over it, and what each place had to move is the shape.

```sh
globberator motion mend RECIPE --clip hang --bone arm_0_L --form --out DIR
```

- `--bone` does this by itself where it can't put all of the skin right through the whole bend. `--form` asks for it at once.
- `offClay` is how far what shows is off that clay, before and after, at the bend in `deg`. It is the same skin both times.
  `turnedAway` is the share of it that faces into the crease afterwards, which may not be more than 0.1.
  `unevenDeg` is how lumpy the skin is, before and after: how many degrees a point faces another way than the skin round it, by its most uneven tenth.
- `leaves` is the share of the skin that lies in the crease, inside other skin, or where limb and body are one. It is left to the bones.
  A large share means that the limb is far into the body in that pose: turn it less, or make it thinner there.
- Get the mount, the radii and the blend right first. If one of them changes later, run this again.
- It works at the root and the joints of `chain` limbs. It can't at a joint in the trunk, whose shapes run through it, or
  where the skin round the joint is on more than one surface, and says so. Parts with a surface of their own elsewhere don't matter.
- A limb in [`rig.glides`](glides.md) stays where its glide put it. The shape for its own joint doesn't move its root.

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

  | | Sound | |
  | --- | --- | --- |
  | `pressedTo` | above 0.5 | the share of its area that the most pressed skin keeps |
  | `pulledTo` | below 1.7 | how many times as long the most pulled skin is |
  | `intoM` | 0 | how deep it goes into the other skin, in metres. With `--form` it leaves out the worst hundredth and the skin that is held |
  | `deepestM` | 0 | how deep the worst single point goes, held or not. Whether parts go into each other is for `motion touch` to say |
  | `turnedOver` | 0 | the share of the skin that has folded over |
  | `volume` | 0.9 to 1.08 | what is left of the volume round the joint |

- **`plays`**: on both sides and in every clip, on this side only, or in this clip only. `narrowed` says which clip or side it
  was kept from, and what went wrong there. `otherSide` says that the two joints aren't alike: run it again for the other one.
- **`checked`**: the clips whose skin it changes, and at how many times each was measured. That includes the time a soft dent takes to fill
  again. A clip with more than 160 has them spread out, with `of` for all there are, so something short between two of them can be missed.
  `not` lists the clips that `motion.include` leaves out. Those, and any that you add or change later, aren't checked. Run `motion touch` on
  them, and on the file you export.
- **`foldsDeeper`**: skin beside a join folds further. Look there in the pictures.
- **`formToo`**: the skin is sound, but not as round as it was built. `--form` makes the other choice.
- **`holdsTo`**: past this bend the shape no longer grows. `pastIt` shows the furthest bend, before and after.
- **`stopped`**: the first bend that no shape was found for. `because` says what was wrong with the best one, and `before`, `after` and `offClay` give its numbers.
  It speaks of that shape only. One drawn by hand may still do it.
  In a pose that is held, the joint may never be bent less than that. Then `clip` is how far it is bent, and all is measured there.
- **`heldBack`**: some of the skin lies against other skin, or would be pushed into it, and was left alone.
- **`stillInto`**: what is left for the motion.
- **`flattened`**: the weights all but flatten some skin, so a shape has little hold on it. Fix the weights.
- **`offM`** is how far the shape is from what was worked out, `betweenM` how far off it is between two shapes, and
  `elsewhereM` how far any other skin moves.

`fits` is false when no compact shape comes near what is needed, or it does harm: nothing may be pinched, pulled, turned over or pushed into
other skin more than before, between any two parts and at any time it plays. Then nothing is written. `worseAt` or `because` says why, and `next` what to try.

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
