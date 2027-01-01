---
name: globberator-shape
description: Use when modeling or refining geometry, proportions, wings, attachments or surface detail, not diagnosing motion.
---

# Shape

These are optional routes for geometry work; the author determines the form, representation and order.

1. **New or existing geometry.** `globberator new --out base.json` is an option for a new asset; `globberator describe RECIPE` reveals an existing recipe's structure.
2. **Geometry representations.** `globberator describe --generators` and `globberator describe --part ID` show available geometry. Chains/sections define related cross-sections; parts attached to authored joints have their own geometry. `globberator describe --field limbs.surface` explains shared shells and separate surfaces.
3. **Geometry edits and preview.** `globberator describe --field parts.params` gives exact geometry fields; `globberator help apply` gives edit syntax. `globberator try RECIPE --views side,front,top` draws the recipe from multiple angles; an optional ops file previews edits.
4. **Detail controls.** `globberator describe --field clay.detail` and `globberator describe --field material` explain local resolution and baked appearance. A kept mesh retains its geometry; a thin plate has a defined surface. Finer clay samples smaller detail and costs more work. `globberator try RECIPE --fine --views side,front` shows whether the actual detail survives.
5. **Review the intended output.** `globberator keep RECIPE` saves an exact export; `globberator lod review FILE.glb --out DIR` compares its detail levels. Bent poses and other colored views can reveal seams a rest silhouette hides.

**Mistakes to avoid**
- Treating baked material detail as geometry, or a good fine-resolution silhouette as proof that smaller features survive lower LODs.
- `joined` and `continuous` share the host shell; skin across the root stretches, and nearby clay can fuse at rest. `independent` has a separate surface without cross-root skin stretch; a moving gap or overlap can appear.
- Expecting geometry-only import to preserve external rigging/motion; `globberator help import` and `globberator help glb convert` distinguish these tasks.
