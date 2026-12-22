# Architecture

The Rust engine in [`rust/`](../rust/README.md) builds, rigs, animates, checks
and exports a creature from a recipe. Blender takes over after a
[verified handoff](local-handoff.md) for detail work and animation cleanup.

```
reference ─► pf rust (recipe ─► parts ─► rig ─► clips) ─► game GLB, review MP4
                                   │
                                   └─► pf rust handoff ─► dense GLB ─► Blender scene
                                                                        │
                                       detail work, animation cleanup ◄─┘
                                                                        │
                                                    pf ship --exact ─► edited GLB
```

A model made elsewhere can join a recipe through
[`pf rust import`](../rust/docs/import.md).

## Principles

- **The recipe is the product.** A recipe is small, versioned, readable JSON. The same recipe always builds the same creature.
- **Standard assets.** Exports are skinned glTF with baked clips, so any engine or tool that reads glTF can use them.

## Blender side

The Python package `globberator/` runs behind `pf.py`:

| Area | Modules |
| --- | --- |
| Launch the engine | `local_engine.py` |
| Open, compare and verify a GLB | `glb.py`, `glb_compare.py`, `glb_import.py`, `glb_import_blender.py` |
| Additive animation controls | `handoff_controls.py` |
| Export, view and author clips | `toolkit.py`, `baker.py` |
| Audit | `asset_audit.py`, `deformation.py`, `surface_strain.py`, `findings.py`, `pose_probes.py`, `asset_validation.py`, `terrain.py` |

The engine's crates are described in the [Rust engine guide](../rust/README.md).
