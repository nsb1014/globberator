# Keep a version

`keep` saves this version of a recipe under an ID, then exports and checks that
copy in the background. You can go on editing straight away.

```sh
pf rust keep RECIPE.json --note "longer ears"      # returns at once
pf rust kept RECIPE.json                           # every kept version, and the live recipe
pf rust kept RECIPE.json --id 0002 --wait          # one version in full
pf rust kept RECIPE.json --id 0002 --reject --note "ears too long"
pf rust kept RECIPE.json --id 0001 --restore       # put that recipe back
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
- **`failures`** lists every failed check, including ones that were there before.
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

## Compare any two checks

```sh
pf rust check NEW.json --out new --against old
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
