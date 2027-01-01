---
name: globberator-rig
description: Use when building or refining bones, joint limits, contact markers, pivots or skin weights for an actual rig.
---

# Rig

These are optional routes for inspecting and editing the actual rig, not a prescribed joint design or sequence.

1. **Identify the rig.** `globberator describe --motion RECIPE` lists actual bones, ranges, limbs and contacts. `globberator rig inspect RECIPE --out DIR --map-only` locates joints and resolved range status on the asset.
2. **Construction, pivots and joint authority.** `globberator help rig edit` distinguishes moving construction geometry from moving only a pivot. `globberator describe --field rig.constraints` and `globberator describe --field limbs.articulation` give exact limits. Construction edits may alter proportions; pivot edits can move the turning point without changing the rest geometry. Declared axes and ranges constrain allowed movement.
3. **Contact markers and reach.** `globberator describe --field skeleton.joints.contacts` gives explicit markers for custom support chains. `globberator help rig reach` explains the target file; `globberator rig reach RECIPE --spec TARGETS.json` measures what a selected chain can reach.
4. **Check bends and attachment.** `globberator help rig pose`, then `globberator rig pose RECIPE --spec POSES.json --out DIR` displays intended bends and skin behavior. `globberator describe --skin` and `globberator describe --field skin.paint` explain weight controls. Transfer, diffusion and painting change bone influence; they do not change fused geometry.
5. **Observe the relevant movement.** `globberator try RECIPE --clip NAME --views side,front,top` helps reveal moving attachment and skin behavior. On the export, `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` can check support and hinge behavior, and `globberator motion deform FILE.glb --clips NAME` measures deformation.

**Result distinctions**
- Declared joint ranges determine what the range diagnostic considers allowed; a reachable pose is not proof of visual quality.
- Weights alone cannot separate fused rest clay. `joined` and `continuous` share the host shell: skin spans and stretches across a joined root, and nearby clay can fuse at rest. `independent` has a separate shell; no skin stretches across the root, and a moving gap or overlap can appear.
- A socket or bone name is not proof of foot contact; support measurement uses actual contact locations.
