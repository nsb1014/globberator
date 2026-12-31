---
name: globberator-animate
description: Author or change recipe motion clips, contacts and secondary animation on a Globberator 3D creature for GLB export.
---

# Animate

Clip names do not create movement. The rig defines available bones and limits. An existing authored clip can be edited locally instead of replaced; geometry-only GLB import does not transfer clips.

- Use direct tracks or coordinated poses for deliberate gestures and attacks. For a planted step, use explicit foot targets or a support schedule. Transfer body weight over the support and alternate swing and stance. Flight or glide needs a different contact plan. See `motion-controls`, `holds`, `walks`, `gaits`, `glides` and `balance`.
- A hold solves an explicit grip/contact position (and optional facing), within joint limits; independent tracks define timing directly but do not enforce contact. Holds do not avoid clipping or close fingers. `motion-ops` and `swing` provide other edit/bake controls.
- Drivers coordinate multiple joints, shapes or row pieces but do not solve limits/collisions. Loose patches and explicit dynamics respond to carrier motion; they have sampled contact limitations. Soft/pads model localized compression, not general tissue or cloth. Fluid estimates loading without generating motion; environment tools describe scene contact. See `drivers`, `loose`, `soft`, `fluid`, `motion-environment`.
- `motion-fit` supports mapped image/3D observations and BVH, C3D and GLB adapters. Explicit axes, units, identity, time and correspondence are required; sparse or unreachable observations can leave residuals. Low residual does not prove natural motion.
- In a finished clip, the body's motion and the limbs' motion explain each other, and loose ends such as antennae and tails react to what carries them. Intermediate poses, normal playback, joint coordination, support, silhouette and contact are evidence of that result; a collision score is not a reason to shrink the intended anatomy.

The relevant technical guide sections give exact fields and examples; review-fix covers diagnosis.
