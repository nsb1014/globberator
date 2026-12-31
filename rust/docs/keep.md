# Keep a version

`globberator keep RECIPE.json --check ground,overlap --wait`. Freezes valid export/contact sheet, **no checks by default**. See `globberator help keep` / `globberator help kept` for exact options.

- `artifactReady` valid/hash-match; `finished` ready/not rejected. Invalid/damaged/interrupted refused.
- `check`: not run/pending/partial/passed/failed/error/interrupted/stale. Async unless --wait; bound to saved hash, not live recipe.
- Same recipe/settings/reference lock + diagnostic = same version, no export, cache reuse, omissions stay omitted. Pieces verifies reconstructed exact geometry/motion inputs against kept report, no bake/export/edit; unavailable if unreproducible.
- `checks/notRun/failures/pass`: ran/reused/inapplicable/omitted incl untested limits; null ≠ pass. Failed diagnostics don't block valid delivery; only user `--override --note "why"`.
- `files.report` immutable build; `files.checkReport` evidence; `changes` complete checks only; old engine stale. Restore byte-exact recipe, saves replaced recipe in kept/fox/replaced, no build.

`fox.json`: kept/fox/0001 etc or --out DIR. Same settings/out for extra checks. Per-recipe history moves with project; pre-immutable versions rekeep.

## References and standards

--references [manifest/lock](reference-compare.md): remembered, compare only on request; explicit lock reuses fit; none releases; required failures disclosed, not refusal. --standard NAME draws explicit [standard](project-standards.md); active choice recorded without drawing; none omits.

## Deliver

`globberator kept RECIPE --deliver DIR`: exact valid nonrejected matching live version or --id; new folder, no build/check. delivery.json version/brief/files/SHA-256/diagnostics/untested/failures. review.mp4 real-speed/min --seconds 3, --view; ffmpeg, --no-video skips.

## Compare any two checks

`globberator check NEW.json --out new --against old` (old=folder or *.report.json).

`flags.new/worse` worst first, was previous; cleared gone; gates new/still/fixed; meshes/clips/skeletonChanged differences; same unchanged. Worse severity rises or >10% increase. Skeleton relative clips may all change; bone names/parent/binding compared, renumbering ignored. Pieces fails missed required proportions.
