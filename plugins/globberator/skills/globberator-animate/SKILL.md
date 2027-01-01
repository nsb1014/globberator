---
name: globberator-animate
description: Author or edit movement, poses, tracks, timing, secondary motion, traversal and contacts. Use when making or changing walks, flight, swimming, gestures, grips, footfall timing or secondary movement.
---

# Animate

Motion controls and playback are independently available.

- **Tracks and travel.** `globberator describe --field motion.clips.tracks` lists timed channels and their frames and units. `globberator describe --field motion.clips.rootMotion` defines scene travel separately from relative body poses.
- **Rig.** `globberator describe --motion RECIPE` reports the actual bones, ranges, chains and declared markers. A symmetric joint range permits movement in either direction.
- **Pose previews and playback.** `globberator try RECIPE --clip NAME --views VIEWS` draws poses; `globberator try RECIPE --clip NAME --paths NAME` draws authored paths of selected rig points. `globberator help video` describes real-speed recording, including repeated cycles of a loop.
- **Explicit constraints.** `globberator describe --field motion.clips.ops.hold` and `globberator describe --field motion.clips.ops.plant` define their forms. Holds move selected points within declared joint authority; plant/release records intended contact timing and measures baked contact. A target at y=0 positions a terminal origin, not its lowest skin.
- **Export and evidence.** `globberator build RECIPE --clips NAME --out DIR` exports selected clips. `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` reports sampled motion and contact data. `globberator help render` describes the optional posed overlays.

**Value forms**
- Root travel: `[[SECONDS, X, Y, Z, YAW_DEGREES], ...]`. Bone rotation/translation keys: `[[SECONDS, X, Y, Z], ...]`; scalar track keys: `[[SECONDS, VALUE], ...]`.
- A timed hold target has `"at": [[SECONDS, X, Y, Z], ...]`; plant/release times have `"at": SECONDS`. The field facts define frame, units, limits and alternative forms.
