# Architecture

Globberator has two builders. The Rust engine in [`rust/`](../rust/README.md)
is the default: it builds, rigs, animates, checks and exports a creature from a
Rust recipe. Blender takes over after a [verified handoff](local-handoff.md)
for detail work and animation cleanup. The optional Blender builder described
below remains for assets it built and for Blender recipes. The two builders use
different recipe formats and exchange assets only as GLB.

```
reference ─► pf rust (recipe ─► parts ─► rig ─► clips) ─► game GLB, review MP4
                                   │
                                   └─► pf rust handoff ─► dense GLB ─► Blender scene
                                                                        │
                                       detail work, animation cleanup ◄─┘
                                                                        │
                                                    pf ship --exact ─► edited GLB
```

The rest of this page describes the Python package and the Blender builder.
The engine's crates are described in the [Rust engine guide](../rust/README.md).

## Principles

- **The recipe is the product.** A recipe is small, versioned, readable JSON. The same recipe always builds the same creature.
- **One set of operations.** The editor and the AI loop both change recipes through `ops.py`. Neither writes mesh data.
- **The style lives in the library.** Matching a reference means choosing parts and controls within their ranges. Anything outside those ranges is outside the style.
- **Standard assets.** In the Blender builder, Blender assembles, fuses, rigs, weights, animates and exports. Exports are standard skinned glTF, FBX, USD or OBJ with baked clips, so any engine or tool that reads those formats can use them. Globberator is not tied to a particular engine.

## Data flow

```
reference image ─► ai/ ─┐
editor (ui.py) ─────────┼─► ops.py ─► recipe.json ─► recipe.normalize
CLI (cli.py) ───────────┘                                  │
                                                           ▼
                          catalog (parts) ─► builder ─► mesh + armature + weights
                                                           │
                         animator ─► baker ─► export (GLB, FBX, USD, OBJ, .blend)
```

## Modules

| Area | Modules |
| --- | --- |
| Recipe | `recipe.py` (format, normalization, limits), `ops.py` (operations), `placement.py` (symmetry and placement rules), `shapes.py` (local shape payloads), `spine.py` (spine curve), `review.py` (review identity) |
| Parts | `catalog.py` (every family, search, metadata), `kit.py` (sculpt primitives), `finish.py` (remesh, carve, smooth, decimate, clay material), `parts/` (part builders; `parts/regional/` holds the expanded families by body region), `data/` (read-only specs) |
| Build | `builder.py` (assembly, armature, weights), `solid.py` and `metaball.py` (construction modes) |
| Motion | `animator.py` (gaits, IK, behaviors, clips), `baker.py` (NLA actions), `deformation.py` (strain and contact checks) |
| Animation library | `animation_catalog.py` (deck loader), `animation_studies.py` and `animation_transitions.py` (sheet poses), `library_motion.py` (match and bake for a completed creature) |
| Output | `export.py`, `render.py` |
| Characters | `character.py` (humanoid brief compiler), `character_brief.py` (humanoid classification schema) |
| Validation | `asset_validation.py` (likeness and section gates) |
| Interfaces | `ui.py` (Blender editor), `cli.py` (`pf.py`), `ai/` (image loop) |

## Rig and roles

The skeleton is built during assembly from the spine, the limb joints and any bones that parts contribute, such as jaws, ears and tails. Skin weights are computed from the construction, never painted. A limb's tip part decides its role in animation: a foot makes it a leg, a hand an arm, a fin or paddle a swimmer, a wing a flier. Parts declare their behaviors: eyes look, jaws open, ears flop, wings flap.

## Data files

| File | Read by | Written by |
| --- | --- | --- |
| `globberator/data/part_library.json` | `parts/research.py` | Development only (research process) |
| `globberator/data/part_comparisons.json` | `catalog.py` | Development only |
| `globberator/data/parts/<id>.json` | `catalog.py` (`pf.py describe`), agents | Development only: `tools/part_json.py --write` for generated fields; `purpose`, `limits` and control descriptions by hand |
| `animation_library/decks/*.json` | `animation_catalog.py` | Development only; `tools/render_animation_library.py` regenerates the sheets and manifest |
| `library/thumbs/*.png` | `ui.py`, `pf.py search` | `pf.py thumbs` |

Nothing in normal use writes to these files.
