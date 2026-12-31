# Editable project presets

Derive copies an editable fragment to `.globberator/presets/KIND-ID.json`. `--project DIR` or `--out FILE` overrides the location; `--replace` allows overwrite.

```sh
globberator preset derive local-part ears --recipe finished.json
globberator preset apply recipe.json .globberator/presets/local-part-ears.json --uid ears --out next.json
globberator preset derive clip prowl --recipe finished.json
globberator preset apply next.json .globberator/presets/clip-prowl.json --uid stalk --out animated.json
```

[Copy](motion-controls.md#reuse-a-clip) mirrors or retimes clips. [Motion list](gaits.md) lists declared clips only; there is no catalog.

## What to derive

| kind | id/value |
| --- | --- |
| local-part | part UID, full mount/controls |
| limb | limb UID, chain/shapes/tip |
| clip | motion.clips name/value |
| component | authored root joint, subtree/dependent features/inputs/dependencies |

`--recipe FILE` is required; a promoted `references/NAME/recipe.json` is allowed. Copy hosts before children. Fragments exclude global settings, skin paint and separately mounted children.

## Editing and applying

Edit `value`; source records provenance. The recipe builds without the preset. A matching UID or name replaces an entry. A new `--uid` creates a variant (for a tip, the UID is the destination limb). Use onLimb for limb-mounted parts; mount.u in [0,1] replaces bind. `remap` maps exact names: hosts, stations, bones, limb channels, support groups, bone:NAME and chain children. Duplicate destination channels are errors. Applying a clip validates the destination and appends it to explicit motion.include. expectations.clips is separate.

## Share one between models

```sh
globberator preset derive local-part horn --recipe ram.json --summary "every beast in the herd has these"
globberator preset apply goat.json .globberator/presets/local-part-horn.json --inputs '{"length": 0.1}' --out goat2.json
globberator preset status goat2.json ibex.json     # or a folder of recipes
globberator preset update goat2.json               # a preview
globberator preset update goat2.json --out goat3.json
```

A local project copy tracks file, piece, inputs and supplied value in recipe presets, which the engine ignores. External copies stop tracking the replaced item; delete a row to stop tracking. Update accepts preset-only changes (offered), keeps model-only changes (own) and keeps the model's conflicting value (both, listed once). Apply offered conflicts manually. A collision with a new joint or part is blocked and leaves the copy unchanged. Placement fields mount/on/onLimb/bone/at/theta are never offered. Named inputs, including defaults, are retained for parts, limbs and clips. Derive `--replace` from an up-to-date model copies all edits, retains preset name, placement, inputs and summary, and clears sampled ranges. gone means a renamed or removed piece; no preset means a missing file.

## Local components

A component includes a subtree and dependent membranes, volumes and socket parts.

```sh
globberator preset derive component fin --recipe swimmer.json --out fin.json
# edit fin.json: summary, function, inputs, remap
globberator preset sample eel.json fin.json --uid pec --out sampled.json --renders cmp --views side,top
globberator preset apply eel.json sampled.json --uid pec --inputs '{"forward": 0.12}' --out next.json
globberator preset search pectoral --socket claw --fits forward=0.15
```

- requires lists outside references with pointers (parent, station, anchor, part or limb). A missing reference produces preset.missingDependency at /requires/K; map it in remap.
- `--uid ROOT` renames root-prefixed joint, export and socket names; other UID/socket labels receive a prefix (web becomes pec_web). Rails, sockets, on and connect.to follow. Existing ID/UID collisions are refused.
- inputs names numeric targets by JSON pointer in value, with units recipe/ratio/deg/count, range and value:

```json
  "inputs": {"forward": {"targets": ["/joints/0/at/2"], "units": "recipe", "range": [0, 0.2], "value": 0.15}}
  ```

`--inputs` sets inputs. Unknown names produce preset.unknownInput; a target outside value produces preset.invalidInput. Sample tests low, middle and high values for each input, holding others fixed, and checks membranes and connections at every LOD. tested.range gives consecutive passes around the current value, bounded by failures. `--renders` gives aligned sheets. outsideTested warns outside the tested (or, before sampling, supported) range but still applies. Search TERM searches name, summary, function and inputs. `--socket LABEL` filters by socket; `--fits NAME=VALUE` filters by the tested range.
