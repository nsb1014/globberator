# Try an edit

`try` draws an edit in seconds and runs no checks. Use it while
you shape or animate, then record a candidate or run `check` once you want to
keep the result.

```sh
pf rust try RECIPE.json OPS.json --views side,head      # draw an edit
pf rust try RECIPE.json OPS.json --compare              # with the version before it above
pf rust try RECIPE.json OPS.json --clip trot            # frames of one clip
pf rust try NEW.json --against OLD.json --views part:ear # any two recipes
pf rust try RECIPE.json --watch --clip trot             # redraw on every save
```

- **One version by default.** Add `--compare` when the change is hard to judge
  alone. It costs a second build and drawing.
- **Same camera.** Compared rows share one camera per view and the same fractions
  of the clip. Whole-body views are framed to fit both versions. A note says when
  the clip's length changed.
- **Last pose.** Frames of a one-shot action run from its first pose to its last.
  A loop ends where it starts, so its last frame is left out.
- **Coarse clay first.** Clay is drawn at twice the recipe's voxel size and the
  sheet says so. Coarse clay loses toes and other small forms. Use `--fine`, or
  `--voxel V`, for close work.
- **`changedPixels`** is the share of each compared view that differs. Zero means the edit
  is not visible there.
- **Numbered saves.** Each try keeps its `recipe.json`, `sheet.png` and `try.json`
  in `tries/0001`, `0002` and so on beside the recipe, or in `--out DIR`. The source recipe
  is never changed. To branch, pass a saved `recipe.json` to the next `try`.

## Watch

`--watch` stays open and prints one line of JSON per drawing. With `--compare`,
each save is drawn under the one before it. About a second after you stop saving,
the coarse sheet is replaced with normal clay.

An edit under `motion` reuses the creature that is already built. Any other
change rebuilds it. A save that is not valid JSON, or cannot be built, prints an
`error` line and waits for the next save. Stop it with Ctrl-C. It is not offered
over MCP.

Times on the Beagle, on a 4-core Linux container:

| Edit | Edited version only | With `--compare` |
| --- | ---: | ---: |
| Shape edit, coarse, two views | 1.1 s | 1.9 s |
| Motion edit, coarse, 4 frames, two views | 1.4 s | 1.7 s |
| Motion edit in `--watch`, normal clay | | 0.23 s |

The first two rows start a new process per edit. An MCP call also rebuilds
the creature each time. These two ran while other work shared the machine. Only
`--watch` keeps the creature in memory.

## What it skips

No gates, flags, joint-range sweep, textures or detail levels run, and `try`
draws the recipe, not the exported GLB. A good-looking try has not passed anything.
