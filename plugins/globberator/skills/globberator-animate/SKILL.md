---
name: globberator-animate
description: Make a 3D creature move with Globberator, including walks, flight, attacks, idles, grips and trailing parts.
---

# Animate

Clip names do not create movement. The rig defines available bones and limits. Direct tracks and holds do not automatically add body response to limb motion. Author the body's movement too when it matters; an explicit support schedule coordinates body and feet. An existing authored clip can be edited locally; geometry-only GLB import does not transfer clips.

- Use direct tracks or coordinated poses for deliberate gestures and attacks. For a planted step, use explicit foot targets or a support schedule. Transfer body weight over the support and alternate swing and stance. Flight or glide needs a different contact plan. See `motion-controls`, `holds`, `walks`, `gaits`, `glides` and `balance`.
- A hold solves an explicit grip/contact position (and optional facing), within joint limits; independent tracks define timing directly but do not enforce contact. Holds do not avoid clipping or close fingers. `motion-ops` and `swing` provide other edit/bake controls.
- Secondary movement and interaction have different controls:

  | What you want | Option | Limitation |
  | --- | --- | --- |
  | Coordinated joints/shapes/rows | `drivers` | No limit or collision solver. |
  | Follow-through | `loose`, dynamics | Respond to carrier motion; sampled contact. |
  | Local compression | `soft`, `pads` | Not general tissue or cloth simulation. |
  | Medium loads and scene contact | `fluid`, `motion-environment` | Fluid estimates loads without generating motion. |

- `motion-fit` supports mapped image/3D observations and BVH, C3D and GLB adapters. Explicit axes, units, identity, time and correspondence are required; sparse or unreachable observations can leave residuals. Low residual does not prove natural motion.
- In a finished clip, the body's motion and the limbs' motion explain each other, and loose ends such as antennae and tails react to what carries them. Intermediate poses, normal playback, joint coordination, support, silhouette and contact are evidence of that result; a collision score is not a reason to shrink the intended anatomy.

The relevant technical guide sections give exact fields and examples; review-fix covers diagnosis.
