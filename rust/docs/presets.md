# Editable project presets

Project presets copy editable parts, limbs, components or clips. Derive writes `.globberator/presets/KIND-ID.json`; `--project DIR` or `--out FILE` chooses another location; overwrite requires `--replace`.

```sh
globberator preset derive local-part ears --recipe finished.json
globberator preset apply recipe.json .globberator/presets/local-part-ears.json --uid ears --out next.json
globberator preset derive clip prowl --recipe finished.json
globberator preset apply next.json .globberator/presets/clip-prowl.json --uid stalk --out animated.json
```

To retime or mirror a declared clip within a recipe, use [copy](motion-controls.md#reuse-a-clip).
[`motion list`](gaits.md) lists the actual declared clips; there is no bundled motion catalog.

## What to derive

| Kind | ID | Editable value |
| --- | --- | --- |
| `local-part` | Recipe part UID | Complete instance, including its mount and controls |
| `limb` | Recipe limb UID | Chain with any custom shapes and tip |
| `clip` | Authored clip name | The entry from `motion.clips` |
| `component` | Root joint of an authored tree | The joint subtree with the parts that depend on it, plus inputs and dependencies |

All require `--recipe FILE` (including promoted `references/NAME/recipe.json`). Copy hosts before children; fragments exclude global settings, skin paint and separately mounted children.

## Editing and applying

Edit `value`; `source` records provenance. Apply copies the definition into a self-contained recipe; project presets can [track copies](#share-one-between-models).

- A matching UID or clip name replaces that entry in the output. Use a
  fresh `--uid` for a separate variant. For a tip, `--uid` identifies
  the destination limb and replaces its tip.
- For a limb-mounted part set `value.onLimb`. Set `value.mount.u` to a normalized spine
  position in [0, 1] in place of `value.mount.bind` for a portable mount.
- `remap` maps exact names (e.g. `{"fore_L":"arm_L","elbow_L":"wrist_L","r8":"nose"}`): hosts, mount stations, bones, limb channels, support groups, `bone:NAME` targets and chain children. Two channels cannot map to one destination.
- A clip follows the same authoring rules as any other declaration: tracks (including an intentional empty rest), ops, root motion, support schedule or a declared copy.
- Applying a clip exercises it on the destination rig and appends its name
  to an explicit `motion.include` if missing. Set `expectations.clips`
  separately to require it at delivery.

## Share one between models

Project-local copies can track improvements without losing editability.

```sh
globberator preset derive local-part horn --recipe ram.json --summary "every beast in the herd has these"
globberator preset apply goat.json .globberator/presets/local-part-horn.json --inputs '{"length": 0.1}' --out goat2.json
globberator preset status goat2.json ibex.json     # or a folder of recipes
globberator preset update goat2.json               # a preview
globberator preset update goat2.json --out goat3.json
```

- Local presets add a recipe `presets` row (file, piece name, inputs, supplied definition). External presets make plain copies and stop tracking replaced pieces. Delete a row to stop tracking; the engine ignores it.
- `update` takes preset-only changes (`offered`) and retains model-only (`own`) and conflicting (`both`, listed once) values. Apply conflicting preset values manually. Name collisions for added parts/joints mark the copy `blocked` and leave it unchanged until renamed.
- **Placement stays with the model.** `mount`, `on`, `onLimb`, `bone`, `at` and `theta` are never offered.
- **What varies.** Name it as an input, as [components](#local-components) do, and each
  model keeps the value it was built with, even one it took by default. Parts, limbs and clips can have `inputs` too.
- Edit the file for selective improvements; `preset derive ... --recipe goat3.json --replace` takes all edits from an up-to-date model copy, preserving preset name, placement, inputs and summary. It lists changes and clears sampled ranges.

A copy is `gone` if its piece was removed or renamed, and has `no preset` if the file is missing.

## Local components

A component carries a joint subtree and everything that hangs from
it: membranes, volumes, and the parts on its sockets.

```sh
globberator preset derive component fin --recipe swimmer.json --out fin.json
# edit fin.json: summary, function, inputs, remap
globberator preset sample eel.json fin.json --uid pec --out sampled.json --renders cmp --views side,top
globberator preset apply eel.json sampled.json --uid pec --inputs '{"forward": 0.12}' --out next.json
globberator preset search pectoral --socket claw --fits forward=0.15
```

- `requires` lists everything the component names outside itself, each with
  its pointer: the root's parent bone and station, anchor joints, parts and
  limbs. Apply refuses with `preset.missingDependency` at `/requires/K` when
  the destination lacks one. Map it in `remap`, for example
  `{"bend": "flex", "mid": "waist"}`.
- `--uid ROOT` copies the component under a new root. Joint IDs, export names
  and socket labels that start with the old root take the new one. Other part
  UIDs and socket labels are prefixed with it, so `web` becomes `pec_web`.
  Rails, sockets, `on` and `connect.to` follow. Reusing a joint ID or UID
  that the destination already has is refused.
- `inputs` names numeric controls. Each one has `targets` (JSON Pointers into
  `value`), `units` (`recipe`, `ratio`, `deg` or `count`), a supported
  `range` and a `value`. For example:

  ```json
  "inputs": {"forward": {"targets": ["/joints/0/at/2"], "units": "recipe", "range": [0, 0.2], "value": 0.15}}
  ```

  `apply --inputs` sets them. An unknown input fails with
  `preset.unknownInput`, and a target outside `value` with
  `preset.invalidInput`.
- `preset sample` builds low/mid/high values per input, holding others fixed; measures membranes/authored connections on every LOD. `tested.range` spans consecutive passes around the current value, bounded by failures. `--renders DIR`: aligned sheet per sample.
- `preset.outsideTested` warns outside tested range (supported range before sampling); still applies input. Inspect/sample the new range.
- `preset search TERM` searches the project's presets by name, summary,
  function and input names. `--socket LABEL` keeps components that provide
  that joint socket. `--fits NAME=VALUE` keeps those whose tested range for
  NAME covers VALUE.
