---
name: globberator-match-reference
description: Use when matching a creature or clip to supplied photos, measurements, calibrated views or captured motion.
---

# Match reference

These are optional routes for measuring and comparing supplied evidence. Unobserved geometry is not measured.

1. **Identify what is measurable.** `globberator help reference measure` explains image input; `globberator reference measure --spec MEASURE.json` measures projected proportions and landmarks. Complementary views and measured scale constrain depth; one silhouette cannot.
2. **Lock comparable views when available.** `globberator help reference lock manifest` and `globberator help reference lock calibration` describe the manifest. `globberator reference lock MANIFEST.json --recipe RECIPE --out LOCK.json` establishes calibration once (use `--glb FILE.glb` for an existing export).
3. **Find discrepancies.** `globberator reference compare RECIPE --lock LOCK.json --out DIR` compares outline, landmarks and regions where measurements are available; unobserved anatomy is unconstrained.
4. **Fit inputs.** For skeletal landmarks, `globberator help rig fit` and `globberator rig fit RECIPE --spec FIT.json --out DIR`; for observed joint motion, `globberator help motion fit` and `globberator motion fit RECIPE --observations OBS.json --out DIR`. The capture adapters have their own help. These constrain selected coordinates, not every artistic choice.
5. **Compare the actual candidate.** `globberator reference compare --glb FILE.glb --lock LOCK.json --against BEFORE_COMPARISON.json --out DIR` reuses the calibration. `globberator reference overlay --fit FIT_REPORT.json --image VIEW.png --view NAME --out annotated.png` can show saved fit landmarks against their source image. A held-out view or sample measures behavior beyond fitted observations. Colored views and playback reveal visible differences beyond the fitted coordinates.

**Result distinctions**
- A single image underdetermines hidden depth, and unobserved points do not establish a measurement.
- Changing calibration changes the coordinate frame, so scores from differently calibrated observations are not directly comparable.
- Low landmark residuals do not prove visual likeness or natural motion; missing or conflicting observations limit the comparison.
