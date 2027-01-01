---
name: globberator-review-fix
description: Use when an existing asset has legs clipping the body, sinking or sliding feet, distorted joints, or playback or LOD faults.
---

# Review and fix

These are optional routes for examining an existing asset and locating a reported fault. The brief defines the requested result.

1. **See the actual output.** `globberator render --glb FILE.glb --clip NAME --frames 4 --views side,front,top --out DIR` shows comparable color frames (omit clip for rest). Intermediate poses and close-up views reveal faults hidden by other frames or angles.
2. **Localize part contact.** `globberator motion touch FILE.glb --recipe RECIPE --between A,B --clips NAME --lod all --out DIR` measures a named pair and gives witness pictures. `globberator motion touch FILE.glb --list` helps identify parts. Other angles distinguish an intended seat from clipping.
3. **Distinguish diagnostics.** `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` measures support drift, ground crossings and hinges, not part-to-part clipping. `globberator motion deform FILE.glb --clips NAME --bones BONE --recipe RECIPE --diagnose DIR` examines a skin problem. `globberator lod review FILE.glb --out DIR` compares lost detail. Each measures a different phenomenon; none measures all aspects of the result.
4. **Preview changes.** `globberator help apply` explains exact edit operations; `globberator try RECIPE --clip NAME --views side,front,top` previews a local revision. Rest fusion is geometry connectivity, not something weight painting can separate. A moving overlap can arise from geometry, joint motion or paths.
5. **Compare and deliver the reviewed artifact.** `globberator keep RECIPE` saves the exact export. Repeat the comparable views/times/LODs and relevant diagnosis on that file. `globberator video --glb FILE.glb --clips NAME --out review.mp4` reveals problems during real-speed motion. Say what remains unresolved.

**Mistakes to avoid**
- Camera and sample timing change what is visible. A smaller diagnostic number alone does not establish the requested improvement; equivalent views allow comparison.
- Sampled or incomplete measurements do not establish continuous clearance. Optional checks measure specific properties rather than visual quality.
- Changing shape, joint authority, detail, textures or motion can change both the reported overlap and other properties of the asset; a reduced measurement does not identify its cause.
