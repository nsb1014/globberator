# Recipes and parts

Read when editing a recipe, choosing or fitting a part, or interpreting `pf describe` output. Run `pf describe` for the list of ops and their fields, and `pf describe --part ID` for a part's controls, mount, motion and limits.

## Conventions

| Term | Meaning |
| --- | --- |
| Recipe space | +Y up, +Z forward, +X the creature's left. Used by recipes, `pf surface`, `--reach-target` and `--path`. |
| Blender / world space | Z up; the creature faces −Y. Used by expectations, rig checks, terrain and exported files. |
| Part frame | +Y up, +Z forward, origin at the mount. Paired parts are authored on +X. |
| `u` | Position along the spine, 0 at the first ring and 1 at the last. |
| `theta` | Degrees around the spine: 0 = +X side, 90 = top, −90 = belly. On an upright spine, −90 faces forward. Estimate it with `pf surface RECIPE X Y Z`. |
| Part ID vs UID | A part ID (`eye_camera`) names a catalog family. A UID (`eye`) names one instance in a recipe. Edit an instance through its UID, which keeps its mounted children attached. |
| `bend_deg` | `[min, max]` angle between the two spans at an inner joint. 0 is straight, positive bends toward the joint's rest-bend side, about `bend_axis` in the limb frame. `ball` and `hydrostatic` joints bend any way: `[0, max]`. |
| State | A limb's pose for `stand`, `move`, `stowed`, `air` or `water`: `"rest"`, another state's name, or `{"bend": [...]}` with one angle per inner joint. |
| `stance` | How a foot rolls: `plantigrade` (heel then toe), `digitigrade` (toe pads), `unguligrade` (tip), `knuckle`, `point`. A foot's `contacts` are its `heel`, `sole` and `toe` points in tip space. |
| Hinge role | `jaw` opens for mouth actions, `grip` grasps, `fin` strokes while swimming, `spine` rises when alert, `gill` breathes, `eye` looks, `lure` twitches. |

## The recipe

A recipe is a versioned JSON file with a spine, limbs, parts and shape controls. The editor, the AI loop and `pf apply` all change it through `globberator/ops.py`. Normalization (`pf normalize`, and every command that loads a recipe) clamps values into the library's ranges, enforces placement rules and prints a warning for every change.

- **Spine:** rings `{y, z, w, h}`, rear to front. `w` and `h` are each ring's half-width and half-depth.
- **Limbs:** a joint chain (`segments`, `radii`) at `u`, `theta`, with an optional `tip` part (foot, hand, claw, fin). The tip sets the limb's animation role. `family` uses a library limb's chain. `motion: "tail"` makes the chain flexible.
- **Parts:** a part ID with `params`, placed at `u`, `theta`, `offset`, `rot` (degrees) and `scale`. `on` hosts a part on a limb UID, or a nose pad on a muzzle UID.

Placement rules:

- Off-midline instances get a mirrored twin. Set `"mirror": false` to keep only the authored side.
- `bend_limits` on a limb overrides `bend_deg` for that asset: one `[min, max]` or `null` per inner joint, counted outward from the host. Never edit part files.
- `root_blend` (0 to 1) controls how a limb with its own segments joins the body.
- Limb segments are visible geometry. Give a limb the segments the reference shows, at the thickness it shows; do not add a leg the reference lacks. When the reference shows a limb that continues smoothly into the body (a flipper or a fleshy short limb), use metaball construction and shape that continuation with the limb's segments and radii, so the field blends it into the body wall, rather than hiding a chain and mounting a tip on it. Set the body's height from the reference first, then size the limbs to reach the ground from it.
- A tip with a `foot` socket bears weight: its limb steps and plants in locomotion, bending at the limb's joints. A paddle-only tip does not. `pf describe --part ID` lists a tip's socket kinds.
- Move an instance with `set_limb` or `set_part` and a new `u`. Refit the floor after limb edits with `{"op": "reground"}`.
- Version 1 and 2 recipes migrate on load. Replacement tips saved in old recipes at a different size may need a `tip_params.size` adjustment.

## Shapes

Every part, stock or authored, goes through one loop: get a shape with `pf part`, change it, preview it with `pf part`, place it with `pf attach`, and revise it later through its UID.

A shape file holds one part's or one limb's local geometry, with no placement. A part uses `{"part", "params"}`. A limb uses `{"segments", "radii", "tip", "tip_params"}`. A library limb also accepts `{"family", "params"}`. Recipes can define named templates under `shapes`; normalization expands them into independent instances.

```sh
pf part PART_ID --out DIR                          # a stock part's shape in DIR/shape.json, rendered
pf part RECIPE --uid LIMB_UID --out DIR            # extract one fitted instance instead
pf part DIR/shape.json --out DIR2                  # preview an edited shape (controls, segments, radii)
pf part PART_ID --edit-geometry NEW_ID --out BUILD # author geometry: see Build a local part
pf attach RECIPE DIR2/shape.json --uid NEW_UID --u U --theta THETA --out NEXT.json
pf library --part PART_ID --out DIR                # a part's default GLB
```

`pf apply` ops and `pf attach` shapes can be given inline (`pf apply RECIPE '[{"op":"reground"}]' --out NEXT.json`) or as file paths. `attach` embeds a normalized copy of the shape, so later edits to the file have no effect. To revise a fitted instance, apply `set_limb` or `set_part` to its UID.

## Wrist and ankle sockets

A socket sits at a limb's final joint. Its radius is the terminal chain radius after family size and instance scale. In tip space, +Z points toward the digits and −Y points out through the sole or palm.

- `pf describe --part ID` lists a tip's accepted socket kinds and reference radius. A socket-bearing limb lists its `compatible_tips`, and each tip lists its `compatible_families`.
- `tip_params.size: 1` gives the nominal fit: the sculpt scales by socket radius ÷ reference radius. Changing the size changes the distal dimensions and keeps the seat.
- Omit `tip` to use the family's default tip. `"tip": ""` leaves the socket bare.
- A custom chain can declare its frame: `"socket": {"kind": "foot", "forward": [0,0,1], "normal": [0,-1,0]}`. Without one, a foot gets a level frame and a hand follows the chain's last span.
- **Knuckle walking:** mount `hand_basic` and set `tip_params.knuckle_walk: 1`. A fully folded hand within reach of the floor joins the gait's support schedule.
- Mirroring reflects the whole fitted assembly once, including hinge pivots and axes.

## Construction modes

| Mode | Recipe field | Use for |
| --- | --- | --- |
| Solid | `"construction": "solid"` (default for new recipes) | Most creatures. Rigid torso, each part follows one bone. Library limbs bend near their joints; segment chains are tapered overlapping spans. |
| Metaball | `"construction": "metaball"` | Soft continuous skin: swimmers, fliers, soft bodies, and limbs that blend into the body. Body and limb chains fuse into one surface; parts keep their own geometry unless a region is marked `field`. |
| Skin | no `construction` field | Voxel-fused skin. Use when the body itself must undulate, as in legless creatures. |

## Find and fit parts

```sh
pf search "gill cover"
pf search --category locomotion --function swim --host body
pf describe --part hinged_gill_cover
```

Each search result includes a description, host, function, attachment type, thumbnail path, the closest families and how they differ, and a `shape` object ready for `pf part` or `pf attach`. An empty result means no family matched every term. Try fewer terms, or build the feature locally.

Choose a fit route:

| Route | When |
| --- | --- |
| Stock part | Its form and articulation match the target |
| Adapt the instance | Its placement, scale or controls can reach the target. Keep the UID. |
| Local shape or limb chain | The joint layout or form differs. Attach it like any shape; the builder supplies its bones and weights. |
| New sculpt or driver code | No shape can express it. Use a private runtime ([custom motion](custom-motion.md#set-up)). |

Part files in `globberator/data/parts/<id>.json` ship read-only. Fit parts through recipe controls and `bend_limits`, never by editing a part file. Adding or changing a library part is a development change: see [research](../research/README.md).

## Build a local part

Build one when no stock part reaches the reference silhouette through its placement, orientation, scale or shape controls. A stock part adjusted to match is fine if it seats on its host and passes every check; one that only passes because it was turned to dodge a check is not.

- **Different joint layout only** (the right form, wrong chain): write a local limb shape with your own `segments` and `radii`, preview it with `pf part`, and attach it as in [Shapes](#shapes). The builder supplies bones and weights.
- **New geometry** (a form no part or control reaches): author it with `pf part`.
  1. `pf part PART_ID --edit-geometry NEW_ID --out BUILD`, where BUILD is the folder that holds the recipe and PART_ID is the part that mounts the way the new one should (same host, socket kind, joints). It writes `BUILD/local_parts/NEW_ID.py`, holding that part's generator `build(g, p)` and its controls in `PART`, and `BUILD/NEW_ID.shape.json`. Add `--blank` to start from a placeholder body instead of the copied geometry.
  2. Edit `build` and `PART["params"]` to reach the reference form. To fuse the part into a metaball body as one continuous surface, add `"regions": {"skin": "field"}` to `PART`: each shape in that slot joins the body's field (long shapes as several ellipsoids). Put crisp details (nails, teeth, eyes) in another slot (`g.slot("nail")`) so they keep their edges. Check the fused result through motion: `pf audit` reports skin strain. The part keeps the source part's mount, socket, bones and motion data, so keep its slots (`g.slot`), finish (`g.setup`), root position and orientation.
  3. Preview it with `pf part BUILD/NEW_ID.shape.json --out BUILD/preview` until it matches.
  4. Fit it like any part: `pf attach` with its shape, or `set_limb` with `"tip": NEW_ID` on a limb.

  Every command that reads a recipe, shape or `.blend` in BUILD, or a folder below it, loads `BUILD/local_parts/`. Editing a local part the recipe uses makes its review stale. `pf build` copies the local parts a recipe uses into `OUT/local_parts/` beside the exports. `pf describe --part NEW_ID --near BUILD` describes it.
- **New builder or rig code** (a change no part file can express): use a private runtime ([custom motion: set up](custom-motion.md#set-up)).

Authoring a local part is not editing library part files: the library file is unchanged. A part meant for the shared library follows the [research guide](../research/README.md).
