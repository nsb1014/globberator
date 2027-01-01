---
name: globberator-rig
description: Build or refine Globberator bones, custom joint chains, joint limits, contact markers and skin weights. Use for articulation, pivot placement, weight bleed, and rigging appendages, not for a simple syntax lookup.
---

# Rig

Joint placement, motion authority and surface attachment are distinct choices. Put pivots and axes where the intended parts should really bend; declare ranges that express the rig's intended authority, not just angles that make one pose pass. Moving a construction joint may change the shape; moving a pivot can preserve the rest form.

A joined surface can deform continuously through a joint, while separate rigid pieces can retain their shape and reveal an opening or overlap. A fused rest surface and unintended influence from another bone can look similar in a bent pose; weight changes alone cannot separate fused clay. Transfer, diffusion and local weight painting are different ways to redistribute influence; keep the intended attachment stable while testing the motion it needs.

A custom support needs an actual chain and declared contact points. An ordinary socket or bone name is not evidence of a planted sole. A reach result within limits is useful evidence, not proof of natural movement or clean skin.

Use `describe --motion RECIPE`, `help rig inspect`, `help rig pose` and exact fields such as `rig.constraints`, `skeleton.joints.contacts`, `limbs.articulation` and `skin.paint` as needed. Look at binds and intended bends, including other sides and attachments. The right rig lets related forms move together without unexplained stretching, sliding pivots or rigid-looking seams.
