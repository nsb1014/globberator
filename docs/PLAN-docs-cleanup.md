# Docs cleanup plan

Goal: make the repo cheap and unambiguous for agents. Status: phases 1–6 done; the dry-run verification below is pending. Delete this file once it has run.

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
   - `docs/custom-motion.md` (new): source references (order, what to extract, note template, licensing: view and measure anything you may watch, commit only your own measurements); private runtime and loading the reviewed `.blend`; authoring API from the examples (`Animator`, `write_pose`, `baker`, `export`); expectations schema; evaluation with `check_baked` / `pf audit` and **default tolerances** from research phases E/F, loosened only with a recorded reason; worked examples.
   - `docs/recipes.md`: recipes-and-parts trimmed, one Conventions section (frames, `u`/`theta`, UID vs part ID, `bend_deg`).
   - `docs/animation.md`: clip, flag, status and leg-pose tables; solver internals cut to a short section.
   - `docs/checks.md`: asset-checkpoints + "Checking a finished asset" from tests/README, keyed symptom → probe → command.
   - `docs/workspace.md`, `docs/ai-loop.md`, `tests/README.md`: trimmed to commands, layout, status fields, protocol.
   - `research/`: "read when" headers on phase READMEs; an index mapping motion type → fixture command → tolerance; licensing rule aligned with custom-motion.
5. **[done] Downstream.** `globberator/data/project-AGENTS.md` to ~8 lines. Example READMEs to commands, expected clips, known findings; hashes in a Reproduction section. Beagle reference notes into the note template. Animation library README/CHECKLIST to coverage tables. README tutorial links to AGENTS for the review flow.
6. **[done] Drift guards** in `pf test --fast`: relative links and anchors resolve; every documented `pf` subcommand exists; every expectations key in `custom-motion.md` is read by code; every symbol it names imports.

## Verify

Fresh-agent dry runs before and after (tokens read, wrong commands, completion): README eye fit; library bake on a `.blend`; custom clip on an example rig from a supplied reference (needs Blender 4.3.2). Run `pf test --fast` and `tests/blender/workspace_safety.py`.
