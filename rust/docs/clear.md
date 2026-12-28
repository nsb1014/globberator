# Move parts out of each other

Use `motion clear` for bounded pose adjustments that resolve unintended overlap without changing the rest mesh. It writes a candidate recipe and editable correction; the input stays unchanged.

```sh
globberator motion clear RECIPE --clip walk --between mid,belly --out DIR
globberator try RECIPE DIR/ops.json --clip walk --compare      # look at the whole clip, before and after
globberator apply RECIPE DIR/ops.json                          # keep it
```

Specify `--between A,B` with [touch selectors](touch.md), or repair all animated overlaps. Limb overlap at rest is also considered; other at-rest overlap is listed in `overlapAtRest`. `seatTooDeep` flags mounted pairs beyond declared depth, `unmeasured` flags deep fused joins, and `foldsDeeper` flags worsened join folds (not repaired).

## Use it last

This optional tool is local repair, not whole-body path planning. For a wrong pose, edit the motion. Declare [intent](touch.md#say-what-is-meant) for deliberate contact; use [soft](soft.md) for compression or [mend](mend.md) for skin corrections that preserve joint transforms.

## What it keeps

A successful repair preserves bone lengths, declared joint and [glide](glides.md) limits, planted feet, [holds](holds.md), ground clearance, and every other contact pair: no added penetration, lost intended touch or reduced required gap. Undeclared joint intent defaults to zero; declare motion with the joint contract (including `articulation` and `bendLimits` where appropriate). Root, trunk and linked bones stay fixed by default; `--joints` can allow eligible trunk joints. If keeping a foot planted would break another joint limit, `--keep` or movement bound, it isn't `cleared`, and `broken` says which. Nonloop endpoints and loop seam are protected by default.

Edits extend `--ease` seconds around overlap, even outside `--from`/`--to`. The candidate is posed again with shapes, links and holds; `cleared` uses sampled keys, midpoints and touch/hold boundaries on that result, not intermediate trials.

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

Repair uses full clay; actual LODs may differ. Use `--gap` for clearance and `motion touch GAME.glb --lod all` to measure the exported result.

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
