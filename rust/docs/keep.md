# Keep a version

`globberator keep RECIPE.json --check ground,overlap --wait` freezes the recipe, settings, valid export and contact sheet. **No checks run by default.** See `globberator help keep` and `globberator help kept` for options.

- `artifactReady`: files are valid and hashes match. `finished`: ready and not rejected. Invalid, damaged or interrupted exports are refused.
- `check` can be not run, pending, partial, passed, failed, error, interrupted or stale. Named checks may run asynchronously unless `--wait` is set. Their results belong to the saved hash, not the live recipe.
- With the same recipe, settings and reference lock, an added diagnostic uses the same version without another export. Cached evidence may be reused. Omitted checks stay omitted. Pieces reconstructs exact geometry and motion inputs, verifies them against the kept report and does not bake, export or edit. It reports unavailable if reproduction fails.
- `checks`, `notRun`, `failures` and `pass` disclose run, reused, inapplicable or omitted checks, including untested limits. Null pass is not a pass. Failed diagnostics do not block valid delivery. Only the user may `--override --note "why"`.
- `files.report` is the immutable build report. `files.checkReport` holds evidence. `changes` compares complete checks only. Old engine evidence is stale.
- Restore writes the exact saved recipe back, saving the replaced recipe in `kept/fox/replaced`, without building.

For `fox.json`, versions are in `kept/fox/0001` and so on, or `--out DIR`. Use the same settings and output folder for extra checks. Recipe history moves with the project. Keep pre-immutable versions again.

## References and standards

`--references` accepts a [manifest or lock](reference-compare.md). The lock is remembered but compared only when requested. Give the saved lock to reuse its fit, or `none` to release it. Required comparison failures are disclosed, not refused delivery.

`--standard NAME` draws an explicit [standard](project-standards.md). An active choice can be recorded without drawing; `none` omits it.

## Deliver

`globberator kept RECIPE --deliver DIR` copies the exact valid, nonrejected version matching the live recipe or named by `--id` into a new folder. No build or check.

`delivery.json` lists version, brief, files, SHA-256 hashes, diagnostics, untested items and failures. `review.mp4` plays clips at real speed, with minimum clip duration set by `--seconds` (default 3 seconds) and camera by `--view`. It needs ffmpeg; `--no-video` skips it.

## Compare any two checks

`globberator check NEW.json --out new --against old` (old is a folder or report JSON).

`flags.new` and `flags.worse` are worst first; `was` is the earlier finding. `flags.cleared` lists gone findings. `gates` lists new, remaining or fixed failures. `meshes`, `clips` and `skeletonChanged` describe differences; `same` means unchanged.

Worse means higher severity or an increase of more than 10%. Skeleton edits may change every relative clip. Bone names, parents and bindings are compared; renumbering is ignored. Pieces fails missed required proportions.
