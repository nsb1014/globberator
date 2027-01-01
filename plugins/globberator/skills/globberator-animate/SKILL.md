---
name: globberator-animate
description: Use when authoring or changing walks, flight, swimming, gestures, grips, footfall timing or secondary movement.
---

# Animate

Authored motion, contacts, and measured playback.

- **Resolved rig.** `globberator describe --motion RECIPE` gives joint limits, limb chains and contact locations. A symmetric range of ±100° accepts bends in either direction.
- **Travel, tracks and contacts.** `globberator describe --field motion.clips.rootMotion`, `globberator describe --field motion.clips.ops.hold` and `globberator describe --field motion.clips.ops.plant` explain the exact forms. Root motion specifies scene travel; tracks specify timed poses. Holds steer points within joint authority; plant/release verifies the baked contact rather than moving the foot.
- **Authored paths.** `globberator try RECIPE --clip NAME --views VIEWS --paths LIMB` shows the authored paths. The views expose relative body and limb motion, support timing and the loop seam.
- **Export and motion evidence.** `globberator build RECIPE --clips NAME --out DIR` makes the export. `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` gives measured support, crossing and hinge evidence.
- **Playback.** `globberator help video` describes recording options. Video records at real speed; the seconds option controls recording duration, including repeated cycles of a loop. Views reveal movement that a still image cannot.

**Value forms**
- Root travel: `[[SECONDS, X, Y, Z, YAW_DEGREES], ...]`. Bone rotation/translation keys: `[[SECONDS, X, Y, Z], ...]`; scalar track keys: `[[SECONDS, VALUE], ...]`.
- A timed hold target has `"at": [[SECONDS, X, Y, Z], ...]`; plant/release times have `"at": SECONDS`. The field facts define frame, units, limits and other target forms.

**Result distinctions**
- Reached holds do not determine body motion, ground contact or mesh clearance.
- A terminal target at y=0 positions its origin, not its sole. `motion.holdOutOfReach` reports a missed goal.
