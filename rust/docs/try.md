# Try an edit

`try` draws an edit under the version before it and runs no checks. Use it while
you shape or animate, then record a candidate or run `check` once you want to
keep the result.

```sh
pf rust try RECIPE.json OPS.json --views side,head      # an edit, before and after
pf rust try RECIPE.json OPS.json --clip trot            # the same frames of one clip
pf rust try NEW.json --against OLD.json --views part:ear # any two recipes
pf rust try RECIPE.json --watch --clip trot             # redraw on every save
```

- **Same camera.** Both rows share one camera per view and the same moments of
  the clip. Whole-body views are framed to fit both versions.
- **Coarse clay first.** Clay is drawn at twice the recipe's voxel size and the
  sheet says so. Coarse clay loses toes and other small forms. Use `--fine`, or
  `--voxel V`, for close work.
- **`changedPixels`** is the share of each view that differs. Zero means the edit
  is not visible there.
- **Numbered saves.** Each try keeps its `recipe.json`, `sheet.png` and `try.json`
  in `tries/0001`, `0002` and so on beside the recipe, or in `--out DIR`. The source recipe
  is never changed. To branch, pass a saved `recipe.json` to the next `try`.

## Watch

`--watch` stays open and prints one line of JSON per drawing. Each save is
compared with the one before it. About a second after you stop saving, the coarse
sheet is replaced with normal clay.

An edit under `motion` reuses the creature that is already built. Any other
change rebuilds it. A save that is not valid JSON, or cannot be built, prints an
`error` line and waits for the next save. Stop it with Ctrl-C. It is not offered
over MCP.

Times on the Beagle, on a 4-core Linux container:

| Edit | Coarse | Normal clay |
| --- | ---: | ---: |
| Shape edit, before and after | 1.6 s | 4.9 s |
| Motion edit, 4 frames, one-shot | 1.1 s | |
| Motion edit in `--watch` | | 0.23 s |

## What it skips

No gates, flags, joint-range sweep, textures or detail levels run, and `try`
draws the recipe, not the exported GLB. A good-looking try has not passed anything.
