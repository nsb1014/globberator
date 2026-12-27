# Move parts out of each other

`motion clear` turns a few joints of a clip a little, for a while, so that parts which go into each other no longer
do. It writes a copy of the recipe with the change in it. Your recipe and the clip itself stay as they were.

```sh
globberator motion clear RECIPE --clip walk --between mid,belly --out DIR
globberator try RECIPE DIR/ops.json --clip walk --compare      # look at the whole clip, before and after
globberator apply RECIPE DIR/ops.json                          # keep it
```

Name the pair with `--between A,B`, as in [touch](touch.md). Without it, every two parts that the clip brings into
each other are cleared. Limbs are moved even if they overlap at rest. Other parts that do are only listed, under
`overlapAtRest`, since a clip is seldom the way to fix those.

It doesn't mend skin that folds in beside the join of two parts, but it won't call that clear. `seatTooDeep` lists
mounted parts that go deeper than `motion.touches` allows, `unmeasured` lists deep folds between parts that are one
skin, and `foldsDeeper` lists the ones the change itself made worse.

It takes a few seconds, or up to about half a minute when there isn't enough room.

## Use it last

It is for a pose that is nearly right. Look with [`motion touch`](touch.md) first:

- If the bones cross, or a limb is in the wrong place, change the clip.
- If two parts should touch, say so in [`motion.touches`](touch.md#say-what-is-meant). Touches you ask for are kept.
- If soft skin should give way, make it [soft](soft.md). What it can't give is left for the joints.
- If the skin should fold there in this one clip, use [`motion mend`](mend.md) for the rest.

## What it keeps

- The range of each [glide](glides.md), which it uses like any other joint. A limb whose foot stays turns its other joints to bring
  it back. If that turns one past its limit, one that `--keep` names, or one further than you set by name or with `--most`, it isn't
  `cleared`, and `broken` says which.
- Joint limits: `articulation` and `bendLimits`. A joint without either is reported as `none is declared`. If it bends
  one way at rest, it only bends that way.
- Planted feet and [holds](holds.md#hold-onto-skin). The rest of the limb moves around them.
- The ground, and every other pair of parts: none may go deeper than it did.
- What [`motion.touches`](touch.md#say-what-is-meant) and holds on skin ask of any parts, not only those you named: what
  rests or presses goes on touching, and what must stay clear keeps its gap.
- The first and last pose of a clip that doesn't loop, and the seam of one that does.
- The root, the trunk, and bones that a [link](links.md) places.

Bones keep their length. The pose changes only near the overlap: from `--ease` seconds before the first of it to as
long after the last. That can be outside `--from` and `--to`, and all of the above is kept there too.

At the end the changed recipe is read back and posed afresh, with its shapes, links and holds, and measured at each
key, between them, and where each touch or hold starts and ends. `cleared` is said of that, and not of what was tried on the way.

## Say what may move

| Option | What it does |
| --- | --- |
| `--joints a,b` | Only these may turn. It is also how to let the trunk or a part such as a belly turn. |
| `--joints a.x=10*3` | This one only about its x axis, 10 degrees at most, and three times as unwillingly. |
| `--joints a.glide=0.05` | The root of a limb that [glides](glides.md) may go this much further, in recipe units. |
| `--keep a,b` | These may not turn. |
| `--most DEG` | The most each joint may turn. 25 if left out. |
| `--gap U` | Leave this much room, in recipe units. |
| `--ease S` | Start this long before the overlap and end this long after. 0.3 if left out. |
| `--ends free` | The first and last pose of a clip may change. |
| `--from S --to S` | Clear only this part of the clip. |

It works on the full skin. The smaller detail levels are a little off from it, so for a very close pass add `--gap` and
check the GLB with `motion touch GAME.glb --lod all`.

## Read the report

| Key | What it says |
| --- | --- |
| `cleared` | Every pair is clear, and nothing else got worse. |
| `pairs` | How deep each pair was `before` and is `after`, when, and for how long. |
| `joints` | How far each joint `turns`, of how far it `mayTurn`, and how much speed that adds. For a glide, `goesM` of `mayGoM`. |
| `leftOut` | Joints between the two that weren't used, and why. |
| `held` | How far each planted foot and hold moved, on the skin as it is drawn. |
| `madeWorse` | Other pairs that went deeper, lost their touch or came too close. |
| `broken` | A foot, hold, limit or the ground that didn't stay as it was, and by how much. |
| `apart`, `alreadyWrong` | Touches that weren't as `motion.touches` says before this either. It doesn't bring parts together. |
| `unmeasured`, `unmeasuredHolds` | What nobody can tell. `cleared` is then null at best. |
| `checked` | From when to when the changed recipe was measured, and at how many times. |
| `residual` | What is left when it can't be done: when, how much, and what `heldBackBy` stopped it. |

When it isn't cleared, `recipe.json` still has the best it found. Don't keep that without looking. `residual` says what to change: let a
joint turn further, move what the hand holds, give it more time, or change the shape.

## The change is a row you can edit

```json
"motion": {"corrections": [
  {"id": "walk-mid-belly", "clip": "walk", "amount": 1,
   "bones": {"mid_1_L": [[0, 0, 0, 0], [0.3, 0, 0, 2.3], [0.6, 0, 0, 0]]}}
]}
```

- Each key is a time in seconds and a turn in degrees about the parent bone's x, y and z. It is added after the authored motion, tracks and ops.
- `glides` holds how much further a limb's root goes, `{"fore_0_L": [[0, 0, 0], [0.3, -0.02, 0.01], [0.6, 0, 0]]}`:
  a time, then along and across in recipe units. What would pass the glide's range is cut off.
- `amount` goes from 0, which turns it off, to 1. Delete the row to undo it.
- Run the same command again after you change the clip. A row with the same `id` is worked out afresh and not added to.
  If nothing needs clearing any more, `removed` names it and the candidate leaves it out.
- Rows are added in order, and two turns of one joint give another pose in another order. A new row goes last, and one
  that is worked out again moves there.
- A row is for one clip. A copy of the clip needs its own.
