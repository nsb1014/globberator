---
name: globberator-match-reference
description: Compare geometry, material appearance, movement, proportions or landmarks with supplied views, photos or captured motion. Use when matching an asset or clip to photos, measured proportions, calibrated views or captured motion.
---

# Match reference

Visual and measured comparison of supplied evidence.

- **Views and motion.** `globberator help render` describes stills; `globberator help video` describes playback. Comparable camera angles, sample timing and scale support visual comparison independently of fitted coordinates.
- **Reference measurements and calibration.** `globberator help reference measure` explains the image input. `globberator reference measure --spec MEASURE.json` measures projected proportions and landmarks. `globberator help reference lock manifest` and `globberator help reference lock calibration` describe the lock inputs; `globberator reference lock MANIFEST.json --recipe RECIPE --out LOCK.json` establishes calibration (an existing GLB is also accepted).
- **Measured comparison.** `globberator reference compare RECIPE --lock LOCK.json --out DIR` compares outlines, landmarks and measured regions. `globberator reference compare --glb FILE.glb --lock LOCK.json --against BEFORE_COMPARISON.json --out DIR` reuses the coordinate frame to compare candidates.
- **Observed points and overlays.** `globberator help rig fit` and `globberator help motion fit` define skeletal landmark and joint-motion inputs. `globberator reference overlay --fit FIT_REPORT.json --image VIEW.png --view NAME --out OUTPUT.png` displays saved fitted points on the source image. Held-out views or samples are separate evidence.

**Measurement scope**
- A single image underdetermines hidden depth; unobserved points remain unmeasured.
- Changing calibration changes the coordinate frame. Measurements from different frames are not directly comparable.
- Landmark residuals describe selected coordinates, not likeness or natural movement.
