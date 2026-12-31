# Project reference outputs

Optional local visual comparison against approved delivery, not calibrated [reference locks](reference-compare.md).

CLI project precedence: `--project DIR`, `GLOBBERATOR_PROJECT`, cwd. MCP writable scope fixed at launch (`globberator mcp --project DIR`, launch variable or project cwd); tool path cannot enlarge it. External files require explicit read-only launch grant `--read-root DIR`; outputs within project. Unconfigured home/root permits discovery, not file tools. First `keep`, `reference list` or `preset list` creates `.globberator/references/`, `.globberator/presets/` and local Git ignore; standards initially empty.

## Establish a standard

Approved [delivery](keep.md): `globberator kept RECIPE --deliver DIR`.

```sh
globberator reference promote NAME --dir DIR
```

Copies delivery locally, refuses changed files/failed versions, activates snapshot; fresh name for revision. `--project DIR` selects project. No upload.

## Review new work

`reference list`: snapshots/active; `reference use NAME` or `none` switches/disables. `keep` freezes active or explicit `--standard NAME`; only explicitly requested standard is drawn.

`kept`'s `files.standard`: approved left/new right LOD0, separately framed (sizes in sidecar); `standard_clip_*.png`: common clips/matching moments. Visual comparison cannot fail version.

`preset derive` from `.globberator/references/NAME/recipe.json`; `preset list` finds editable [presets](presets.md). See [optimization](optimize.md).
