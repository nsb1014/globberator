# Recipes and parts

## The recipe

A recipe is a small JSON file holding a creature's spine, limbs, parts and shape controls. Keep the recipe with the framework revision used to build it. If a build uses private part or animation code, keep that source alongside the recipe. The editor and the AI loop change it through the same operations (`globberator/ops.py`), and `globberator/recipe.py` clamps every value into the library's style ranges and enforces placement rules. `pf.py normalize` reports anything it clamped or removed.

- **Spine:** rings `{y, z, w, h}` from rear to front. `w` and `h` are the ring's half-width and half-depth. The authored frame is +Y up and +Z forward, before grounding.
- **Limbs:** a joint chain (`segments`, `radii`) attached at `u` along the spine and angle `theta` around it, with an optional `tip` part (foot, hand, claw, fin) that sets the limb's animation role. Set `motion: "tail"` for a flexible chain, or `family` to use a research limb's joint chain.
- **Parts:** a part ID with `params`, placed at `u`, `theta`, `offset`, `rot` and `scale`. Use `on` to host it on a limb, or on a muzzle for a nose pad.

`u` runs along the spine from its first ring to its last. On a vertical spine pointing up, `theta -90` faces forward and `theta 90` faces back. Use `pf.py surface RECIPE X Y Z` to estimate `u` and `theta` for a landmark, and check the coordinates before trusting a named socket.

### Wrist and ankle sockets

A socket sits at the final joint. Its radius is the terminal chain radius, including family size and instance scale. The limb's `motion.socket` gives the joint name, socket kind, default tip and two directions in the limb's rest frame. In tip space, +Z points toward the digits and −Y points outward through the sole or palm. The builder projects forward onto the sole or palm plane and constructs a right-handed frame. Rotation carries that frame with the limb. Mirroring reflects the entire fitted assembly once, including its hinge pivots and axes of rotation.

Use `pf.py describe --part ID` to find a tip's accepted socket kinds and reference radius. Set `tip_params.size` to 1 for the nominal fit. The ratio of socket radius to reference radius scales the sculpt. A size adjustment changes its distal dimensions while preserving the proximal seat. Contact landmarks are expressed in tip coordinates. The built rig records the terminal bone, socket position, rest basis and radius.

Omit `tip` to use a family's default. Set `"tip": ""` in a version 3 recipe to leave the socket bare. To use your own joint chain, supply `segments` and `radii`. You can specify its frame with, for example, `"socket": {"kind":"foot","forward":[0,0,1],"normal":[0,-1,0]}`. A custom chain without a frame takes a level foot or a hand following its last span, according to the mounted tip.

For knuckle walking, mount `hand_basic` on a wrist and set `tip_params.knuckle_walk` to 1. In automatic motion mode, a fully folded hand within reach of the floor joins the gait's support schedule. The gait places the loaded knuckle row where the fitted shoulder and elbow can carry it with a nearly straight wrist. The backs of the index, middle and ring middle phalanges stay planted during support. The hand follows the forearm as it lifts. Partial folds and out-of-reach hands retain their arm motion.

Normalization upgrades version 1 and 2 built-in effectors to their separate defaults and carries toe count, dewclaw, finger count and knuckle support to the matching tip. Explicit replacements take precedence. Previously saved recipes with differently sized replacement tips may need a relative size adjustment.

Placement details:
- Off-midline attachments are reflected to a twin. Set `"mirror": false` to keep one on its authored side.
- A limb's optional `bend_limits` gives a degree range `[min, max]` (or `null`) for each internal joint, counted outward from the host. 0 is straight, positive bends toward the joint's rest bend side and negative the other way, as in a part's `motion.joints[].bend_deg`, which it replaces for that joint. The solver keeps the limit when it has to shorten a reach or step.
- `root_blend` (0 to 1) controls how a generic skin limb's root enters the body and how strongly the sculpt smooths the join.
- Version 1 recipes migrate on load with their original placement. Version 2 saves the ring binding plus a derived `u` for the slider. To slide an instance, use `set_limb` or `set_part` with a new `u`. To refit the floor after a limb edit, apply `{"op": "reground"}`.

`pf.py describe` lists every operation and its fields. Apply a JSON array of operations with `pf.py apply RECIPE OPS.json --out NEXT.json`.

## Shapes

Use the catalog ID (such as `eye_camera`) to select a family. Use the instance UID (such as `eye`) to edit or extract a particular attachment. To change an existing fit, apply `set_part` or `set_limb` to its UID. To add a separate instance, use `attach` with a local shape file and a new UID. For custom geometry or motion code, follow the [build-local workflow](#build-local-parts-and-motion).

A shape file holds one part's or limb's local geometry. A surface part uses `part` and `params`. A limb uses `segments`, `radii`, `tip` and `tip_params`. Fit belongs to the instance, not the shape. Recipes can define local templates under `shapes` and instantiate them by name. Normalization expands them into independently editable instances.

```sh
python3 pf.py part out/asset/recipe.json --uid LIMB_UID --out out/limb   # extract one instance
# Edit the joint offsets or radii in out/limb/shape.json.
python3 pf.py part out/limb/shape.json --out out/limb-review               # preview the edited shape
python3 pf.py attach out/asset/recipe.json out/limb-review/shape.json --uid extra_leg --u .37 --theta -40 --out out/asset/recipe.json
```

To inspect any part on its own, pass a small shape such as `{"part": "eye_camera", "params": {"slit": 0.3}}` to `pf.py part`. Research limbs also accept a family payload, such as `{"family": "leg_jumping", "params": {"fold": 0.8}}`. `pf.py library --part PART_ID --out DIR` exports a part's default GLB.

## Build-local parts and motion

Start with the feature's mount, silhouette and required movement in the reference. For a change in joint layout, define a local limb shape with segment offsets and radii. Attach it to the recipe with `pf.py attach` as above. The normal builder supplies its bones and weights. Preview the mounted shape and exercise its intended motion.

For an external workspace, keep the source shape in `work/src/` and promote the inspected fit to `work/recipe.json`. Attach embeds the normalized shape. Later edits to the shape file take effect when you deliberately regenerate the fit or update the existing UID with `set_limb` or `set_part`. See the [workspace walkthrough](workspace.md) for the full handoff. Supported build inputs such as `--path` drive existing actions, while expectations configure checks.

A new procedural sculpt or driver can use a separate, explicitly invoked private runtime. Workspace commands store files in `work/src/` as data. For manually authored geometry or motion, you can also keep an editable Blender scene with the project and record the export procedure in the handoff. From the shared checkout, set `BUILD_RUNTIME` to a new directory outside that checkout and run:

```sh
mkdir -p "$BUILD_RUNTIME"
git archive HEAD | tar -x -C "$BUILD_RUNTIME"
git rev-parse HEAD > "$BUILD_RUNTIME/framework-revision.txt"
```

Follow the closest family's geometry, finish and mount conventions. Register a build-specific ID in the private `globberator/catalog.py` before it constructs `BY_ID`. For a new socket-mounted tip or host, register the mount in the private `globberator/data/sockets.json`. Bind moving pieces to driven joints on the creature's rig. From the private runtime, use `pf.py describe --part ID` to check lookup, then assemble the part on the intended host. Use that runtime for review, baking and export so each stage sees the same definitions. For a workspace build, save the export using the workspace walkthrough. Its provenance identifies the framework commit or includes a private runtime archive in the handoff. For a standalone build, keep the build command and custom source or patch with the export. Document external dependencies in either case. Changes intended for the shared library follow the [research guide](../research/README.md).

## Construction modes

| Mode | Recipe field | Use it for |
| --- | --- | --- |
| Solid | `"construction": "solid"`, the default for new recipes | Most creatures. A rounded torso follows the body pivot and each part follows one bone. Library limbs (`family`) keep their own sculpt and bend only near their joints; limbs with their own `segments` are tapered segments that overlap at the joints, each following one bone. |
| Metaball | `"construction": "metaball"` | Soft continuous skin over the spine and limb chains, for swimmers, fliers and other soft bodies. Hooves, flukes, membranes and other authored details keep their own geometry. |
| Skin | No `construction` field | The original voxel-fused skin. Use it when the body itself must undulate along the spine, as with a legless creature. |

## The part library

Run `python3 pf.py describe` for the active family IDs, categories and attachment types in this checkout. The library includes:
- 54 measured families, specified in [part_library.json](../globberator/data/part_library.json)
- 16 complementary shapes, covering cloven hooves, horns, bat wings, turtle shells, trunks and more
- the expanded families, grouped by body region in [globberator/parts/regional](../globberator/parts/regional)

Every family is in the palette and in search, and the AI loop can use it. Older recipes still resolve their original part IDs.

Every part has a file, `globberator/data/parts/<id>.json`, that describes it for whoever is building:

| Field | Contents |
| --- | --- |
| `purpose` | What the part is for and when to pick it over its closest parts |
| `attach` | Kind (limb, tip, surface or core), host, default `u` and `theta`, symmetry, and for measured families how deep the root sinks into the host |
| `controls` | Each control's range and default, what it `changes`, and what it looks like `at_min` and `at_max` |
| `chain`, `hinges` | A limb's default joint chain (segments, radii, joint types), or a part's hinged pieces |
| `motion` | How the part moves; the animator reads it. A limb has its role (leg, arm, wing, flipper, tail, tentacle or claw), its root joint, each inner joint's name, type and bend range, and its rest pose in each state (`stand`, `move`, `stowed`, `air`, `water`). Legs and feet have a `stance`. Feet have their `contacts`. Hinged pieces have the action that drives each one |
| `closest`, `differs` | Similar parts and how this one differs |
| `fit` | The recipe operation that adds the part, the settings that adjust it, and settings that do not apply to it |
| `limits` | What the part cannot do, or where a control has little effect |
| `source` | The builder code |

The `attachment` field in `pf.py describe --part ID` mirrors `attach` in the part file. A socket-bearing limb lists `compatible_tips`. Each tip lists its `compatible_families` among the active catalog. Custom segment chains use their own declared socket kind. The socket frame gives the contact normal and forward direction. Its reference radius sets the seat scale at the terminal joint. For surface attachments, `surface_mount` describes a named seat or a radial rim when one is available. For example, a nose pad can name its muzzle's instance UID as `on`, including when the child appears first in the recipe.

Each spec card links its front, side and top reference views and describes the default proportions used for verification. Limb `motion` gives the rest state, allowed bends and local axes. For a surface hinge, `default_pivot` and `axis` use the default part frame. Zero degrees is the authored shape and `angle` is the signed excursion. Foot-tip contacts are local heel, sole and toe positions. The [Phase E review](../research/phase_e/README.md) identifies the fixtures and static poses used to check the assembled parts.

The files ship read-only. Fit a part in the recipe, through its controls and the `fit` settings, never by editing its file. `purpose`, `limits` and the control descriptions are written by hand from renders of each control at its minimum and maximum (`tools/sweep_controls.py`); `tools/part_json.py --write` refreshes the rest from the code, and the test suite fails if a file is out of date.

In `motion`, each inner joint's `bend_deg` is the [min, max] angle in degrees between the two spans that meet there. 0 is straight. Positive values bend toward the side the joint bends at rest, about `bend_axis` in the limb's own frame. Negative values bend the other way. `rest_bend_deg` is the bend in the default chain. A `ball` or `hydrostatic` joint bends any way, so its range is [0, max]. A state is `"rest"` (the default chain), the name of another state, or `{"bend": [...]}` with one angle per inner joint. Wings, for example, stand and move `"stowed"` and spread only in the `air`. A `stance` says how a foot rolls through a step: `plantigrade` (heel, then toe), `digitigrade` (on the toe pads, heel raised), `unguligrade` (on the tip), `knuckle` or `point`. A foot's `contacts` are the `heel`, `sole` and `toe` points of its underside in its own frame (+Z forward). `hinges` gives each hinged piece a role: `jaw` opens for mouth actions, `grip` for grasping, `fin` strokes when swimming, `spine` rises when alert, `gill` breathes, `eye` looks and `lure` twitches. To change a joint's range for one asset, set `bend_limits` on the limb in your recipe. Do not edit the part file.

Find parts by plain language, then read the exact controls:

```sh
python3 pf.py search "gill cover"
python3 pf.py search --category locomotion --function swim --host body
python3 pf.py describe --part hinged_gill_cover
```

Each search result includes:
- its description, host, function and attachment type
- a thumbnail path
- for expanded families, the `closest` families and how the part `differs` from them
- a `shape` object ready for `pf.py part` or `attach`

An empty result means no family matched every term. Try a simpler term, or model the feature as custom geometry.

Part sculpts use the part frame: +Y up, +Z forward, origin at the mount, and paired parts authored on +X. Parts are modelled in code with the sculpt kit (`globberator/kit.py`): smooth lofts and ovals, boolean carving, then a voxel remesh, smoothing and decimation per sculpt region (`globberator/finish.py`). Thin plates and authored cages use subdivision instead.

The library ships read-only. Using the tool never changes it. New parts are added during development through the [research process](../research/README.md).

## Review before export

`pf.py review RECIPE --out DIR` renders front, side, three-quarter and head views. Inspect them, then record what you checked with `--accept "NOTE"`. `build`, `animate` and `turntable` require an accepted review that matches the current recipe. Pass it with `--review DIR/review.json`, or place `review.json` beside the recipe. Any recipe edit invalidates the acceptance. Static modeling and inspection stay available while a review is pending.
