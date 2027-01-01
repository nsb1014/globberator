---
name: globberator-shape
description: Build or refine 3D geometry, silhouette, proportions, attachments, surface detail and materials with Globberator. Use for modeling creatures, characters, wings, props or imported geometry, not diagnosing a motion fault.
---

# Shape

The intended silhouette and how forms meet matter more than the generator used. A body, limbs and parts can combine representations:

- Generated chains or sections give related cross-sections and articulated structure; independently placed parts on authored joints give freer shapes and explicit relationships.
- Continuous clay can blend forms into an organic join, but nearby surfaces may fuse or lose contrast. Separate surfaces preserve boundaries and layers, but their seams, gaps and overlaps become visible as they move.
- A kept mesh or thin plate can preserve crisp geometry or fine detail; locally finer clay can retain carved or blended details at a cost. Baked material detail improves appearance, not silhouette.
- Local sculpting can alter a surface without changing the whole design; a cage can alter larger proportions and may also change where attachments and joints land.

For representation and exact fields, use `describe --generators`, `describe --part ID` or `describe --field PATH` (e.g. `limbs.surface`, `parts.params`, `clay.detail`, `material`). Geometry-only import and preserving an outside asset's rig/motion are different tasks; `help import` and `help glb convert` clarify the options.

Choose seams, detail and material based on the brief. Complementary colored views reveal whether the forms read well; bent poses and lower detail levels expose joins and small features that a rest silhouette can hide.
