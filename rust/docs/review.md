# Review and deliver

While editing, use `try` without checks and look at the changed feature on its host.
If a diagnostic will help, select the checks that fit what changed; see `check`.
The final kept export needs full checks and visual review.

**Checks find broken files. They don't say the creature fits the brief or looks
good.** Only looking does.

## When it is finished

1. Edit and look with `try` until nothing you can still improve matters to the brief.
   You don't need to compare or check every edit.
2. Run every check on that version, with `globberator keep`.
3. If you change anything after that, go back to step 1.
4. Deliver the files that were checked, with `globberator kept RECIPE --deliver DIR`.
   Don't build them again.

Ask the person when a problem that matters is left and you can't settle it, when more
edits no longer help, or to accept a check that fails. Don't ask about every edit.

## Look at it

- Draw the reference angle and one other at the same scale. Compare the outline,
  the proportions and the joins on both sides.
- Bend it to its extremes. Look for gaps, pinching and pieces that come loose.
- For `render --clip NAME --frames N`, one-shots include the final pose
  (one frame shows the end), loops omit the duplicate seam. GLBs without
  explicit Globberator loop metadata use loop sampling. Video playback is unchanged.
- Play each clip at normal speed. Watch the direction joints bend, the feet on the
  ground, and the start and end of a loop.
- For large changes, an independent reviewer with the references and renders sees
  more than you do. Ask which view or frame supports each finding.

Compare a finding with the reference before you act on it. Note the ones you leave.

## Record versions

| Need | Command |
| --- | --- |
| Check a version while you go on editing | `globberator keep RECIPE --note TEXT`, then `globberator kept RECIPE` |
| Go back, or turn a version down | `globberator kept RECIPE --id N --restore`, or `--reject --note TEXT` |
| Hold every version to reference views | `globberator keep RECIPE --references MANIFEST.json`, once. See `reference-compare` |

See `keep`.

## Look closer at one thing

| Question | Command |
| --- | --- |
| Do clips clip, pinch or tear? | `globberator inspect RECIPE --clips a,b --out DIR` |
| Do joints bend well alone? | `globberator rom RECIPE --out DIR` |
| Do feet slip, or joints pass their limits? | `globberator motion audit GLB --recipe RECIPE` |
| Do parts go into each other? | [`globberator motion touch GLB --lod all`](touch.md) |
| Can a small turn of the joints clear them? | [`globberator motion clear RECIPE --clip NAME --out DIR`](clear.md) |
| Can the skin be put right where a joint bends or two parts press? | [`globberator motion mend RECIPE --clip NAME --bone BONE --out DIR`](mend.md) |
| Which clips can this rig play, and how? | `globberator motion plan RECIPE` |
| Does this edit break one thing, such as the feet? | `globberator check RECIPE --only ground --clips walk` |
| What changed since the last check? | `globberator check RECIPE --against DIR` |
| Is a file from Blender or another tool sound? | `globberator check --glb FILE` |

A failing gate means an export is invalid or misses a blocking requirement (for
example, a declared contact, anatomical requirement, deformation limit or required
reference). Warnings flag quality issues worth reviewing, not automatic failure;
they can be right for your design. A warning names the topic that explains it.

## Export

| Wanted | Command |
| --- | --- |
| Game GLB with detail levels | `globberator build RECIPE --out DIR` |
| Static model | `globberator build RECIPE --no-anim --out DIR` |
| Checked game GLB, review video and contact sheet | `globberator keep RECIPE --wait`, then `kept RECIPE --deliver DIR`. The video needs ffmpeg |
| Editable Blender rig | See `blender` |

For textured builds, the default UV chart margin stays proportional to texture
size (at least 2 px). If a crowded atlas makes fine markings blurry, try
`--texture-padding 4` with `--texture 4096`. Smaller margins leave more room for
detail up close, but colors can bleed across seams at a distance; compare both.
The explicit margin is 1–128 whole pixels, with room for two margins in the
atlas. Omit it for the default. The build report shows atlas padding, chart count,
and texture coverage; an explicit margin also reports the internal packing grid
and its margin in grid cells. On power-of-two textures at 512 px or larger,
doubling texture size with default proportional padding cannot make more charts
fit. Reduce unnecessary separate surfaces or try a smaller explicit margin.
The same option works on `build`, recipe `check`, and `keep`; it does not apply
to dense clay or checking an existing GLB.

## Before you hand it over

1. Open the exact file you deliver, in a clean session.
2. Check that the parts and the clip names are the ones asked for, and play each
   clip. For a full creature that usually means idle, its way of moving at each
   speed, feeding if it applies, and the actions in the brief.
3. Report what you checked, and anything unresolved or untested, with the file.


## Compare exported detail levels

When a lower LOD looks wrong, compare the actual exported geometry without rebuilding:

```sh
globberator lod review model.glb --out lod-look
globberator lod review model.glb --clip walk --times 0,0.25,0.5 --views side,front --out posed-look
```

The pictures and `lod_review.json` use one orthographic camera per view, fitted to the union of all selected levels and times. All displayed meshes are evaluated from the loaded GLB (including skin and morph animation). Red mask pixels are missing projected coverage, blue excess, and gray shared. The pixel counts are not a quality score; look at the actual shaded surfaces as well.

By default LOD0 is the baseline, **not** dense clay. `--reference DENSE.glb` explicitly nominates its LOD0 as the baseline; use an aligned export in the same units and pose. Named skin joints and sampled transforms must agree for posed comparisons; known scales must match. A static unskinned comparison relies on your explicit co-registration. There is no automatic alignment. `--levels 0,2` selects actual exported indices in the loaded GLB mesh-node order (the same convention as render; a multiple-mesh file must have matching Globberator LOD metadata or recognizable generated sequential LOD names; arbitrary foreign objects are refused, not compared as tiers. Combine the intended objects into one mesh, or use a generated game/dense export. A sole mesh may be reviewed as index 0 without inferring an LOD hierarchy); `--targets 14000,6000,2500` is optional known build provenance, never guessed. Exported vertex entries include splits. Named region counts come only from exported region labels; missing metadata is unknown, not a lost region. Without a clip, review rest; with a clip, default samples are at 0, 1/4, 1/2, 3/4 of its duration. `--times` gives seconds, not normalized phases.

The review limits are eight levels, eight times, three views and 128–1200 pixels per axis, with pixel-work limits per sample and overall. This is an optional visual diagnostic, not a required stage, rebuild, fidelity gate, or surface-distance test. It cannot by itself determine whether loss came from decimation, construction, skin weights or morph transfer.
