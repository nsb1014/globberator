# Globberator refactoring plan

Status: All phases done on `ccr-9ae37f36-7d3sen` (CI deferred) · Baseline: `main` at 47fa164

## Goal

Make the repository easy to understand and use. Keep the working product: the Blender add-on, the recipe format, the part library that creatures actually use, the builder, the animator, exports, the CLI, the AI fitting loop, and the Godot runtime. Remove material that has built up around the product without becoming part of it.

## Ground rules

- **Behavior first.** Each phase lands as its own PR. The fast suite must pass before and after every phase.
- **Git history is the archive.** Deleted material stays recoverable from history and from a `pre-refactor` tag on the baseline commit. Archive folders inside the tree are not kept.
- **One home for each thing.** There should be one place each for tests, docs, package data and examples.
- **No new features during the refactor.** Bugs found along the way are logged and fixed separately unless they block a phase.

## Baseline (measured)

| Check | Result |
| --- | --- |
| `pf.py test --fast` (bpy 4.5.17 wheel, Python 3.11 venv) | **1351 passed, 0 failed, 91 s** |
| `research/validate.py --check`, `research/test_coverage.py` | pass |
| `tools/tests/test_asset_validation.py` | pass |
| `tools/tests/blender_locomotion.py` | **fails**: assertion on clip action names (needs triage) |
| `tools/tests/anatomy_parts.py` | **fails to start**: imports `bmesh` before `bpy` |

There is no CI. Nothing runs these checks automatically.

## What clouds the repo (inventory)

| Area | Size | Problem |
| --- | --- | --- |
| `polyforge/parts/candidate_*.py` | 50 files, **10,197 lines**, 243 parts | 242 are `draft` and hidden from the palette, search and AI. Only `urchin_test` is qualified. Every file is still imported at startup. No example, recipe, AI path or UI references any of them. Names like `candidate_queue_heads_wave5.py` record agent work batches, not structure. Together they are about 45% of all Python in the package. |
| `research/` ledgers | 45k lines of JSON, 1.9 MB | `observations.json` (414 external sources), `qualification.json`, `index.json` and `coverage_plan.json` exist to manage the draft queue above. Only `part_library.json`, and `qualification.json` for its gate, are read at runtime. |
| `research/*.py` | 4 scripts | These are generator, validator and coverage tools for the queue. |
| `examples/archive/` | 8 recipes | These are historical recipes, but two tests depend on them. |
| `examples/hummingbird/` | 3 scripts and 2 PNGs | A one-off bespoke build that bypasses the recipe system. |
| Test locations | 3 places | `polyforge/tests.py` (794 lines, shipped inside the add-on), `tools/tests/` (13 mixed scripts, 2 broken) and `research/test_coverage.py`. |
| Docs | 586 lines in 10 files | `README.md` (215 lines) mixes install, user guide, research process, pilots and review policy. `PLAN.md` describes the original Godot-first design and contradicts the current architecture. Branding is inconsistent: Globberator, PolyForge and `polyforge`. |
| Compatibility layers | spread through core | v1 recipe migration, legacy paint fields, `head.LEGACY`, the 16 `COMPLEMENTARY` families, and three construction modes (`skin`, `solid`, `metaball`). |

The core code (about 12.4k lines outside the candidates) is in reasonable shape. A scan found almost no unreferenced functions. Most of the clutter is files and data, not dead code inside modules.

## Phases

### Phase 0: Decide, protect, land PR #26

- Settle the open decisions below (done).
- Fix PR #26's must-fix review items, then merge it so the refactor starts from one base:
  - Draw the dive sheets as dives.
  - Draw the hanging bat upside down.
  - Report that the `step_over` clip isn't implemented yet.
  - Gate the bake export on the review result.
  - Track the open runtime gaps.
- Tag the baseline as `pre-refactor` before Phase 2 deletes anything.
- Re-measure the fast-suite baseline after the merge.

**Exit:** PR #26 merged and the fast suite green on `main`. ✅ Merged as 880ef57. The fast suite has 1359 checks after the merge.

### Phase 1: Reorganize the draft parts (kept) ✅

- Consolidated the 50 `candidate_*.py` files into `polyforge/parts/drafts/`, with 8 region modules: `heads`, `aquatic`, `arthropods`, `invertebrates`, `reptiles`, `vertebrates`, `motion` and `game`. Each original file is now a labelled section of its module.
- Shared helpers are defined once. Constants that genuinely differed were renamed per section: `SIZE_2`, `FRONT_2` and similar.
- `catalog.py` imports `drafts.MODULES` instead of globbing for files.
- Lazy loading was dropped from the scope. Importing all drafts takes about 0.3 s, which doesn't justify the extra complexity.
- Promoting `urchin_test` and replacing the `qualification.json` gate move to Phase 2, where that file is removed.
- **Verified:**
  - All 243 drafts were fingerprinted before and after: part metadata, traits, and raw primitive geometry at default, minimum and maximum settings (729 builds). The fingerprints are byte-identical.
  - `pf.py test --fast` passes 1351/1351, the same as the baseline.
  - `research/validate.py --check` and `research/test_coverage.py` pass.
  - pyflakes is clean.

### Phase 1b: Promote every modeled part ✅

**Finding:**
- The records hold no lost approvals.
- PR #25 added 242 parts as drafts and stated that fit, likeness and motion were still pending. 234 of them had passed only the structure check.
- The likeness gate scored parts against licensed reference photos, which the no-license rule rules out.

**Decision:** promote all of them now and fix problems as they show up. The records were not altered to mark them "qualified".

- Renamed `parts/drafts/` to `parts/regional/`. The catalog no longer reads `qualification.json`: every modeled family is active, appears in the palette under its region, is searchable and is offered to the AI loop.
- `LIBRARY_VERSION` is now 7.0.0, and the **active library has 321 families**.
- Removed the "Draft" prefixes from 38 part descriptions and from the section headings.
- Fixed `ctenophore_comb_tracks`, whose `phase` slider covered a full cycle (both ends gave the same pose). The maximum is now .95.
- Thumbnails for the 242 promoted parts were rendered into `library/thumbs/`.
- The AI loop's family index grows to about 2k tokens.
- **Known weak parts**, from earlier reviews: likeness failed on `nautilus_digital_tentacles`, `nautilus_protective_hood` and `sawfish_toothed_rostrum`. These are now active and are the first candidates for revision.
- **Verified:** the fast suite passes 3744/3744. It now sweeps the controls of all 321 families instead of 79.

### Phase 2: Slim the research data ✅

**Decisions:**
- Keep a repeatable example of the research process.
- The part library is development data. Normal use of the tool never edits it.

**Changes:**
- **Part spec:** moved `research/part_library.json` to `polyforge/data/part_library.json`, read-only package data that installs with the add-on. It carries a `maintenance` note. The unused `derived_from`, `excluded` and per-part `sources` fields, which pointed at the deleted species files, were dropped. `parts/research.py` reads it from the package, and `tools/install.py` no longer copies research files.
- **Removed:** the species files, the 414-source ledger, `qualification.json`, the generated index and coverage plan, the game-coverage note, the four research scripts, and `polyforge/qualification.py`. The coverage backlog was already empty, with 0 queued leads.
- **Kept:**
  - `research/README.md`, rewritten as the development process: gap, observation, references, model, then the structure, fit, motion and likeness gates, then the decision. It includes reference rules that need no license.
  - `research/example/urchin_test.json`, a full worked pass including a failed first review. External sources are described, not linked.
- **Restored from history** (source links removed):
  - `polyforge/data/part_comparisons.json` gives the closest families and a one-line difference for all 243 expanded families. They are read-only package data and appear in `pf.py search` and `pf.py describe`.
  - `research/part_records.json` holds development notes the tool never reads: workstream, reference animal, model scope and fit test (199 parts), the gates passed at promotion and the record note (243 parts), and the 17 animal-group coverage notes.
  - The fast suite checks that every expanded family names active closest families.
- **Tools:** the structure tool `tools/tests/qualify_parts.py` now accepts any part ID. Its `bpy`/`bmesh` import order was fixed so it runs under the `bpy` module.
- **Docs:** `AGENTS.md` and `README.md` state that the library is read-only during normal use and that expansion is development work.
- **Verified:**
  - The fast suite passes 3744/3744.
  - `qualify_parts.py` passes `urchin_test` and `leg_arthropod` and writes the reports, GLBs and eight views.
  - The full suite (4065/4065) ran before this phase. Phase 2 changes only where the spec is loaded from, which the fast suite exercises.

### Phase 3: Remove all examples ✅

**Principle:** an agent reads the whole repository and imitates whatever finished creatures it finds, whether or not a workflow references them. So the repository holds no creature designs at all. New creatures are built from the part library and matched to the animation library.

- Deleted all of `examples/`: 9 recipes, the archive, the hummingbird build, the reference studies and the metaball pilots. Also deleted `preview/gallery.png`.
- The tests now build their subjects in code from `polyforge/test_rigs.py`. These are deliberately plain structural rigs: uniform spine rings, straight limbs, library tips, and only the parts a check needs. Each rig exercises one code path, such as a leg count, hoof tips with a tail chain, ball hips with arms, wings, a legless body, or soft-skin swim and flight. The module docstring says they are not templates.
- Removed the editor's **Open example** menu, stopped the installer from copying examples, made the benchmark take recipe paths you supply, and replaced the example commands in the docs with generic `out/asset/recipe.json` paths.
- `AGENTS.md` now states that there are no example creatures and that the test rigs are not templates.
- **Verified:** `pf.py test --fast` passes 1359/1359, the same number of checks as before, now in 35 s instead of about 105 s. The runtime-fixture generator produces all 7 GLBs. The Godot check (`runtime_motion.gd`) was updated but not run, because Godot isn't installed here.

### Phase 4: One test home ✅

- **Moved out of the add-on package:** the suite (`polyforge/tests.py` → `tests/suite.py`) and the rigs (`polyforge/test_rigs.py` → `tests/rigs.py`) now use absolute imports. They no longer install with the add-on, and `pf.py test` loads them from the checkout, with a clear error if they're missing.
- **Integration scripts:** `tests/blender/` holds anatomy parts, locomotion, metaball builder, asset validation and export contact. `tests/godot/` holds the project, the runtime check, export contact and `make_fixtures.py`.
- **Development tools that report rather than pass or fail** moved to `tools/`: `qualify_parts.py`, `metaball_compare.py` (was `metaball_pilots.py`), `make_articulated_fixture.py` and `preview_swept_joint.py`.
- **Fixed the two broken scripts:**
  - `anatomy_parts.py` imported `bmesh` before `bpy`.
  - `blender_locomotion.py` expected the `_<object>` suffix that older Blender adds to reimported action names. Blender 4.5 uses the bare clip name, so it now accepts either.
- **`tests/README.md`** lists every command.
- **CI** was deferred at the owner's request.
- **Verified:**
  - The fast suite passes 3988/3988.
  - All 4 Blender integration scripts pass.
  - The fixture generator writes all 7 GLBs.
  - All 4 tools run.
  - The animation `--check` passes.
  - The Godot scripts were not run, because Godot isn't installed here.

### Phase 5: Docs ✅

- `README.md` is now a short overview: what Globberator is, install, quick start, a command table, a documentation index and the layout.
- The details moved to `docs/`: `editor.md`, `recipes-and-parts.md`, `animation.md`, `ai-loop.md` and `architecture.md`. `architecture.md` replaces `PLAN.md` (deleted), which described the original Godot-first design.
- `AGENTS.md` went from 1316 to 553 words: rules, runtime, build, review and motion, with links into `docs/`. Search results' `closest` and `differs` fields are now part of choosing parts.
- The docs use one product name. The Python package is noted as `polyforge` until Phase 7. User-facing "PolyForge" strings were renamed, except `LEGACY_COLLECTION`, which older .blend files need.
- Removed leftover references to the deleted examples.
- **Verified:** every relative link in the docs resolves, and the fast suite passes 3988/3988.

### Phase 5b: Model-agnostic AI loop ✅

- `ai/claude.py` became `ai/model.py`. The hard-coded vendor SDK and its default model are gone. Each model step now runs the command in `GLOBBERATOR_MODEL_COMMAND` and exchanges JSON with it under the `globberator-model/1` protocol: a request with task, system, content (text and image paths), schema and token hint, and a reply with output and optional usage and model. Replies are checked against the schema.
- With nothing configured, the model steps stop with a clear message. The `--no-llm`, `--one-shot --brief` and CLI paths, and agent harnesses following `AGENTS.md`, need no model.
- `ai/forge.py` was renamed `ai/globber.py`.
- The docs name no model or vendor. `docs/ai-loop.md#connecting-a-model` documents the protocol.
- **Verified:**
  - `tests/ai/test_model_protocol.py` passes with a stub adapter. It covers no model configured, round trips, and invalid, failed and non-JSON replies.
  - End to end with the stub, `globber.py` completes the one-shot path (it builds the character and records the adapter's model and usage) and the full draft, fit and critique loop.

### Phase 6: Core code tidy ✅

- **CLI:** `cli.py` argument setup is split into one function per command group, with one statement per line and help text on every command. `pf.py --help` now lists all 20 commands. The hand-written command list in the docstring had drifted (it was missing `part`, `attach`, `review` and others), so it was removed. **Verified:** every subcommand's arguments, defaults, types, choices and required flags were snapshotted before and after. The snapshots are identical.
- **Dead code:** removed four functions nothing called (`ops.showcase_recipe`, `render.render_views`, `vision.load_rgba` and `vision.contact_sheet`), plus 10 unused imports and 2 unused locals. pyflakes is clean apart from Blender property annotations and the installer's deliberate SciPy presence check.
- **`ai/`:** `ai/pf.py` was renamed `ai/runner.py`. It runs the CLI in a subprocess, which isn't a duplicate of the root `pf.py`, but the shared name was confusing. The scripts stay plain scripts, so the documented commands are unchanged.
- **Compatibility layers kept:** the version 1 recipe migration, ignored legacy paint fields, old part IDs that load outside the palette, the old .blend collection name, and the skin construction mode. No file in the repo needs them, but users' existing recipes and .blend files may, and they are small. Merging construction modes stays out of scope.
- **Verified:**
  - The fast suite passes 3988/3988.
  - The protocol tests pass.
  - A stub one-shot run of `globber.py` succeeds.
  - `benchmark.py --help` runs.

### Phase 7: Rename `polyforge` to `globberator` ✅

- **Package:** renamed, along with every import, path and doc reference. The Blender operator IDs are now `globberator.*`.
- **Installer:** `tools/install.py` installs the add-on as `globberator`, and disables and removes a previous `polyforge` install so two copies never load.
- **App template:** it enables `globberator` and starts from a blank creature (`globberator.new`). It used to call the "Open example" operator, which was removed in Phase 3. That call failed quietly at startup.
- **Stored identifiers keep their original names** and now live in `globberator/file_format.py`, documented as stable: the recipe format `"polyforge.recipe"`, the armature and action custom properties (`polyforge_rig` and the others), and the legacy collection name. Renaming them would stop existing recipes, .blend files and exports from loading. They are the only `polyforge` strings left in code.
- **Verified:**
  - The fast suite passes 3988/3988.
  - All 4 Blender integration scripts and the protocol tests pass.
  - The animation `--check` passes.
  - CLI arguments are identical to the Phase 6 snapshot.
  - A stub one-shot run of `globber.py` succeeds, and `qualify_parts.py` passes.
  - The installer was run into a scratch Blender user folder that contained a planted `polyforge` add-on. The old add-on was removed, `globberator` installed and enabled, it registered its operators and five panels, and `globberator.new()` created a recipe.

### Phase 8: Remove the Godot runtime layer ✅

- **Removed:** `godot/creature_motion.gd` (the in-engine IK controller), `globberator/runtime_motion.py`, `pf.py build --runtime-motion`, and `tests/godot/`. The Godot export-contact check duplicated `tests/blender/export_contact.py`.
- **One-shot humanoid:** it now bakes its clips and exports an animated GLB plus a .blend, the same as the general creature path. It used to export a GLB with no clips and a `character.motion.json` file that only the Godot controller could use.
- **Animator constants:** the hoofed-walk timing and `sample_lift`, which the animator borrowed from `runtime_motion.py`, moved into `animator.py`. Comments now name the glTF axis convention instead of Godot's.
- **Docs:** they describe Globberator as a Blender add-on that exports standard assets usable by any engine.
- **Verified:**
  - The animation fingerprints (54 clips on 9 test rigs, 90 frames each) are identical before and after.
  - The fast suite passes 3988/3988.
  - The CLI snapshot differs only by the removed `--runtime-motion` flag.
  - A stub one-shot run produces `character.glb` with one skin and 6 baked clips (idle, walk, run, roar, wave, hop), plus `character.blend`.
  - All 4 Blender integration scripts pass.

## Decision log

| # | Question | Decision |
| --- | --- | --- |
| 1 | Draft parts | **Keep and reorganize** into region modules (Phase 1). |
| 2 | Research data | **Freeze `part_library.json` as package data and drop the rest**, including the species files and the source ledgers (Phase 2). |
| 3 | PR #26 | **Fix its must-fix items and merge it first** (Phase 0). |
| 4 | Package rename | **Yes**, as the last phase (Phase 7). |
| 5 | Examples | **Remove all of them.** Agents imitate whatever finished work they find, so no creature designs stay in the repository (Phase 3). |
| 6 | Unqualified parts | **Promote all 242 now** and fix problems as they show up (Phase 1b). |
| 7 | Research | **Keep a worked example of the process. The part library is read-only in normal use** and is edited only in development (Phase 2). |
| 8 | CI | **Deferred.** Leave it out for now. |
| 9 | AI model | **No default model and no vendor in code or docs.** The loop talks to any model or harness through an adapter command (Phase 5b). |
| 10 | Naming | **`ai/forge.py` is renamed `ai/globber.py`.** |
| 11 | Godot | **Remove the Godot runtime layer.** Globberator is a Blender add-on that outputs standard assets; baked glTF works in Godot and elsewhere (Phase 8). |
