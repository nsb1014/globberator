# Editable project presets

Derive copies editable fragment to .globberator/presets/KIND-ID.json; --project DIR/--out FILE override, --replace overwrites.

```sh
globberator preset derive local-part ears --recipe finished.json
globberator preset apply recipe.json .globberator/presets/local-part-ears.json --uid ears --out next.json
globberator preset derive clip prowl --recipe finished.json
globberator preset apply next.json .globberator/presets/clip-prowl.json --uid stalk --out animated.json
```

[copy](motion-controls.md#reuse-a-clip) mirrors/retimes; [motion list](gaits.md) declared clips only, no catalog.

## What to derive

| kind | id/value |
| --- | --- |
| local-part | part UID, full mount/controls |
| limb | limb UID, chain/shapes/tip |
| clip | motion.clips name/value |
| component | authored root joint, subtree/dependent features/inputs/dependencies |

--recipe FILE always (promoted references/NAME/recipe.json allowed). Hosts before children; excludes globals/skin paint/separately mounted children.

## Editing and applying

`value` editable, source provenance; recipe builds without preset. Matching UID/name replaces; new --uid variant (tip UID = destination limb). onLimb; mount.u in [0,1] replaces bind. `remap` exact names: hosts/stations/bones/limb channels/support groups/bone:NAME/chain children; duplicate destination channel error. Clip validates destination and appends to explicit motion.include; expectations.clips separate.

## Share one between models

```sh
globberator preset derive local-part horn --recipe ram.json --summary "every beast in the herd has these"
globberator preset apply goat.json .globberator/presets/local-part-horn.json --inputs '{"length": 0.1}' --out goat2.json
globberator preset status goat2.json ibex.json     # or a folder of recipes
globberator preset update goat2.json               # a preview
globberator preset update goat2.json --out goat3.json
```

Local project copy tracks file/piece/inputs/supplied value in recipe presets (engine ignores). External plain copy stops replaced tracking; delete row to stop. update: offered=preset-only accepted, own=model-only retained, both=conflict kept/model value listed once; manually set offered conflict. Collision new joint/part=blocked, unchanged. Placement fields mount/on/onLimb/bone/at/theta never offered. Named inputs retained incl defaults (parts/limbs/clips). Derive --replace from up-to-date model copies all edits, retains preset name/placement/inputs/summary, clears sampled ranges. gone=renamed/removed piece; no preset=missing file.

## Local components

Subtree plus dependent membranes/volumes/socket parts.

```sh
globberator preset derive component fin --recipe swimmer.json --out fin.json
# edit fin.json: summary, function, inputs, remap
globberator preset sample eel.json fin.json --uid pec --out sampled.json --renders cmp --views side,top
globberator preset apply eel.json sampled.json --uid pec --inputs '{"forward": 0.12}' --out next.json
globberator preset search pectoral --socket claw --fits forward=0.15
```

- requires outside references with pointers (parent/station/anchor/part/limb); missing → preset.missingDependency /requires/K, map remap.
- --uid ROOT renames root-prefixed joint/export/socket names; prefixes other UID/socket labels (web→pec_web), rails/sockets/on/connect.to update; existing ID/UID refused.
- inputs numeric targets JSON pointers in value, units recipe/ratio/deg/count, range, value:

```json
  "inputs": {"forward": {"targets": ["/joints/0/at/2"], "units": "recipe", "range": [0, 0.2], "value": 0.15}}
  ```

--inputs sets; preset.unknownInput; preset.invalidInput for target outside value. sample tests low/mid/high each input, others fixed; membranes/connections every LOD; tested.range contiguous passes around own value, failure bounds; --renders aligned sheets. outsideTested warns outside tested/supported (unsampled), still applies. search TERM name/summary/function/input; --socket LABEL; --fits NAME=VALUE covers tested range.
