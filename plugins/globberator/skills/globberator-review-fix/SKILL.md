---
name: globberator-review-fix
description: Visually diagnose and refine Globberator 3D creatures or existing GLBs; find clipping, bad joints, foot drift, skin distortion or LOD loss, compare repairs, and deliver the exact reviewed asset. Use when asked to review or fix a model or animation.
---

Installed `guide`, `find`, `help`, `describe` (MCP or CLI) give version-matched reference. Work in the chosen writable project without widening file access. Select evidence for the brief, not a checklist.

**Look before measuring.** Draw the changed feature on its host from the reference angle and another angle at equal scale. Compare silhouette, proportions, both joins and underside. Crop contact without losing whole-body context. Use coarse for iteration, fine for detail, and compare if ambiguous. Inspect motion extremes and adjacent frames, then play at real speed across the loop seam. `try --paths` shows trajectories; `--clock` compares timing. Stills, matching endpoints and checks don't prove good motion.

**Pick the diagnosis by symptom.**

| What looks wrong | Start with |
| --- | --- |
| Shape, joins, palette, missing LOD detail | Reference views and `render`. Use `lod review` on actual export; inspect shading, masks and distant seams/textures. |
| Suspected part overlap | Inspect for witnesses. `motion touch --list` names parts; measure named pairs at actual GLB detail levels. Full scan only if needed. |
| Feet sinking/sliding or wrong bend | `motion audit` with recipe, joint/foot views, `rig pose` or `rom` for limits. |
| Skin pinch/tear or flattened joint | `motion deform --diagnose`, weights, pivot and rest geometry; repeat region with `--like`. |
| External GLB | Render and play at real speed. Optional `check --glb`; verify complex materials/deformation in target viewer. |

**Repair the cause.** For rest anatomy, use globberator-shape; for pose or timing, [globberator-animate](../globberator-animate/SKILL.md). Don't sacrifice silhouette for a clipping score. Use soft/pads for compression, mend for local skin repair (form restores flattened shoulder/hip before adding detail). Clear repairs bounded joint motion, not path planning; inspect the candidate before applying. Intended folds and touches may be right; never declare intent to hide a fault. Use --like or compare views to verify repair and regressions. For optimization, start passing, fix design controls, vary a few plausible continuous controls, inspect rejected trials, held-out views and intermediate frames. Lower error can reduce important motion.

**Evidence and delivery.** No default editing checks. If a diagnostic would settle a question: clips after animation edits; ground after gait or foot edits; pieces after adding or moving parts; overlap for suspected contact after pose or shape edits; stretch after skin or motion edits; bend for shape or joint range. Uncertain, unmeasured and skipped aren't clearance. Keep final export; request named checks on that hash without re-export. Changes mean new keep. Open the exact kept GLB in a clean session; confirm parts, clip names and playback (idle, each movement speed, feeding/actions if applicable). Deliver exact saved files with `kept RECIPE --deliver DIR`, without rebuilding. Report visual and measured evidence, unresolved findings, failures and untested items. Ask about material unresolved choices or acceptance, not each edit. Only the user can override.

Use `guide TOPIC#SECTION` for relevant technical reference, not mandatory phases.
