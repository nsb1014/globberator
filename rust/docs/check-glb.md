# Check a GLB without its recipe

`globberator check --glb creature.glb --clips idle,walk --out checks`: all file-only checks, no edit; required clips, optional `NAME.check.json`. See `globberator help check`.

## Read the result

`pass/gates`: structure, loop endpoints, planted feet/floor, loose pieces. `findings` advisory; `skipped` needs recipe (part clipping, ROM). Invalid glTF fails; other checks await `validation` fixes. Shared native checks match recipe check with same required clips.

`jointLimitContract`: local rotation/translation/scale vs frozen ranges at keys/midpoints/held endpoints; malformed/out-of-range fails, absent unmeasured/skipped; native surface coverage may be partial. `undeclaredClips/partlyDeclaredClips/unplayedClips`: not fully judged.

## What counts as a failure

Enforce declared loop/ground/clay size only; unknown intent advisory (old exports too); partial declaration enforces declared half. Native `groundAssumed` measurements don't fail. Metres; file morph weights.

## What is refused

Compression, quantized positions, required shape-changing extensions, external data, >4 weights/vertex, points/lines/strips/instancing (re-export guidance). Morphs play; unplayable clips (e.g. absent animated mesh targets) with reasons fail if required.
