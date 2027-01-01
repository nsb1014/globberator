---
name: globberator-review-fix
description: Use when an existing asset has legs clipping the body, sinking or sliding feet, distorted joints, or playback or LOD faults.
---

# Review and fix

Choose evidence that addresses the reported fault; the following are optional, targeted routes. Preserve the actual brief, rig and unaffected assets.

1. **See the actual output.** `globberator render --glb FILE.glb --clip NAME --frames 4 --views side,front,top --out DIR` shows comparable color frames (omit clip for rest). Use revealing intermediate poses and close-up views as appropriate.
2. **Localize part contact.** `globberator motion touch FILE.glb --recipe RECIPE --between A,B --clips NAME --lod all --out DIR` measures a named pair and gives witness pictures. `globberator motion touch FILE.glb --list` helps identify parts. Other angles distinguish an intended seat from clipping.
3. **Choose the appropriate diagnostic.** `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` measures support drift, ground crossings and hinges, not part-to-part clipping. `globberator motion deform FILE.glb --clips NAME --bones BONE --recipe RECIPE --diagnose DIR` examines a skin problem. `globberator lod review FILE.glb --out DIR` compares lost detail. Run the tools that answer the question, not every optional check.
4. **Make a cause-directed edit.** `globberator help apply` explains exact edit operations; `globberator try RECIPE --clip NAME --views side,front,top` previews a local revision. Rest fusion may require shape work instead of paint; a moving overlap may need a rig or path change.
5. **Compare and deliver the reviewed artifact.** `globberator keep RECIPE` saves the exact export. Repeat the comparable views/times/LODs and relevant diagnosis on that file. `globberator video --glb FILE.glb --clips NAME --out review.mp4` reveals problems during real-speed motion. Say what remains unresolved.

**Mistakes to avoid**
- A favorable angle or smaller diagnostic number is not the requested improvement; compare equivalent actual views.
- Treating sampled or incomplete measurements as continuous clearance. Optional checks are not a substitute for review.
- Hiding an overlap by shrinking an unrelated part, relaxing authority, or degrading detail/texture/motion. Fix the actual cause or disclose limitations.
