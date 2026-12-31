---
name: globberator-animate
description: Author or edit 3D creature and GLB animation clips with Globberator, including locomotion, poses, contacts, fitted observations and secondary motion. Use for creating or changing motion; globberator-review-fix owns diagnosis.
---

# Animate

Choose controls by the motion you want, not the clip name. Names do not create movement. Inspect the rig before authoring motion on unfamiliar bones. Preserve its anatomy and intended range of motion. Keep imported clips when only a local edit is necessary.

- Use direct tracks or coordinated poses for deliberate gestures and attacks. For a planted step, use explicit foot targets or a support schedule. Transfer body weight over the support and alternate swing and stance. Flight or glide needs a different contact plan. See `motion-controls`, `holds`, `walks`, `gaits`, `glides` and `balance`.
- For grips and coordinated contact, author the relationship instead of chasing intersections with independent tracks. Make local edits for specific clip changes. See `motion-ops`, `holds` and `swing`.
- For secondary motion, choose the appropriate control instead of combining several mechanisms by default. See `drivers`, `loose`, `soft`, `fluid` and `motion-environment`.
- For fitting measured motion, inspect source axes, units, identities and time range. Map correspondences explicitly. See `motion-fit` for image and 3D observations and BVH, C3D and GLB adapters. Residuals do not prove natural motion.
- Preview intermediate poses and normal playback from useful angles. Check joint coordination, support, silhouette and contact. Fix the movement rather than shrinking the model to evade a collision. Use the review-fix skill for targeted diagnostics and evidence.

Load only the relevant guide sections for exact syntax, units, controls and examples. Open one with `globberator guide TOPIC`. These are alternatives, not a compulsory sequence.
