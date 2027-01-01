---
name: globberator-rig
description: Use when building or refining bones, joint limits, contact markers, pivots or skin weights for an actual rig.
---

# Rig

Choose the useful steps for the actual joints, shape and intended motion; do not change an unrelated rig just to follow this route.

1. **Identify the rig.** `globberator describe --motion RECIPE` lists actual bones, ranges, limbs and contacts. `globberator rig inspect RECIPE --out DIR --map-only` locates joints and resolved range status on the asset.
2. **Place joints and declare authority.** `globberator help rig edit` distinguishes moving construction geometry from moving only a pivot. `globberator describe --field rig.constraints` and `globberator describe --field limbs.articulation` give exact limits. Use the axes and ranges the anatomy needs; construction edits may alter proportions, pivot edits can preserve them.
3. **Consider real contacts and reach.** `globberator describe --field skeleton.joints.contacts` gives explicit markers for custom support chains. `globberator help rig reach` explains the target file; `globberator rig reach RECIPE --spec TARGETS.json` measures what a selected chain can reach.
4. **Check bends and attachment.** `globberator help rig pose`, then `globberator rig pose RECIPE --spec POSES.json --out DIR` displays intended bends and skin behavior. `globberator describe --skin` and `globberator describe --field skin.paint` explain weight controls. Choose transfer, diffusion or local painting according to which actual influences need changing.
5. **Observe the relevant movement.** `globberator try RECIPE --clip NAME --views side,front,top` helps reveal moving attachment and skin behavior. On the export, `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` can check support and hinge behavior, and `globberator motion deform FILE.glb --clips NAME` measures deformation.

**Mistakes to avoid**
- Widening authentic joint limits merely to reach a target instead of addressing the pose or path.
- Treating fused rest clay as a skin-weight problem: weights alone cannot separate it. Joined and separate surfaces have different moving seams.
- Assuming a socket or bone name proves foot contact; declare and measure actual markers. A reachable pose is not automatically natural or clean.
