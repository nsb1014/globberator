# Fast edit loop plan

Status: steps 1 to 4 are implemented, apart from the two open items in step 4. So is
the exact restore from step 5. See [try](../rust/docs/try.md) and
[keep](../rust/docs/keep.md). The rest is a proposal.

The Rust engine exists to make edit, view, edit as short as possible. This plan
adds a free edit mode that runs no checks while you work, then checks the edits
you decide to keep. The [general building tools plan](build-anything-plan.md)
covers what a recipe should be able to build.

## Evidence

Two small trials edited the Beagle example at `cabed18`: one ear fit and one
`sniff` motion. Times are for that one asset on a 4-core Linux container.

| Step today | Time |
| --- | ---: |
| `check`, alone | 97 s |
| `check`, with other jobs running | 133–209 s |
| `run candidate` | 23–56 s |
| Still preview, normal clay (`--voxel 0.008`) | 6.0–6.1 s |
| Still preview, 2x coarser clay (`--voxel 0.016`) | 1.6–1.7 s |
| `sniff`, 8 frames, every clip baked | 6.0–7.1 s |
| `sniff`, 8 frames, only that clip baked | 5.7–5.8 s |
| `sniff` only, 2x coarser clay | 2.5–3.3 s |
| 8 frames from a finished GLB, nothing built | 1.3–1.4 s |

- **Building the creature dominates a preview.** Baking one clip in place of all
  six saves about a second at most.
- **A motion edit rebuilds an identical creature.** In the exported trials,
  `sniff` edits changed no mesh and ear edits changed no clip.
- **Coarse clay suits shape and pose, not detail.** Ears and silhouette held up.
  Paws lost their toes and gained false spikes, and the eyes blurred.
- **Flags hide what changed.** The unedited Beagle raises 67 flags, none
  blocking. A `sniff` edit that tucked the head under the chest raised 77 and
  still passed. Its new ear collision warnings were real, but buried.

## 1. `try`: one command per edit

```sh
pf rust try RECIPE OPS.json --views head --clip sniff
```

- Apply the edit and draw it alone. `--compare` adds the version before it, with
  one shared camera and the same clip phases. Draw every part. Bake only the
  requested clip.
- Draw coarse clay and label it, with `--fine` for close work such as paws. In
  `--watch`, replace it with normal clay once saves pause.
- Run no gates, flags, textures or detail levels. Stop only when the recipe
  cannot be built.
- Save every try with a number, so any one can be reopened or branched from.

Target: first image in about 2 s on the Beagle. Measured: 1.6 s for an ear edit and
1.1 s for a `trot` edit, with before and after both built.

## 2. `try --watch`: keep the creature in memory

- Stay open and redraw when the recipe is saved.
- Reuse the built creature when only motion settings changed, and redo posing
  and drawing. Rebuild the whole creature for any other change.
- Decide by comparing every recipe field that affects the build. When unsure,
  rebuild. A stale preview is worse than a slow one.

Target: 1–2 s for a motion edit at normal clay. Measured: 0.23 s for four `trot`
frames, before and after.

## 3. `keep`: check once, in the background

- Snapshot the recipe, the local files it uses, the build options and the
  exported GLB under one ID that never changes. Re-render at normal clay and run
  the full `check` on that snapshot while editing continues.
- Report pending, passed or failed for that ID. A newer edit made while the
  checks run is always shown as unchecked.
- Report only what changed from the last kept version.
- Mark the version as finished only when the check passes, or when the user
  overrides it with a note. An agent can't override a failed check itself. Record
  the override and keep showing the failure.

## 4. `check --against`: show only what changed

- List new, worse and cleared flags, and which clips and meshes changed. Keep the
  full list in the report file, and count the failures that were already there.
- Include required anatomy checks in `pass`. Before, `check` could report
  `pass: true` for a recipe that `run accept` refused.
- Name the failed check when `run accept` refuses.
- Open: count which kinds of flag ever lead to a decision.
- Open: let an intentional shape change send an outline check to review. The Beagle's
  `front outline` target was traced from its old model, so it refused a closer
  ear fit that a blind reviewer preferred.

## 5. Exact undo

- Done for kept versions: `kept --restore` puts the exact recipe back and reuses
  its saved export.
- For single edits, save the exact recipe bytes first and restore those. Inverse
  operations can't recover the original spacing and field order.
- Let `remove` delete a path. It accepts only a uid today, so undoing a newly
  added setting leaves a `null` in the recipe.
- Record what `remove` deleted.

## 6. `review pair`: blind A/B packets

Optional. No edit needs a separate reviewer or a blind comparison.

Build matched images from two exported GLBs, in random A/B order, with the answer
key written outside the packet. Reuse the shared camera and phases from `try`,
and add a front close-up of the head.

## Smaller fixes

- Reject a `--texture` size that is too small before the build. It failed after
  about 27 s in the trials.
- Warn when `sniff` misses its `noseHeight` target. The Beagle asks for 0.06
  recipe units and reaches 0.47.
- Protect `run candidate` against two runs in one folder. It reads the run state
  at the start and writes it at the end. Found by reading the code, not
  reproduced.
- Let `run candidate` render the exported GLB. It draws the recipe today.

## Order and proof

Put steps 1 and 2 in the first implementation PR, then 3 and 4 together. Steps 5
and 6 can follow separately. The construction stack is now merged. It had to land first because
this work touches the same command, render and run code.

| Step | Done when |
| --- | --- |
| `try` | The first image meets the target on the Beagle, moth and ray. Before and after share one camera. |
| `try --watch` | A motion edit draws the same image as a fresh build, and every build-affecting field triggers a rebuild. |
| `keep` | Editing continues during the check, and an unfinished or failed check is never shown as finished. Keeping one version, editing during its check, rejecting it and going back to the last good one needs no rebuild. |
| `check --against` | A recipe compared with itself reports nothing. The head-tuck `sniff` shows its new collisions first. |
| Undo | Applying an edit and its undo restores the recipe byte for byte. |
| `review pair` | Cameras and phases match, and nothing in the packet reveals which side is newer. |

## Limits

Small recipes were timed before `keep` landed, on a four-core machine with
nothing else running. The swimmer has custom joints, a thin web and a separate
plate. Each figure is one side view with a clip:

| Seconds, with `try --watch --fine` | First view | After a motion edit | After a shape edit |
| --- | --- | --- | --- |
| Swimmer (custom joints, web, plate) | 0.15 | 0.20 | 0.24 |
| Moth | 0.38 | 0.25 | 0.46 |
| Beagle | 3.6 | 0.29 | 3.3 |

A single coarse `try` with no clip took 0.06 s for the swimmer, 0.12 s for the
moth and about 1 s for the Beagle.

The trials covered one animal, two features and four full challenger checks. That
is not enough to choose flags to delete. Record which flags affect a decision
over the next edits, then remove the types that never do.

Previews come from the recipe, not the exported file, so export faults appear
only at `keep`.
