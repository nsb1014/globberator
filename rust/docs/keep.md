# Keep a version

`keep` freezes recipe/settings, saves valid export/contact sheet; no checks unless requested.

```sh
globberator keep RECIPE.json --note "longer ears"
globberator keep RECIPE.json --check ground,overlap --wait
globberator kept RECIPE.json
globberator kept RECIPE.json --id 0002 --reject --note "ears too long"
globberator kept RECIPE.json --id 0001 --restore
globberator kept RECIPE.json --deliver out --brief "a shy fox"
```

- `artifactReady`: saved files valid, hashes match. `finished`: deliverable, not rejected. Damaged/interrupted/invalid exports refused.
- `check`: `not run`, `pending`, `partial`, `passed`, `failed`, `error`, `interrupted`, `stale`. Named checks may run asynchronously unless `--wait`; evidence tied to saved GLB hash, not live recipe.
- Same recipe/settings/reference lock + additional diagnostic: same version, no export; cached evidence may be reused, omitted checks stay omitted. `pieces` reconstructs exact geometry/motion inputs for implied connections/hidden pieces, verifies against kept report, no bake/export/file change. Missing reproducible inputs → unavailable, not substitute geometry.
- `checks`, `notRun`, `failures`, `pass`: run/reused/inapplicable/omitted incl untested authored limits. Null pass ≠ pass. Diagnostic failures don't block valid delivery. Optional acceptance notes; only user can `--override --note "why"`.
- `files.report`: immutable build report; `files.checkReport`: named evidence; `changes` compares only complete checks. Old engine evidence stale.
- `--restore`: byte-exact saved recipe, no build; replaced recipe saved in `kept/fox/replaced`.

For `fox.json`: `kept/fox/0001`, etc., beside recipe or in `--out DIR`. Same out/settings for additional checks. History per recipe moves with project; pre-immutable versions must be kept again.

## References and standards

- `--references FILE`: compare saved export with [manifest/lock](reference-compare.md). Later keeps remember lock but compare only on request; explicit saved lock reuses fit; `none` releases. Required comparison failures disclosed, not delivery refusal.
- `--standard NAME`: draw explicit [project standard](project-standards.md); active choice can be recorded without drawing. `none` omits it.

## Deliver

`kept RECIPE --deliver DIR` copies exact ready, nonrejected saved files (matching live recipe or `--id`) to new folder; no build/check. `delivery.json`: version, brief, files/SHA-256, diagnostics/untested declarations, failures retained. `review.mp4`: real-speed clips, min duration `--seconds` (default 3 s), camera `--view`, ffmpeg required; `--no-video` omits.

## Compare any two checks

```sh
globberator check NEW.json --out new --against old
```

`old`: prior check folder or `*.report.json`.

| Field | Meaning |
| --- | --- |
| `flags.new`, `flags.worse` | Worst first; `was` previous finding |
| `flags.cleared` | Gone findings |
| `gates` | New/still failing/fixed checks |
| `meshes`, `clips`, `skeletonChanged` | Export differences |
| `same` | Nothing differs |

Worse = severity rise or >10% growth. Skeleton edits can change all relative clips; bone names, parent and skin binding compared even without movement; renumbering not a change. `pieces` fails missed required proportions.
