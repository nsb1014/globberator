# Check a GLB without its recipe

`check --glb` runs all file-only checks without changing the file.

```sh
globberator check --glb creature.glb
globberator check --glb creature.glb --clips idle,walk --out checks
```

`--clips` names required clips; `--out` saves `NAME.check.json`.

## Read the result

- `pass`, `gates`: structure, loop endpoints (not smooth playback), planted feet, floor contact, loose pieces.
- `findings`: advisory; do not fail. `skipped`: checks requiring a recipe (e.g. part clipping, ROM sweeps).
- `jointLimitContract`: exported local rotation, translation, scale vs frozen ranges at keys, midpoints and held endpoints. Malformed contracts or out-of-range motion fail; absent contract is `unmeasured`/skipped. Native surface coverage may be `partial` (clip rows).
- `undeclaredClips`, `partlyDeclaredClips`, `unplayedClips`: clips not fully judged.

Invalid glTF fails; other checks are `skipped` until `validation` errors are fixed. Shared checks on native exports agree with recipe `check` given the recipe's expected clips via `--clips`.

## What counts as a failure

Physical gates enforce declared loop, ground and clay-size intent. Unknown intent (including old exports lacking clay size) gives advisory `findings`, not failures. Partial declarations enforce only the declared half. Native hand-made clips without ground intent are `groundAssumed`; measurements remain in gate detail without failure. Units: metres; morphs use the file's weights.

## What is refused

Refused with re-export guidance:

- Compression, quantized positions, or required shape-changing extensions.
- External data; >4 bone weights/vertex.
- Points, lines, triangle strips or GPU instancing.

Morphs play. Unplayable clips (e.g. nonexistent animated targets) have reasons in `unplayedClips`; requiring one via `--clips` fails.
