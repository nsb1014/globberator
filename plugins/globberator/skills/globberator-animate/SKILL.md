---
name: globberator-animate
description: Author or edit 3D creature and GLB animation clips with Globberator, including locomotion, poses, contacts, fitted observations and secondary motion. Use for creating or changing motion; globberator-review-fix owns diagnosis.
---

# Animate

Choose controls by the motion you want, not by the clip name. Names do not create movement. Inspect the rig before authoring unfamiliar bones; retain its anatomy and intended range of motion. Imported clips need not be replaced if only a local edit is necessary.

- Direct tracks and coordinated poses suit deliberate gestures and attacks. For a planted step, use explicit foot targets or a support schedule; transfer body weight over the support and alternate swing/stance. A flight or glide needs a different contact plan. See `motion-controls`, `holds`, `walks`, `gaits`, `glides`, and `balance`.
- For grip and coordinated contact, author the relationship rather than chasing intersections with independent tracks. Use local motion edits for specific clip changes: `motion-ops`, `holds`, `swing`.
- For secondary motion, pick the appropriate control (drivers, loose parts, soft deformation, fluid or environment) rather than layering several mechanisms by default. See `drivers`, `loose`, `soft`, `fluid`, `motion-environment`.
- When fitting measured motion, inspect source axes, units, identities and time range; explicitly map correspondences. See `motion-fit` for image and 3D observations and BVH/C3D/GLB adapters. Residuals do not prove natural motion.
- Preview intermediate poses as well as normal playback from useful angles. Check joint coordination, support, silhouette and contact; fix the movement rather than shrinking the model to evade a collision. Use the review-fix skill for targeted diagnostics and evidence.

Load only the relevant guide sections for exact syntax, units, controls and examples. Open one with `globberator guide TOPIC`. These are alternatives, not a compulsory sequence.
