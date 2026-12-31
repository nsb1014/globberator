# Keep a version

`keep` freezes the recipe and build settings, writes one valid export and its
contact sheet, and returns when those files are saved. It runs no checks unless
you ask for them. Review the art and motion first.

```sh
globberator keep RECIPE.json --note "longer ears"
globberator keep RECIPE.json --check ground,overlap --wait
globberator kept RECIPE.json
globberator kept RECIPE.json --id 0002 --reject --note "ears too long"
globberator kept RECIPE.json --id 0001 --restore
globberator kept RECIPE.json --deliver out --brief "a shy fox"
```

- **`artifactReady`** means the saved files are valid and their hashes still
  match. **`finished`** means ready to deliver and not rejected. A damaged,
  interrupted or invalid export cannot be delivered.
- **`check`** is `not run`, `pending`, `partial`, `passed`, `failed`,
  `error`, `interrupted` or `stale`. Choose named diagnostics for a question;
  they may run behind you unless you use `--wait`. Their result belongs to
  the saved GLB's hash, not to the live recipe.
- Asking for another diagnostic with the same recipe, build settings and
  reference lock adds evidence to the same version, without another export.
  Check results already known for that input may be reused. Nothing silently
  fills in omitted checks. The optional `pieces` check reconstructs the exact
  geometry and motion inputs for implied connections and fully hidden pieces,
  verifies them against the kept report, and does not bake, export or change
  the saved files. If those inputs cannot be reproduced, it reports that the
  check is unavailable rather than judging a different geometry.
- **`checks`**, **`notRun`**, **`failures`** and **`pass`** disclose which
  checks ran, reused results, were not applicable or were not run, including
  untested authored limits. `pass:null` is not a pass. Failed diagnostics do
  not prevent delivery of valid files. User acceptance notes are optional;
  only the user can use `--override --note "why"`.
- **`files.report`** is the immutable build report. Named check evidence
  is in `files.checkReport`; **`changes`** compares earlier evidence only
  when both checks are complete. Old-engine evidence is stale, not trusted.
- **`--restore`** writes the saved recipe back byte for byte and builds nothing.
  The replaced recipe is saved in `kept/fox/replaced`.

Versions of `fox.json` go in `kept/fox/0001`, `0002` and so on beside it, or in
`--out DIR`. Pass the same `--out` and build settings when requesting another
check. Each recipe has its own history. Moving the whole project keeps it.
Versions kept before this immutable-export format must be kept again.

## References and standards

- **`--references FILE`** compares this saved export with a
  [reference manifest or lock](reference-compare.md). The lock is remembered
  in later versions, but those are not compared unless you request it again.
  Give the saved lock explicitly to reuse its fit, or `none` to let go.
  Required comparison failures are disclosed, not automatic delivery refusals.
- **`--standard NAME`** draws an explicitly requested
  [project standard](project-standards.md). A project's active choice can be
  recorded without drawing it. `--standard none` leaves it out.

## Deliver

`kept RECIPE --deliver DIR` copies the exact saved files into a new folder. It
builds and checks nothing. It also records `review.mp4`, with each clip at its
real speed. `delivery.json` lists the files and SHA-256 hashes, the version,
brief, diagnostics and untested declarations. Check failures stay visible.

- It delivers the version matching the live recipe, or the one named with
  `--id`. It must be ready and not rejected.
- `--seconds` sets minimum clip playback length (3 seconds by default).
  `--view` picks the camera.
- The film needs ffmpeg. `--no-video` leaves it out.

## Compare any two checks

```sh
globberator check NEW.json --out new --against old
```

`old` is the folder or `*.report.json` of an earlier `check`. The result has:

| Field | Holds |
| --- | --- |
| `flags.new` and `flags.worse` | Findings to look at, worst first. `was` gives the earlier one |
| `flags.cleared` | Findings that are gone |
| `gates` | Checks that newly fail, still fail or are fixed |
| `meshes`, `clips` and `skeletonChanged` | Which exported parts differ |
| `same` | True when nothing differs |

A finding counts as worse when its severity rises or it grows by more than a
tenth. A change to the skeleton can change every clip, because clips are stored
relative to it. Bones are compared by name, so a new parent or skin binding shows
up even when nothing has moved, and renumbered bones do not.

`pieces` includes a proportion the recipe marks as required; a missed proportion fails that diagnostic.
