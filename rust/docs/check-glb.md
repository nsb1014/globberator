# Check a GLB without its recipe

`globberator check --glb creature.glb --clips idle,walk --out checks` runs all file-only checks without editing the GLB. It requires the named clips and saves `NAME.check.json` when `--out` is set. See `globberator help check`.

## Read the result

- `pass` and `gates` cover structure, loop endpoints, planted feet, floor contact and loose pieces. `findings` are advisory. `skipped` lists checks that need a recipe, such as part clipping and joint-range sweeps.
- Invalid glTF fails. Other checks wait until the `validation` errors are fixed. Shared checks on native GLBs agree with recipe checks when the required clips match.
- `jointLimitContract` compares local rotation, translation and scale against frozen ranges at keys, midpoints and held endpoints. Malformed contracts and out-of-range values fail. An absent contract is unmeasured and skipped. Native surface coverage may be partial.
- `undeclaredClips`, `partlyDeclaredClips` and `unplayedClips` identify clips not fully judged.

## What counts as a failure

Checks enforce declared loop, ground and clay-size intent only. Unknown intent, including on older exports, is advisory. A partial declaration enforces only the declared half. Native `groundAssumed` measurements do not fail. Units are metres. Morphs use the file's weights.

## What is refused

Compression, quantized positions, required shape-changing extensions, external data, more than four weights per vertex, points, lines, strips and instancing are refused with re-export guidance. Morphs play. Unplayable clips (for example, absent animated mesh targets) have reasons listed and fail if required.
