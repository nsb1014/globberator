---
name: globberator-match-reference
description: Use when matching a creature or clip to supplied photos, measurements, calibrated views or captured motion.
---

# Match reference

Use the steps relevant to the evidence supplied; do not force an unseen shape or camera to match an invented reference.

1. **Identify what is measurable.** `globberator help reference measure` explains image input; `globberator reference measure --spec MEASURE.json` measures projected proportions and landmarks. Complementary views and measured scale constrain depth; one silhouette cannot.
2. **Lock comparable views when available.** `globberator help reference lock manifest` and `globberator help reference lock calibration` describe the manifest. `globberator reference lock MANIFEST.json --recipe RECIPE --out LOCK.json` establishes calibration once (use `--glb FILE.glb` for an existing export).
3. **Find discrepancies.** `globberator reference compare RECIPE --lock LOCK.json --out DIR` compares outline, landmarks and regions. Match the visible proportions and style; leave unobserved anatomy as an author choice.
4. **Choose the suitable fit.** For skeletal landmarks, `globberator help rig fit` and `globberator rig fit RECIPE --spec FIT.json --out DIR`; for observed joint motion, `globberator help motion fit` and `globberator motion fit RECIPE --observations OBS.json --out DIR`. The capture adapters have their own help. These constrain selected coordinates, not every artistic choice.
5. **Compare the actual candidate.** `globberator reference compare --glb FILE.glb --lock LOCK.json --against BEFORE_COMPARISON.json --out DIR` reuses the calibration. `globberator reference overlay --fit FIT_REPORT.json --image VIEW.png --view NAME --out annotated.png` can show saved fit landmarks against their source image. Compare a held-out view or sample when available and use colored actual views or playback too.

**Mistakes to avoid**
- Inferring exact hidden depth from a single image, or inventing missing observations.
- Changing the camera between candidates to improve a score. Keep calibration and reference intent fixed.
- Treating low landmark residuals as proof of visual likeness or natural motion. Report missing or conflicting evidence.
