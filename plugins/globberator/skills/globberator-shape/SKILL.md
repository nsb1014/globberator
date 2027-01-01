---
name: globberator-shape
description: Use when modeling or refining geometry, proportions, wings, attachments or surface detail, not diagnosing motion.
---

# Shape

Pick the steps that fit this asset; these are available routes, not a required sequence. Keep the brief, silhouette and chosen representation central.

1. **Establish the form.** `globberator new --out base.json` is an option for a new asset; `globberator describe RECIPE` reveals an existing recipe's structure. Choose the large forms and proportions.
2. **Choose representations.** `globberator describe --generators` and `globberator describe --part ID` show available geometry. Chains/sections give related cross-sections; parts on authored joints give freer shapes. `globberator describe --field limbs.surface` explains joined and separate surfaces. Joined clay can blend organically or fuse; separate pieces preserve boundaries but may open or overlap.
3. **Place and preview.** Author the actual geometry and mounts, using `globberator describe --field parts.params` or `globberator help apply` for precise fields and edit syntax. `globberator try RECIPE --views side,front,top` draws edits from complementary angles; pass an ops file if useful.
4. **Resolve detail selectively.** `globberator describe --field clay.detail` and `globberator describe --field material` explain local resolution and baked appearance. A kept mesh or thin plate can preserve crisp geometry; finer clay can preserve carved details at a cost. `globberator try RECIPE --fine --views side,front` shows whether the actual detail survives.
5. **Review the intended output.** `globberator keep RECIPE` saves an exact export; `globberator lod review FILE.glb --out DIR` compares its detail levels. Bent poses and other colored views can reveal seams a rest silhouette hides.

**Mistakes to avoid**
- Treating baked material detail as geometry, or a good fine-resolution silhouette as proof that smaller features survive lower LODs.
- Blending away a deliberate boundary or separating a form without considering its moving seam.
- Expecting geometry-only import to preserve external rigging/motion; `globberator help import` and `globberator help glb convert` distinguish these tasks.
