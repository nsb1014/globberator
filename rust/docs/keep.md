# Keep a version

`keep` saves this version of a recipe under an ID, then exports and checks that
copy in the background. You can go on editing straight away.

```sh
globberator keep RECIPE.json --note "longer ears"      # returns at once
globberator kept RECIPE.json                           # every kept version, and the live recipe
globberator kept RECIPE.json --id 0002 --wait          # one version in full
globberator kept RECIPE.json --id 0002 --reject --note "ears too long"
globberator kept RECIPE.json --id 0001 --restore       # put that recipe back
globberator kept RECIPE.json --deliver out --brief "a shy fox"   # hand over the checked files
```

- **Results belong to the version.** `keep` copies the recipe's exact bytes and
  the build settings you pass, such as `--lods` or `--texture`. A recipe reads no
  other files when it builds. An edit made while the check runs shows as
  `unchecked`, whatever the check says.
- **`check`** is `pending`, `passed`, `failed`, `error` or `interrupted`. Run
  `keep` again to restart a check that was interrupted or could not run.
- **`stale` and `damaged`** mean the result no longer counts, and `problem` says
  why. A version is `stale` when another build of the engine checked it, and
  `damaged` when its recipe copy or exported files changed since. `was` holds the
  earlier result. Run `keep` again to check the recipe with this engine. You can
  still look at a stale version and restore it.
- **`changes`** lists only what differs from the recipe's last good version. The
  full report is under `files.report`. `engineChanged` means an older engine
  checked that version, so some differences may not come from your edit.
- **`failures`** lists every failed check, including ones that were there before,
  and authored deformation limits that were not tested. For an omitted clip the
  rule names the clip to build and check. An untested rule is not called fixed,
  and its evidence stays in the failure list even after a user override.
- **`finished`** is true when the check passed and you have not rejected the
  version. A failed version is finished only after `--override --note "why"`. That
  is the user's decision. An agent must not make it, and it is not offered over
  MCP. The failure stays listed.
- **`--restore`** writes the saved recipe back byte for byte and builds nothing.
  The version's export is still in its folder. The recipe it replaces is saved in
  `kept/fox/replaced`.

Versions of `fox.json` go in `kept/fox/0001`, `0002` and so on beside it, or in
`--out DIR`. Pass the same `--out` to `kept`. Each recipe has its own history,
even in a shared `--out`. Moving the whole project keeps it. Renaming the recipe
starts a new one. Each holds `recipe.json`, a contact sheet of the
exported model and the `export` folder. Keeping the same recipe and settings
twice gives back the first version.

## Hold versions to a reference or a standard

- **`--references FILE`** takes a [reference manifest or lock](reference-compare.md).
  The exported model is compared with those views, and so is every version kept
  after it. Say it once. A manifest is fitted to the recipe you give it with, and
  the fit stays. Give the file again to fit it again, or `none` to stop.
  `reference` holds the result and `files.comparisonSheet` the pictures. A version
  fails only when a required view check fails. `reference.worse` lists views that fit less
  well than in the last good version, held-out ones too, each with its picture. Decide
  whether the rest of the change is worth it.
- **The project's [standard](project-standards.md)**, if it has one, is drawn beside
  the version in `files.standard`. This never fails a version. `standard.unavailable`
  says why it couldn't be drawn. `--standard NAME` picks
  another, and `--standard none` leaves it out.

## Deliver

`kept RECIPE --deliver DIR` copies the files that were checked into a new folder. It
builds nothing. It also records `review.mp4`, with each clip at its real speed.
`delivery.json` lists every file with its SHA-256, the version, the brief and any
failure the user accepted.

- It delivers the version that matches the live recipe, or the one you name with
  `--id`. The version must be `finished`.
- `--seconds` is how long each clip plays at least, 3 by default. `--view` picks the camera.
- The video needs ffmpeg. `--no-video` leaves it out.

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

`check` also fails when a proportion the recipe marks as required is missed.
