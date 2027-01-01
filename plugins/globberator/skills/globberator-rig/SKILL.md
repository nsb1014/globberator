---
name: globberator-rig
description: Author or edit skeleton topology, pivots, joint ranges, bone influence, target reach and declared markers. Use when building or refining bones, joint limits, contact markers, pivots or skin weights.
---

# Rig

Rig structure and pose behavior.

- **Resolved rig.** `globberator describe --motion RECIPE` lists actual bones, ranges, limbs and markers. `globberator rig inspect RECIPE --out DIR --map-only` locates joints and resolved range status.
- **Pivots and joint authority.** `globberator help rig edit` distinguishes construction geometry from a pivot edit. `globberator describe --field rig.constraints` and `globberator describe --field limbs.articulation` give exact limits. Construction edits may change proportions; pivot edits can move the turning point without changing rest geometry.
- **Skin and pose.** `globberator describe --skin` and `globberator describe --field skin.paint` explain weight controls. Transfer, diffusion and painting change bone influence, not fused geometry. `globberator help rig pose` defines selected posed views, and `globberator rig pose RECIPE --spec POSES.json --out DIR` displays them.
- **Explicit targets and markers.** `globberator help rig reach` defines target inputs; `globberator rig reach RECIPE --spec TARGETS.json` measures what a selected chain can reach. `globberator describe --field skeleton.joints.contacts` defines authored contact markers separately from geometric or skeletal names.
- **Motion evidence.** `globberator try RECIPE --clip NAME --views VIEWS` displays timed poses. `globberator help render` describes colored measurements on the selected pose and mesh. `globberator motion deform FILE.glb --clips NAME` measures deformation.

**Geometry relations**
- `joined` and `continuous` share the host shell: skin spans and stretches across the root, and nearby clay can fuse at rest. `independent` has a separate shell without cross-root skin stretch; a moving gap or overlap can appear.
- Declared axes and ranges constrain motion. Reachability, skin continuity and actual contact are different measurements.
