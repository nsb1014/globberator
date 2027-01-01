# Architecture

The Rust engine in [`rust/`](../rust/README.md) builds, rigs, animates, reviews
and exports a creature from a recipe. An optional
[verified handoff](local-handoff.md) supports further editing in Blender.

```
reference ─► globberator (recipe ─► parts ─► rig ─► clips) ─► game GLB, review MP4
                                   │
                                   └─► python3 blender_tools.py handoff
                                       └─► dense GLB ─► Blender scene
                                           └─► detail work, animation cleanup
                                               └─► python3 blender_tools.py ship --exact ─► edited GLB
```

A model made elsewhere can join a recipe through
`globberator import`.

## Principles

- **The recipe is the product.** It is small, readable JSON, and the same recipe always builds the same creature.
- **General tools, no parts library.** The engine first shipped finished parts. A stock wing flew well but
  couldn't fold, and a wing built from general tools did both. So a new need becomes a general tool. Parts worth reusing are
  saved in the project that needs them.
- **Edits name things.** An edit names a part, a place or a bone, never a vertex, so it survives a rebuild.
- **Looking and measuring are separate.** Ordinary `try` and `render` do not scan for
  issues. The `--show` overlays display selected measurements; `keep` saves the
  version and exact export. File integrity is enforced before publication. Unmet declared targets remain
  measured evidence, not a refusal or a verdict about appearance or movement.
- **Everything is baked.** Contact, soft skin, springs and holds are worked out when a clip is built, and repeat exactly.
  The game plays joints and morph targets, which any glTF player supports.
- **Nothing is on by default.** A recipe that doesn't use a feature builds the same file as before.

## Why some tools work as they do

| Tool | Reason |
| --- | --- |
| Resting on the ground | A morph is applied before the joints bend the skin, so on a tilted body its push isn't straight up. Every key is solved on the final posed skin. |
| Soft skin | The dent is worked out for each place and key, then a few keys' dents are kept as shapes. A fixed grid of dents left a hollow round the limb and took many times more shapes. |
| Mending | Skin is relaxed towards its form at rest from small bends up. From the full bend alone it settles into folds. |
| Rings round a joint | Each ring is a line of equal skin weight, so its points turn together. A detail level may drop a whole ring but not break one. Finer clay in the full mesh doesn't help here, because the smaller levels throw it away. |
| Loose skin | An area moves as one lump. Linked areas let a jolt travel, without a simulation. |
| Layers of feathers and scales | Lifting pieces apart isn't enough on a bending back. Pieces that follow each other must open about their roots. |
| Finding a tool | One table holds every action. Help, search, option checks and the MCP tools are made from it, so none can fall behind. The search matches words, the same way every time, with no model or network. |
| Swinging with weight | The body keeps to its clip and only the chosen parts are simulated, so nothing can fall over or drift from the animation. With `--held` the body hangs from what is held, and that is what keeps to the clip. Rapier solves the parts. A heavy body on light wrists takes it hundreds of rounds to agree on, so `gb-physics/src/hang.rs` solves those joints all at once. It runs when you ask, never in a build, and leaves ordinary keys. Rapier solves it, as it has joints with springs and limits, is written in Rust and gives the same answer each time. Small steps cost less than a second and keep the error under a fifth of a degree. What it may hit is named, as every pair costs time and most never meet. Those are simple convex shapes, and the skin of the saved clip is measured afterwards, so the shapes are never the proof. |
| What holds it up | Worked backwards from the finished clip, so nothing is simulated and nothing can drift: the weights move as they move, Newton's laws give the push that takes, and the skin on the ground gives what it can. Animators break balance on purpose, so it is a measurement you ask for and never a check. Each answer is a mean over a short time that grows with the creature, as an animator's keys jitter in ways that a body doesn't. |
| Folding | One value turns every joint, each over its own range and with its own delay, as animators rig a wing. |

## The order in a clip

Each step sees what the ones before it left. A later one never moves what an earlier one measured, except where it says so.

1. **Pose:** your authored tracks, drivers, `ops` and holds, planted feet, then corrections.
2. **Roots and loops:** glides put each limb's root on the body, then links close.
3. **Shapes that follow a bend,** with every turn final.
4. **Loose skin,** thrown by that motion.
5. **Soft skin,** pressed by where the limbs are now.
6. **Pads,** flattened by the ground.
7. **Grips are measured.** If the skin they hold has moved, the clip is posed once more with that known, and steps 2 to 6 run again.
   It happens once. What is still off is in the hold's report, which is always of the finished clip.

Mended shapes are made beforehand from a clip that you choose. They follow a joint in step 3, or have their own track in
that clip.

## Not supported

- **Keeping its balance.** The body does what its clip says. `motion balance` says whether that would stand, and changes nothing. Only parts named to `motion swing`, or a body that it holds by a hand or a foot, answer to weight. They pass
  through whatever `--hits` doesn't name, and what they do hit never gives way.
- **Pressure and friction.** A planted foot is held in place, whatever load `motion balance` finds on it. Only a swinging part has its pushes solved, against rigid shapes. Elsewhere, contact means that two surfaces meet or
  overlap, and that a recipe can say it is meant. It says nothing about how hard they press.
- **Proof that parts never touch.** Clips are measured at keys and between them, not at every instant. Fixes are worked out
  on the dense clay, so measure every detail level of the exported file before you deliver it.
- **Everything giving way at once.** Two grips in one dent change it for each other after both are solved, by about a hundredth of the
  body. A glide doesn't follow loose skin, and warns when a dent moves the skin under its root.
- **Skin that folds over and touches itself,** and a belly wrapped over an edge or a boulder.
- **A hinge on the first joint of an authored branch** isn't enforced.
- **Recipes from a GLB.** You can use a model as a shape, not turn it back into a recipe.
- **Materials that change over time,** such as drying. Make a wet and a dry version.
- **Left to Blender:** placing single vertices, retopology, freehand brushes, hair, cloth, fluid and final art renders. The engine draws its own
  review pictures and videos (`try`, `render`, `video`), so you don't need Blender to look at your work.

## Blender side

The Python package `globberator/` runs behind `blender_tools.py`:

| Area | Modules |
| --- | --- |
| Recipe-to-Blender handoff | `handoff_cli.py` |
| Open, compare and verify a GLB | `glb.py`, `glb_compare.py`, `glb_import.py`, `glb_import_blender.py` |
| Additive animation controls | `handoff_controls.py` |
| Inspect, refine and export existing Blender scenes | `toolkit.py`, `baker.py` |
| Audit | `asset_audit.py`, `deformation.py`, `surface_strain.py`, `findings.py`, `pose_probes.py`, `asset_validation.py`, `terrain.py` |

The engine's crates are described in the [Rust engine documentation](../rust/README.md).

## Format references

- BVH OFFSET conventions: [Blender 4.5 BVH exporter](https://github.com/blender/blender/blob/v4.5.0/scripts/addons_core/io_anim_bvh/export_bvh.py).
- C3D: [parameter section](https://www.c3d.org/HTML/Documents/theparametersection.htm), [header](https://www.c3d.org/HTML/Documents/theheadersection.htm), [integer point records](https://www.c3d.org/HTML/Documents/notesforprogrammersinteger3ddata.htm), [floating point records](https://www.c3d.org/HTML/Documents/notesforprogrammersfloatingpoint3ddata1.htm), and [POINT:FRAMES](https://www.c3d.org/HTML/Documents/pointframes1.htm).
- GLB/glTF motion observations: [glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html).
