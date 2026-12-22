# Editable project presets

Use a preset to copy one part, limb or motion into another recipe. Presets
default to `.globberator/presets/KIND-ID.json` under the current project.
Use `--project DIR` or `GLOBBERATOR_PROJECT` to choose that project, or
`--out FILE` to choose an explicit preset path. Deriving a preset keeps
existing files intact. Use another filename for a second variant.

```sh
globberator preset derive local-part ears --recipe finished.json
globberator preset apply recipe.json .globberator/presets/local-part-ears.json --uid ears --out next.json
globberator preset derive motion pawed_quadruped.walk --recipe next.json
globberator preset apply next.json .globberator/presets/motion-pawed_quadruped.walk.json --uid amble --out animated.json
```

The commands above assume a pawed quadruped. For a different rig use
`animations list RECIPE` to choose a compatible study. Review the study
sheet and compare the resulting clip strip with the project standard.

## What to derive

| Kind | ID | Editable value |
| --- | --- | --- |
| `motion` | Study ID | Base clip with style and overlay, or an empty track scaffold |
| `local-part` | Recipe part UID | Complete instance, including its mount and controls |
| `limb` | Recipe limb UID | Chain with any custom shapes and tip |
| `clip` | Authored clip name | The entry from `motion.clips` |
| `component` | Root joint of an authored tree | The joint subtree with the parts that depend on it, plus inputs and dependencies |

All except `motion` require `--recipe FILE`. A promoted project's
`references/NAME/recipe.json` can serve as the source. Copy host parts before
their children. Extracting one fragment leaves global settings, skin paint
and separately mounted children in the source.

## Editing and applying

Edit `value` in the preset. The `reference` section preserves the
study or source for inspection. Applying a preset copies the edited definition into an
ordinary recipe. The recipe builds without the preset file. A project's own presets can also
[keep their copies up to date](#share-one-between-models).

- A matching UID or clip name replaces that entry in the output. Use a
  fresh `--uid` for a separate variant. For a tip, `--uid` identifies
  the destination limb and replaces its tip.
- For a limb-mounted part set `value.onLimb`. Set `value.mount.u` to a normalized spine
  position in [0, 1] in place of `value.mount.bind` for a portable mount.
- The optional top-level `remap` maps exact source names to destination
  names, e.g. `{"fore_L":"arm_L","elbow_L":"wrist_L","r8":"nose"}`.
  It applies to host IDs, mount stations, bone references, limb channels,
  gait offsets, `bone:NAME` targets and each child in a bone track chain.
  Remapping two channels to one destination is an error.
- For a ready motion, edit the base clip's overlay and style. The preset
  copies study stride and lift where supplied. Timing comes from the
  animator. Built-in action keys, when present, are recorded in
  `reference.actionKeys` for use in a custom action. Special procedural
  behavior can depend on the original action name. Legacy quadruped clips
  available only through the separate gait engine use their original name
  and support selection only.
- A `reference_only` study has an empty `value.tracks`. Author keys before
  applying it. The generator does not infer 3D poses from a sheet.
- Applying a clip exercises it on the destination rig and appends its name
  to an explicit `motion.include` if missing. Set `expectations.clips`
  separately to require it at delivery.

## Share one between models

Models in one project can share a piece, such as the horns of every beast in a herd. Each
model has its own copy and may reshape it. When you improve the preset, offer it to the copies.

```sh
globberator preset derive local-part horn --recipe ram.json --summary "every beast in the herd has these"
globberator preset apply goat.json .globberator/presets/local-part-horn.json --inputs '{"length": 0.1}' --out goat2.json
globberator preset status goat2.json ibex.json     # or a folder of recipes
globberator preset update goat2.json               # a preview
globberator preset update goat2.json --out goat3.json
```

- **What a copy remembers.** Applying a preset from the project's own `presets` folder adds a
  row to the recipe's `presets` list: the file, the piece's name, its inputs and what the preset
  gave it. A preset from anywhere else is a plain copy, and ends the tracking of a piece it
  replaces. Delete the row to stop following. The
  engine doesn't read it.
- **What `update` does.** It takes what only the preset changed (`offered`) and leaves what only the
  model changed (`own`). Where both changed, the model's value stays and `both` lists
  the two, once. To use the preset's value there, set it with an ordinary edit. If a new
  version adds a joint or part whose name the model already uses for something else, the
  copy is `blocked` and left alone until you rename that.
- **Placement stays with the model.** `mount`, `on`, `onLimb`, `bone`, `at` and `theta` are never offered.
- **What varies.** Name it as an input, as [components](#local-components) do, and each
  model keeps the value it was built with, even one it took by default. Parts, limbs and clips can have `inputs` too.
- **Improve the preset** by editing its file. Or reshape one model's copy and give it back
  with `preset derive ... --recipe goat3.json --replace`, which keeps the preset's name, placement,
  inputs and summary, and lists the changes. It takes every change that model made, so
  edit the file instead to share only some. The model must be up to date with the preset
  first, so that two models can improve it in turn. Sampled input ranges are cleared.

A copy is `gone` if its piece was removed or renamed, and has `no preset` if the file is missing.

## Local components

A component carries a version 2 joint subtree and everything that hangs from
it as recipe data. That includes membranes and volumes anchored to its
joints, parts on its joint sockets and parts mounted on those. Applying one
edits the destination recipe only. It never runs project code.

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
- `preset sample` builds the destination with each input at the low, middle
  and high ends of its range, holding the others at their values. Each sample
  checks its membranes and authored connections on every LOD. The new preset
  records `tested.range`: the run of passing samples around the input's own
  value. A failing sample bounds it. `--renders DIR` writes one comparison
  sheet per sample in the same views.
- Apply warns with `preset.outsideTested` when an input is outside the tested
  range, or outside the supported range before sampling. It still applies the
  value. Inspect the result or sample the new range.
- `preset search TERM` searches the project's presets by name, summary,
  function and input names. `--socket LABEL` keeps components that provide
  that joint socket. `--fits NAME=VALUE` keeps those whose tested range for
  NAME covers VALUE.

Authoring a fresh component in the recipe is always an option. A component is
only a copy of recipe data.
