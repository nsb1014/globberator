# Review of reimported game motion

The review uses LOD0 of each exported game GLB. Each contact sheet
shows rest followed by eight samples spaced one eighth of a clip apart. The
camera is framed from rest and stays fixed through the clip in each view.
Animation is in place. Read the ground contacts together with the
[travel-compensated measurements](README.md#what-changed-on-the-walkers).

The moth and ray use their authored example recipes and motion studies. The
bell, pincer and six-leg walk are mechanical fixtures. The bell has eight
lobes with a mirrored pair of rim-mounted children. The pincer uses the
native claw with an asymmetry setting of 0.8 and runs a one-shot grasp.
These fixtures test visible continuity and action readability.

The six-leg build includes `08236fb`. The four non-walkers were built at
`065d42a` and use no nested axial procedural part mounts, the case corrected
in `08236fb`. Khronos validation returned zero errors and warnings for all
five exports. All five reimport videos decoded at 30 fps.
[Manifest](visual-results.jsonl)

## Findings

- **Six-leg walk.** The torso stays substantially lower than rest,
  and all three leg pairs cycle through swing and support. A small dark
  crease remains at the near middle thigh's body join in the low side
  view at 0.148 s. This is the end of the worst swept interval for the
  middle pair, where the capsule proxy reports 2.50 × 10⁻⁸ recipe units
  of residual overlap. The proxy models limb spans and omits local
  surface deformation.
  [Six-leg sheet](visual-six-leg.png) · [Low side detail](visual-six-leg-detail.png)
- **Moth wingbeat.** Both forewings reach the upstroke together in the
  front view at 0.117 s. Both move below the thorax by 0.351 s. The
  hindwing stalks and spoons remain individually readable from above,
  though the spoon tips approach one another in projection at 0.409 s.
  The top view gives no depth measurement for that close pass.
  [Moth sheet](visual-moth.png) · [Motion study](../../rust/examples/moth/study.json)
- **Ray cruise.** The fin tips curl upward at 1.033 s and turn down by
  3.100 s in the front view. At 2.067 s the inner fins have begun to roll
  downward while their ends still curl up. The disc and fin roots read
  as continuous in the sampled oblique views. Quantitative strain and the
  order of reversals between samples remain open.
  [Ray sheet](visual-ray.png) · [Motion study](../../rust/examples/ray/study.json)
- **Bell pulse.** The bell flattens by 0.400 s and rounds again at
  1.200 s in the side view. Both rim children follow the bell margin
  in the oblique view and stay visibly joined over the eight sampled
  poses. The far mount is partly occluded.
  [Bell sheet](visual-bell.png)
- **Pincer grasp.** The mirrored arms sweep forward and the jaws narrow
  their openings around 0.675–1.125 s. Both imported jaw tracks reach
  their maximum angle from the first key at 0.733 s, 21.1° on the left
  and 24.4° on the right. A gap remains visible in the top view at
  0.900 s. The action illustrates an unloaded grasp attempt.
  [Pincer sheet](visual-pincer.png)

## Reproduce

Run from the repository root with Python and Pillow installed. The game builds
use 256 px baked maps and eight ambient occlusion rays. The optional playback
builds and decodes MP4s through ffmpeg. The manifest records the source recipe
and GLB hashes, imported clips, triangle counts and validator results. Install
the locked package in `rust/tools` to reproduce the Khronos validator result.

```sh
(cd rust && cargo build --release --locked)
npm ci --prefix rust/tools
out=$(mktemp -d)
python3 rust/tools/review_game_motion.py rust/target/release/globberator "$out/review" --video
rust/target/release/globberator render --glb "$out/review/six-leg/creature.glb" \
  --out "$out/detail" --views low_side --clip walk --frames 16 --size 440x300
```

The low side detail is `$out/detail/low_side_walk_03.png`.
