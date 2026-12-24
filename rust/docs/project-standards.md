# Project reference outputs

Start the CLI or MCP server in the game project directory. Set
`GLOBBERATOR_PROJECT` to that directory if the server starts elsewhere.
An explicit `--project DIR` takes precedence. Each project keeps its own
`.globberator/references/` and `.globberator/presets/`. The first
`keep`, `reference list` or `preset list` creates the folders and
a local Git ignore file. Project standards start empty.

## Establish a standard

1. Keep a version and deliver it: `globberator kept RECIPE --deliver DIR`. See
   [keep](keep.md).
2. Review the exported GLB, contact sheet, video and warnings with the
   person approving the asset. A passing build can still have visual flaws.
3. After approval, run `globberator reference promote NAME --dir DIR`.
   This makes it the active standard of this project. Pass `--project DIR`
   to put it in another one instead. Use a fresh name for each revision.

Promotion copies every file of the delivery. It refuses a file that changed since,
and a version that did not pass its checks.
Keep these outputs local. Nothing is uploaded by the tool.

## Review new work

`globberator reference list` shows available snapshots and the active one.
Use `globberator reference use NAME` to switch or `reference use none` to
disable comparisons. `keep` compares with the active one, or with the one you
name with `--standard NAME`. It fixes that choice when you keep the version.

Look at `files.standard` in the result of `kept`. The left column shows the
approved model and the right one this version, both at LOD0. Each is framed on its
own, so judge shape and finish here and check sizes in the sidecar. Beside it in the
version's folder, `standard_clip_*.png` show the clips that both have, at matching
moments. None of this can fail a version.

Reuse a successful fragment with `preset derive` and the saved
`.globberator/references/NAME/recipe.json`. Use `preset list` to discover
editable files. See [presets](presets.md) and [optimization](optimize.md).
