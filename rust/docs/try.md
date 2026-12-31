# Try an edit

`globberator try RECIPE.json OPS.json --views side,head --compare` draws a recipe without changing the source or running checks. `globberator help try` gives options.

By default it draws one version. Comparison costs a second build and drawing. Compared rows share one camera per view and match clip fractions. Side, front, three-quarter, top, rear and low-side strips fit all displayed poses, including translation and caption room. Close-ups keep tight rest framing. Changed clip length is noted.

Views: `side,front,three_quarter,top,rear,head,paw,paw_side,low_side`, `part:UID` and `joint:BONE`. Default four frames (six for paths). One-shots show the first through last pose; loops omit the duplicate seam. Try and render stills or complete sheets are limited to 50,331,648 pixels including header. A single 8000 × 6000 still fits. Reduce size, views or frames if needed. Video limit is per frame.

Default coarse clay is twice recipe voxel size and is labeled; small forms may vanish. If an independent surface is empty, default coarse try retries once at normal size. `normalRetry` names the surface, coarse base and finest voxel sizes. Both comparison versions use the same size. Watch skips a redundant normal-size redraw. Explicit `--voxel`, `--fine` or build never retry. Normal-size failure says the sampled size (adjust clay.detail, voxel size or shapes).

`changedPixels` measures difference per view (zero means invisible there). Numbered `tries/0001` and so on, beside recipe or under `--out`, store recipe.json, sheet.png and try.json. Branch from the saved recipe.

## A whole clip in one picture

`globberator try RECIPE.json --clip trot --paths leg,head --views side,front` draws one picture per view of up to six limbs, parts or bones (unsuffixed pairs include both). A limb follows its ground contact, anything else its far end. These are bone-carried points, not skin. Offset markers `:top`, `:side`, `:front` show turns across a twist axis. `--hold-still chest` makes paths relative to that bone.

First pose is solid, later poses ghosts; large dots are numbered poses. Small dots are 1/30 second apart (wider gaps mean faster). Compared old paths are white; changedPixels excludes paths. `paths` and `pathsBefore` give xyz range, path length and fastest time. In-place planted foot motion is a flat backward line with evenly spaced dots.

## Compare timing

With comparison, default samples match clip fractions. `--clock` matches seconds instead. Shorter actions hold the last pose; shorter loops repeat. Works with or without paths. `clipSeconds` reports both lengths.

## Repeated calls from a source checkout

Call the compiled binary directly ([start](start.md)). Recipe edits need no Cargo or Python.

## Watch

One JSON line per drawing on save; compare draws the previous version. Normal clay replaces coarse about a second after saving stops. Motion-only changes reuse built geometry; other edits rebuild. Invalid JSON or build errors are reported and watch waits for the next save. Stop with Ctrl-C. Not available via MCP. Small creatures draw in 0.1–0.4 seconds; fine or dense clay takes longer. The creature stays in memory.

## What it skips

No gates, flags, joint sweeps, textures or detail levels. Pictures from `try` show clay without baked color. To see baked color, render a saved export with `render --glb FILE --out DIR`; run `build` first if the export needs updating. [Keep](keep.md).
