---
name: globberator-rig
description: Set up or fix joints, bend limits and how skin follows bones on a 3D creature with Globberator.
---

# Rig decisions

- **Structure or pivot:** construction changes descendants and proportions; pivot editing changes only the joint center. Authored trees can branch, and measured fits constrain placement but depend on calibration and correspondence. See `rig-workflow`, `skeleton#edit-the-tree`, `rig-fit`.
- **Contact at rest:** shared-shell clay can fuse. `restFusion` reports skin shared beyond the intended root. Rest pose or geometry can leave a gap. `rootReach` defines planned joined length. `surface:continuous` blends along the embedded length. An independent shell has its own weights; seating is still a geometric concern. Clip stance can differ from rest. A straight chain without an explicit bend axis can lack a signed bend direction. See `rig-workflow#build-it-in-a-clear-pose`, `rig-controls#articulation`.
- **Skin versus shape:** connected transfer restricts weight candidates, diffusion follows edges, and paint can target specific influences. Weight edits cannot separate fused clay. `skinSpread` widens a shared bend band on generated `limbs` only, and may sink the limb; local form correction changes skin, not a pivot. See `rig-controls#refine-the-weights`, `limb-shape`, `mend`.
- **Motion range:** hinge, swing, free and fixed constraints represent different permitted motion; reach solves within bounds and can leave residuals. Custom support markers distinguish planted feet from ordinary sockets. See `skeleton#constraints`, `skeleton#mark-a-foot`.
- **Evidence:** isolated bends disclose weight, pivot and form faults but are not actual clips. A bounded optimization can preserve rest shape without establishing clip/contact quality. See `rig-pose#interpret-the-measurements`, `rig-optimize#read-the-results` and `motion-audit`.

The rig should retain intended form and attachment through the actual motion. Review-fix covers diagnosis and verification.
