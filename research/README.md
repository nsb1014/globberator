# Research process for new parts

Read when adding or changing a library part, or when you need the verified tolerances and fixtures for shipped motion ([motion verification index](#motion-verification-index)). Using the tool never requires this process.

This is a development process. The part library ships read-only with the
add-on: using the tool (editor, CLI, AI loop) never changes it. A new or revised
part enters the library only through a development change that follows these
steps.

The [worked example](example/urchin_test.json) shows a full pass for one part
(`urchin_test`), with the evidence each step produced, including a failed first
review and the fix that followed.

## Part design standard

Parts and motion code serve many creatures, not one. Every part must:

- **Work in combination.** Joining it to other parts and bodies causes no gaps, intersections or broken skinning.
- **Move through its expected range.** Its joints bend the way the anatomy does, across the full range, without folding wrongly or deforming badly.
- **Rest naturally in each state.** It has a natural pose standing, walking, folded and, where relevant, in flight or water.
- **Adjust to different uses.** Its controls cover ordinary variation, so agents can fit it in their recipes without editing it.

Never tune a part, motion rule or test threshold to one creature or rig. Derive it from the part's or rig's own geometry. The rigs in `tests/rigs.py` are generic hosts for checking this, not targets.

### Documenting a default proportion

Record the landmarks, part frame, range and basis in `spec_card.default_proportions`. A reference measurement needs identified anatomical landmarks and units. When only the anatomical function is known, label the range as a design tolerance and explain the shape it protects. Keep specimen calibration limitations in the card. Measure the finished mesh, or the joint centers when the target names a bone span. Keep all whole-part dimensions in the authored +X lateral, +Y up, +Z forward frame. Document the fixture for any measurement that depends on its host.

Keep the rest view sheet, thumbnail, compatible mounts, movement roles and audit measurements with the part. The [verification commands and evidence](phase_e/README.md) cover default proportions, seated limb roots, mirrored rest poses and supported tip pairings. Use them after changing a builder, a joint, a seat or an anatomical target.

## Where parts live

| Location | What it holds | How it changes |
| --- | --- | --- |
| `globberator/parts/regional/<region>.py` | Most families. Each is a builder function plus a `Part(...)` entry and optional `TRAITS`. | Add or edit the code. |
| `globberator/data/part_library.json` and `globberator/parts/research_*.py` | The 54 original measured families: their attachment, symmetry and control ranges, with a builder per ID | Edit the JSON entry and its builder together, only when changing one of these families. |
| `globberator/data/parts/<id>.json` | One file per part: purpose, attachment, what each control changes and looks like at each end, fit settings, limits. Read by agents and `pf.py describe`. | Run `tools/part_json.py --write` for a new or changed part, write `purpose`, `limits` and each control's `changes`, `at_min` and `at_max` from `tools/sweep_controls.py` renders; for a limb, write `motion` (role, root, joint names, types, `bend_deg` and states) and render the chain at each range end and stowed with `tools/pose_limbs.py`; then `tools/part_json.py --check`. |
| `globberator/data/part_comparisons.json` | For each expanded family, its closest other families and how it differs. Shown by `pf.py search` and `pf.py describe`. | Add or update an entry with each new or changed part. |
| `library/thumbs/` | Palette thumbnail for each family | `pf.py thumbs --part PART_ID` |
| `research/part_records.json` | Development notes the tool never reads: per-part workstream, reference animal, model scope, fit test, the gates passed at promotion, plus the 17 animal-group coverage notes | Add an entry for each new part. Record gate results as checks are run. |

## Expand by part gap

1. **Gap.** Start with a function, shape, joint or attachment the library cannot express. Compare the closest active parts first (`pf.py search`, `pf.py describe --part`). Reuse controls for ordinary variation. Add a new family only when the construction or behavior is genuinely different, and write the difference down as a one-line discriminator.
2. **Observation.** Pick an animal that shows the feature well. Record the taxon, life stage and feature, the root, the extent and the profile landmarks, and the basis for each (text, viewed, measured or inferred). Put modeling assumptions and missing evidence in a separate inference note.
3. **References.** Use the smallest set of views around the part and its root, plus one held-out view for scoring. See the reference rules below.
4. **Model** only the selected part, in the part frame (+Y up, +Z forward, origin at the mount, pairs authored on +X). Add it to the right regional module.
5. **Structure gate.** Run `tools/qualify_parts.py PART_ID`. It sweeps every control's bounds, rebuilds the defaults to check repeatability, reimports the GLB and renders eight neutral-clay views.
6. **Fit gate.** Attach the part on an ordinary host at two scales or on two hosts, and check seating, overlap and clearance. The rigs in `tests/rigs.py` are suitable hosts.
7. **Motion gate.** For a moving part, exercise its range around the joint or surface and check shape and attachment. A rigid part records `not_applicable`.
8. **Likeness gate.** Score the held-out views in the same view, crop, orientation and scale (`globberator/asset_validation.py`). Pass requires a silhouette IoU of at least .85 where the outline is visible, a mean visible landmark error of at most .05 of the reference dimension, and a fresh independent review with no major findings. When an existing part covered the feature, score it the same way and check for regressions.
9. **Decision.** In the same change as the part, add its closest families and its one-line difference to `globberator/data/part_comparisons.json`, and its notes and gate results to `research/part_records.json`. A part taken through likeness can keep a full record shaped like the worked example under `research/example/`. Then write the part's file under `globberator/data/parts/` (see the table above) and regenerate its thumbnail.

A failed gate is a normal outcome. Record the finding, revise, and repeat the affected gates. The example's first review failed in exactly this way.

## Finishing checks on promoted parts

All expanded families were promoted to active before most of them had fit, motion or likeness checks. `research/part_records.json` shows each part's state at promotion (`gates_at_promotion`) and, for 199 of them, a `fit_test` describing the fixture and poses to use. To finish a part, run the missing gates above and record the results in its entry. The `groups` section lists where animal coverage is still thin, which is the place to start when choosing new gaps.

## Reference rules

The project holds no media licenses.

- You may view and measure any source you are allowed to view. For the likeness gate's held-out views, use material you may use without a license: your own photographs or scans, public domain or CC0.
- Never commit reference images, frames, traced outlines or quotations. Commit only your own measurements and descriptions.
- In the record, describe what each reference showed and its role (anatomy, authoring, holdout). Don't paste third-party text.
- Generated clay studies are design aids, not evidence of anatomy.

## Tools

| Step | Tool |
| --- | --- |
| Find the closest parts | `pf.py search "…"`, `pf.py describe --part PART_ID` |
| Inspect one part | `pf.py part SHAPE_JSON --out DIR`, `pf.py library --part PART_ID --out DIR` |
| Structure | `blender -b --python-exit-code 1 -P tools/qualify_parts.py -- PART_ID --out out/part-qualification` |
| What each control does | `blender -b --python-exit-code 1 -P tools/sweep_controls.py -- PART_ID [--extra-views top,bottom] --out out/part-sweeps` |
| Fit hosts | `tests/rigs.py` |
| Likeness scoring | `globberator/asset_validation.py` (`compare_held_out`) |
| Review checks over every part | `python3 tests/review_sweep.py OUT_DIR`; triage in [review sweep](review_sweep/README.md) |
| Thumbnail | `pf.py thumbs --part PART_ID` |
| Regression | `pf.py test --fast`, which also sweeps every active family's controls |

## Part library audit and verification records

| Phase | Where to look |
| --- | --- |
| A · Part audit | [Per-part findings and promotion decisions](part_records.json) |
| B · Socket pilots | [Wrist and ankle socket pilot results](socket_pilots/README.md) |
| C · Limb review | [Anatomy and fit across 15 limb families](limb_review/README.md) |
| D · Family review | [Part comparisons and retention decisions](phase_d/README.md) |
| E · Proportions and fit | [Default proportions, mounted rest poses and compatible pairings](phase_e/README.md) |
| F · Motion and export | [Planted contacts, flight, arm swing, wing clearance and animated GLB verification](phase_f/README.md) |

## Motion verification index

These fixtures check the shipped animator. Their limits are the defaults in [checks](../docs/checks.md#default-tolerances). Run each one with `blender -b -t 2 --python-exit-code 1 -P SCRIPT -- ARGS` from the checkout root.

| Motion | Fixture | Checks | Record |
| --- | --- | --- | --- |
| Upright walk | `tests/phase_f_walk.py -- OUT.json` | Sole centering, heel-to-toe roll, support height < 0.015 *L*, registered drift < 0.025 *L*, swing clearance > 0.06 *L*, opposite wrist swing | [phase F](phase_f/README.md#whole-body-posture-follow-up) |
| Biped run with arm variants | `tests/phase_f_bipeds.py -- OUT.json` | Drift ≤ 0.025 *L*, stance height ≤ 0.025 *L*, flight height ≥ 0.003 *L*, arm–torso clearance | [phase F](phase_f/README.md#matched-biped-runs) |
| Digitigrade pads | `tests/phase_f_paw_contact.py` | Pad drift ≤ 0.025 *L* within a 0.0025 *L* ground band | [phase F](phase_f/README.md#whole-body-posture-follow-up) |
| Knuckle walk | `tests/phase_f_knuckle.py` | Planted phalanx drift, lift, wrist alignment within 15° | [phase F](phase_f/README.md#weight-bearing-hands) |
| Walk ↔ run changes | `tests/phase_f_transitions.py` | Loaded sole preserved at the switch, first-stride drift | [phase F](phase_f/README.md#whole-body-posture-follow-up) |
| Six and eight legs | `tests/phase_f_many_legs.py` | Neighbor-leg clearance through the walk | [phase F](phase_f/README.md#whole-body-posture-follow-up) |
| Single-part articulation | `tests/phase_f_parts.py` | Elbow range, foot roll, pincer closure, wing fold clearance | [phase F](phase_f/README.md#single-part-motion) |
| Bat membrane | `tests/bat_membrane.py` | Web collisions excluding digit spars | — |
| Mounted limb poses | `tests/phase_e_pose.py -- OUT_DIR` | Bend directions and ranges vs armature, midline skin, torso attachment | [phase E poses](phase_e/pose/README.md) |
| Tip fit | `tests/phase_e_fit.py -- --out OUT_DIR` | Seat intersections, shaft clearance, cuff widening, orientation within 10° | [phase E fit](phase_e/fit/README.md) |
| Default proportions | `tests/phase_e_proportions.py -- --out OUT.json` | Finished mesh vs each part card's limits | [phase E](phase_e/README.md) |
| Animated export | `tools/review_phase_f.py -- --out OUT_DIR --check-glb` | Source vs reimported skin positions | [phase F](phase_f/README.md#animated-export) |
