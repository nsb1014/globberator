# Project reference outputs

Optional project-local visual comparisons against an approved delivery,
not calibrated [reference locks](reference-compare.md).

On the CLI, project directory precedence is explicit `--project DIR`, then
`GLOBBERATOR_PROJECT`, then the current directory. For MCP, choose the writable
project when the server starts (`globberator mcp --project DIR`, the
`GLOBBERATOR_PROJECT` launch variable, or a project working directory). A tool
call's project path cannot expand the launch scope. External files require
an explicit read-only launch grant (`--read-root DIR`); outputs stay in the
writable project. An unconfigured home or filesystem root allows discovery,
not file tools. The first `keep`, `reference list`
or `preset list` creates `.globberator/references/`,
`.globberator/presets/` and a local Git ignore file. Standards start empty.

## Establish a standard

Deliver a kept version with `globberator kept RECIPE --deliver DIR`
(see [keep](keep.md)). After approval of that asset:

```sh
globberator reference promote NAME --dir DIR
```

Promotion copies all delivery files locally, refuses changed files or
failed versions, and makes the snapshot active. Use a fresh name for a
revision; `--project DIR` selects another project. No upload.

## Review new work

`reference list` shows snapshots and the active one; `reference use NAME`
switches or `reference use none` disables comparison. `keep` fixes the
active choice, or explicit `--standard NAME`, at keep time. Only the explicitly requested standard is drawn.

In `kept`, `files.standard` compares approved (left) and new (right)
LOD0, framed separately: check sizes in the sidecar. Its version folder
also has `standard_clip_*.png` for common clips at matching moments.
These visual comparisons cannot fail a version.

Reuse fragments with `preset derive` from
`.globberator/references/NAME/recipe.json`; `preset list` finds editable
presets. See [presets](presets.md) and [optimization](optimize.md).
