# Docs cleanup plan

Status: docs phases 1–7 done in PR #44. The code follow-ups below are next.

Goal: make the repo cheap and unambiguous for agents.

## Writing rules

- Imperative voice. Define every placeholder.
- One fact, one home; elsewhere link to it. A step may recur only when the build changed since it last ran.
- No rationale unless it changes an action. No counts that drift (family, sheet, check totals).
- Each reference doc opens with one line: when to read it.
- Flag meanings live in `pf CMD --help`; part fields live in `pf describe`. Docs link, not restate.

## Phases

1. **[done] Remove non-usage docs.** Delete `docs/asset-review-plan.md` after moving its motion-reference method into `docs/custom-motion.md`. Move `docs/body-connectivity-plan.md` to `research/plans/`. Drop elephant, calibration and Muybridge sections from `asset-checkpoints.md`. Mark `editor.md` human-only and unlink it from agent paths.
2. **[done] Self-describing CLI.** Add `help=` to every argument in `globberator/cli.py`, with frames, units and defaults.
3. **[done] Rewrite `AGENTS.md`** (~1,000 words; absorbs the evaluation loop and delivery check): invocation rule (`python3 pf.py` if `import bpy` works, else `blender -b …`); hard invariants stated once (review → accept → build, edits stale the review, preserve UIDs, never edit library part files); task router with exact command sequences and objective done-checks; steps by deliverable; reference index with "read when" triggers. No independent reviewer. One evaluation loop, defined once and run at fixed points, each with commands and numeric pass conditions where available:

   | Point | Inspect | Pass when |
   | --- | --- | --- |
   | Blockout | reference + complementary view | span ratios within tolerance |
   | Each part fit | isolated `pf part`, then mounted | seated, no gap, scale |
   | Each authored joint or clip | rest and both extremes | bend direction, attachment |
   | Whole asset | `pf review` views | ratios again, joins |
   | Export | reimported GLB | clip names, contact and deformation checks |

   Motion references stay core for custom actions: user-supplied → target species footage → anatomical analogue → library sheet.
4. **[done] Consolidate references.**
   - `docs/custom-motion.md` (new): source references (order, what to extract, note template, licensing: view and measure anything you may watch, commit only your own measurements); private runtime and loading the reviewed `.blend`; authoring API from the examples (`Animator`, `write_pose`, `baker`, `export`); expectations and evaluation steps; worked examples. The expectations schema and **default tolerances** (from research phases E/F, loosened only with a recorded reason) live in `docs/checks.md`, because they apply to every delivered clip.
   - `docs/recipes.md`: recipes-and-parts trimmed, one Conventions section (frames, `u`/`theta`, UID vs part ID, `bend_deg`).
   - `docs/animation.md`: clip, flag, status and leg-pose tables; solver internals cut to a short section.
   - `docs/checks.md`: asset-checkpoints + "Checking a finished asset" from tests/README, keyed symptom → probe → command.
   - `docs/workspace.md`, `docs/ai-loop.md`, `tests/README.md`: trimmed to commands, layout, status fields, protocol.
   - `research/`: "read when" headers on phase READMEs; an index mapping motion type → fixture command → tolerance; licensing rule aligned with custom-motion.
5. **[done] Downstream.** `globberator/data/project-AGENTS.md` to ~8 lines. Example READMEs to commands, expected clips, known findings; hashes in a Reproduction section. Beagle reference notes into the note template. Animation library README/CHECKLIST to coverage tables. README tutorial links to AGENTS for the review flow.
6. **[done] Drift guards** in `pf test --fast`: relative links and anchors resolve; every documented `pf` subcommand exists; every expectations key in `checks.md` is read by a checking module; every module attribute the guides name is defined.

7. **[done] PR #44 review response.**
   Fixed:
   - `apply`, `attach` and `part` help now say they take file paths.
   - `part --views` help lists view names only, since `cmd_part` doesn't parse YAW,PITCH.
   - Expectations and tolerances moved into `checks.md`. Leg-pose limits now live only in `animation.md`.
   - Tolerances now state the looser automatic flags (0.05 *L* contact). The reimport limit is aligned to `posture_exports.py` (< 0.05 mm).
   - Rule 1 is scoped to animated builds.
   - Says how to measure the 5% ratios.
   - `compare_held_out`'s pending independent-review status is explained.
   - `docs_check.py` now finds loop-registered commands and requires expectations keys to be read, not merely mentioned.

   Declined, because they conflict with decisions made for this plan:
   - Cutting reference sourcing and the per-action note: motion references are core.
   - Removing the review gate: parts and the whole must be evaluated throughout.
   - Removing the research "read when" headers: research is a guide for custom motion.
   - Reordering the README: it is human-facing.
   - Removing workspace handoff docs: workspaces are a supported feature.
   - Restoring CI: the reviewer withdrew this request.

## Follow-ups (code, not docs)

Done:

- `baker.snapshot`, `baker.save_clip` and `baker.action_curves`: a public helper for custom clips. The guides no longer name private baker functions; the examples keep them because they run on a pinned runtime.
- `pf apply` and `pf attach` accept inline JSON as well as file paths.
- Every `pf` command ends with one `GLOBBERATOR_RESULT` line (`operation`, `status`, `exit_code`, outputs).
- `pf project new` creates `work/references/motion/`.
- `asset_validation.compare_held_out(require_review=False)` gives agent runs a direct `passed` or `failed` status.
- `pf part --views` shares `pf render`'s view parsing (names or YAW,PITCH).

Dropped:

- Reusing the review scene in `pf build`. A `final` build takes 0.3 to 0.6 s on the test rigs and the swimmer example, so a second build costs almost nothing. Reusing a saved scene would add a stale-scene risk.

- Coded review gate (owner decision: replace the free-text note). `pf review` runs `review_checks`: build warnings, tip fits, seating (every mesh island touches or sits inside the body, within 0.005 × body length) and reference proportions (span ratios within 5%, from `--checks FILE`). `--accept` takes no note and is refused unless every check passed. Allowances and tolerance overrides need a reason. Reviews accepted before this have no checks and must be rerun.
- Review warnings with answers (owner decision: warnings are fine if the agent cannot ignore them). Failures (proportions, a reference copied from the model's anchors) block. Warnings (build, tip fit, detached, hidden, buried, duplicate) have stable IDs and block `--accept` until fixed or answered by exact ID with a reason in the checks file. Stale answers, and one reason on more than three answers, block. Tolerance overrides are capped. Answers are recorded with the review, the build report and the result lines; AGENTS.md rule 5 requires reporting them.
- Neither the library nor the stock rigs are ground truth: they are generated too. Checks are tested with planted defects (`test_review_checks`), and `tests/review_sweep.py` runs them over every part for triage (`research/review_sweep/`).
- Example results are not ground truth. On the current runtime the examples lose their local parts, and the seating check flags 25 floating specks near the Beagle's neck.

## Verify

Fresh-agent dry runs before and after (tokens read, wrong commands, completion): README eye fit; library bake on a `.blend`; custom clip on an example rig from a supplied reference (needs Blender 4.3.2). Run `pf test --fast` and `tests/blender/workspace_safety.py`.
