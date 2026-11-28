# Research process for new parts

This is a development process. The part library ships read-only with the
add-on: using the tool (editor, CLI, AI loop) never changes it. A new or revised
part enters the library only through a development change that follows these
steps.

The [worked example](example/urchin_test.json) shows a full pass for one part
(`urchin_test`), with the evidence each step produced, including a failed first
review and the fix that followed.

## Where parts live

| Location | What it holds | How it changes |
| --- | --- | --- |
| `polyforge/parts/regional/<region>.py` | Most families. Each is a builder function plus a `Part(...)` entry and optional `TRAITS`. | Add or edit the code. |
| `polyforge/data/part_library.json` and `polyforge/parts/research_*.py` | The 54 original measured families: their attachment, symmetry and control ranges, with a builder per ID | Edit the JSON entry and its builder together, only when changing one of these families. |
| `library/thumbs/` | Palette thumbnail for each family | `pf.py thumbs --part PART_ID` |

## Expand by part gap

1. **Gap.** Start with a function, shape, joint or attachment the library cannot express. Compare the closest active parts first (`pf.py search`, `pf.py describe --part`). Reuse controls for ordinary variation. Add a new family only when the construction or behavior is genuinely different, and write the difference down as a one-line discriminator.
2. **Observation.** Pick an animal that shows the feature well. Record the taxon, life stage and feature, the root, the extent and the profile landmarks, and the basis for each (text, viewed, measured or inferred). Put modeling assumptions and missing evidence in a separate inference note.
3. **References.** Use the smallest set of views around the part and its root, plus one held-out view for scoring. See the reference rules below.
4. **Model** only the selected part, in the part frame (+Y up, +Z forward, origin at the mount, pairs authored on +X). Add it to the right regional module.
5. **Structure gate.** Run `tools/tests/qualify_parts.py PART_ID`. It sweeps every control's bounds, rebuilds the defaults to check repeatability, reimports the GLB and renders eight neutral-clay views.
6. **Fit gate.** Attach the part on an ordinary host at two scales or on two hosts, and check seating, overlap and clearance. The rigs in `polyforge/test_rigs.py` are suitable hosts.
7. **Motion gate.** For a moving part, exercise its range around the joint or surface and check shape and attachment. A rigid part records `not_applicable`.
8. **Likeness gate.** Score the held-out views in the same view, crop, orientation and scale (`polyforge/asset_validation.py`). Pass requires a silhouette IoU of at least .85 where the outline is visible, a mean visible landmark error of at most .05 of the reference dimension, and a fresh independent review with no major findings. When an existing part covered the feature, score it the same way and check for regressions.
9. **Decision.** Record the result in the same shape as the worked example, as `research/records/PART_ID.json` in the same change as the part. Then regenerate the part's thumbnail.

A failed gate is a normal outcome. Record the finding, revise, and repeat the affected gates. The example's first review failed in exactly this way.

## Reference rules

The project holds no media licenses.

- Use only references you may use without a license: your own photographs or scans, or material that is public domain or CC0.
- Never commit reference images, frames, traced outlines or quotations. Commit only your own measurements and descriptions.
- In the record, describe what each reference showed and its role (anatomy, authoring, holdout). Don't paste third-party text.
- Generated clay studies are design aids, not evidence of anatomy.

## Tools

| Step | Tool |
| --- | --- |
| Find the closest parts | `pf.py search "…"`, `pf.py describe --part PART_ID` |
| Inspect one part | `pf.py part SHAPE_JSON --out DIR`, `pf.py library --part PART_ID --out DIR` |
| Structure | `blender -b --python-exit-code 1 -P tools/tests/qualify_parts.py -- PART_ID --out out/part-qualification` |
| Fit hosts | `polyforge/test_rigs.py` |
| Likeness scoring | `polyforge/asset_validation.py` (`compare_held_out`) |
| Thumbnail | `pf.py thumbs --part PART_ID` |
| Regression | `pf.py test --fast`, which also sweeps every active family's controls |
