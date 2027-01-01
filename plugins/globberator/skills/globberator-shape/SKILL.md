---
name: globberator-shape
description: Author or edit geometry, proportions, surfaces, appearance, attachments, shape detail and posed continuity. Use when modeling or refining geometry, proportions, wings, attachments or surface detail.
---

# Shape

Geometry representations, material, and preview behavior.

- **New or existing geometry.** `globberator new --out RECIPE.json` is an option for a new asset; `globberator describe RECIPE` reveals an existing recipe's structure.
- **Geometry representations.** `globberator describe --generators` and `globberator describe --part ID` show available geometry. Chains/sections define related cross-sections; parts attached to authored joints have their own geometry. `globberator describe --field limbs.surface` explains shared shells and separate surfaces.
- **Geometry edits and preview.** `globberator describe --field parts.params` gives exact geometry fields; `globberator help apply` gives edit syntax. `globberator try RECIPE --views VIEWS` draws the recipe from multiple angles; an optional ops file previews edits.
- **Detail controls.** `globberator describe --field clay.detail` and `globberator describe --field material` explain local resolution and baked appearance. A kept mesh retains its geometry; a thin plate has a defined surface. Finer clay samples smaller detail and costs more work. `globberator try RECIPE --fine --views VIEWS` shows whether the actual detail survives.
- **Saved geometry and LODs.** `globberator keep RECIPE` saves an exact export; `globberator lod review FILE.glb --out DIR` compares its detail levels. Bent poses and other colored views can reveal seams a rest silhouette hides.

**Result distinctions**
- Baked material detail is not geometry; the fine-resolution silhouette does not establish that features survive lower LODs.
- `joined` and `continuous` share the host shell; skin across the root stretches, and nearby clay can fuse at rest. `independent` has a separate surface without cross-root skin stretch; a moving gap or overlap can appear.
- Geometry-only import does not preserve external rigging/motion; `globberator help import` and `globberator help glb convert` distinguish these tasks.
