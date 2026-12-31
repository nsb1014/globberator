# Project reference outputs

A local comparison against an approved output, not a [calibrated lock](reference-compare.md). CLI project precedence is `--project DIR`, `GLOBBERATOR_PROJECT`, then the current directory. MCP scope is set at launch by these same choices and cannot be enlarged by calls. External files need a read-only `--read-root`; outputs stay in the project. An unconfigured home or root allows discovery only. The first keep, reference list or preset list initializes empty `.globberator/references/`, `.globberator/presets/` and a local Git ignore file.

## Establish a standard

After an approved [delivery](keep.md#deliver), run `globberator reference promote NAME --dir DIR`. It copies locally, refuses changed files or failed versions, and activates the snapshot. Use a fresh name for each revision. `--project` selects the project. No upload.

## Review new work

`reference list` lists standards. `reference use NAME` selects one; `reference use none` disables it. Keep freezes the active choice or explicit `--standard NAME`; only an explicit request draws it.

`files.standard` shows approved LOD0 on the left and new LOD0 on the right, separately framed (sizes in the sidecar). `standard_clip_*.png` shows common clips at matching moments. This cannot fail a version.

`preset derive` from `.globberator/references/NAME/recipe.json`; see [preset list](presets.md) and [optimize](optimize.md).
