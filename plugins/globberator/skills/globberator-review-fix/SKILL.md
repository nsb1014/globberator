---
name: globberator-review-fix
description: Visually diagnose and refine Globberator 3D creatures or existing GLBs; find clipping, bad joints, foot drift, skin distortion or LOD loss, compare repairs, and deliver the exact reviewed asset. Use when asked to review or fix a model or animation.
---

Use installed `guide`, `find`, `help`, `describe` (MCP or CLI) for version-matched reference. Work in the chosen writable project; don't widen file access. Select evidence for the brief, not a fixed sequence.

**Look before measuring.** Draw the changed feature on its host, reference angle and another angle at equal scale; compare silhouette, proportions, both joins and underside. Crop suspected contact without losing whole-body context. Coarse for iteration, fine for detail; compare if ambiguous. For motion inspect extremes and adjacent frames, then real-speed playback including loop seam; `try --paths` shows trajectories, `--clock` compares timing. Stills, matching endpoints and checks don't prove good motion. For large changes ask independent reviewer for supporting view/time.

**Pick the diagnosis by symptom.**

| What looks wrong | Start with |
| --- | --- |
| Shape, joins, palette, visible LOD loss | Reference views and `render`; `lod review` on actual export (look at shade as well as masks); distant seam/texture comparison |
| Suspected part overlap | `inspect` for representative witnesses, `motion touch --list` then named pairs and actual GLB LODs for depth/time; full scan only if needed |
| Feet sinking/sliding or wrong bend | `motion audit` with recipe, joint/foot views, `rig pose` or `rom` for limits |
| Skin pinch/tear or flattened joint | `motion deform --diagnose` and weight/pivot/rest-geometry review; use same region via `--like` |
| External GLB | Render/real-speed preview and optional `check --glb`; verify difficult material/deformation in target viewer |

**Repair the cause.** Wrong rest anatomy: globberator-shape. Wrong pose/timing: [globberator-animate](../globberator-animate/SKILL.md). Never sacrifice intended silhouette for a clipping score. Correct pose needing compression: soft/pads; localized skin repair: mend (form restores flattened shoulder/hip before adding detail). Clear is bounded joint repair, not path planning; inspect candidate before applying. Intended folds/touches may be right; never declare intent to hide a fault. Use `--like` or before/after views to check repair and regressions. Optimization: start passing, fix design controls, vary few plausible continuous controls, inspect rejected trials, held-out views and intermediate frames; lower error can reduce important motion.

**Evidence and delivery.** No default editing checks; request named diagnostics for material questions (ground after foot edit, pieces after adding parts). Coverage/witnesses: uncertain, unmeasured and skipped are not clearance. Keep final export; add named checks to that hash without re-export; changes mean new keep. Open exact kept GLB in clean session; confirm requested parts, clip names and playback (idle, each movement speed, feeding/actions if applicable). Deliver exact saved files via `kept RECIPE --deliver DIR`, never rebuild. Report visual/measurement evidence, unresolved, failures and untested. Ask user about material unresolved choices/acceptance, not each edit; only user can override.

Relevant installed guide topics: review, try, inspect, touch, motion-audit, clear, mend, check, check-glb, keep, optimize, project-standards. Use a topic/section as technical reference, not mandatory phases.
