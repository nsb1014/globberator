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

## Before you hand it over

1. Open the exact file you deliver, in a clean session.
2. Check that the parts and the clip names are the ones asked for, and play each
   clip. For a full creature that usually means idle, its way of moving at each
   speed, feeding if it applies, and the actions in the brief.
3. Report what you checked, and anything unresolved or untested, with the file.
