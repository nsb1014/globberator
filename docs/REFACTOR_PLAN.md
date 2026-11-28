# Globberator refactoring plan

Status: Phase 0 awaiting the PR #26 merge · Phase 1 done on `ccr-9ae37f36-7d3sen` · Baseline: `main` at 47fa164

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

**Exit:** PR #26 merged and the fast suite green on `main`.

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

### Phase 2: Freeze the research data

- Promote `urchin_test` (the one qualified draft) into the regular catalog. Replace the `qualification.json` gate with a draft status in code: drafts stay hidden from the palette, search and AI, and remain reachable by explicit ID.
- Move `research/part_library.json` to package data (`polyforge/data/part_library.json`). It is the only research file that creatures need. Simplify `parts/research.py` and `tools/install.py` to match.
- Remove the queue ledgers (`observations`, `coverage_plan`, `index`, `qualification`, `game_animal_coverage.md`), `species/*.json`, and the scripts (`build_library`, `coverage`, `validate`, `test_coverage`). Drop the `derived_from`, `species` and `sources` metadata from the frozen file where the runtime doesn't need it. Part tags currently come from `species`, so replace them with plain search tags.
- Remove the doc sections that describe the research workflow, and the source-citing reference links in `examples/pilots/README.md`.

**Exit:** `research/` is gone. Fast suite green. The installed add-on still loads the library.

### Phase 3: Examples and assets

- Keep `examples/*.json` and `examples/pilots/`, which tests use.
- Move the two archived recipes that tests need into `tests/fixtures/`, then delete `examples/archive/`.
- Drop `examples/hummingbird/` or reduce it to a recipe.
- Decide whether to keep `examples/references/*.jpg` (generated clay studies).
- Prune `library/thumbs` and `library/references` to the active part IDs, and regenerate `preview/*.png` if the palette changes.

**Exit:** every remaining asset is referenced by code, tests or docs.

### Phase 4: One test home and CI

- Create a top-level `tests/` folder. Move `polyforge/tests.py` there so tests no longer ship inside the add-on, and keep `pf.py test` as the entry point.
- Move the useful `tools/tests/*` scripts into `tests/blender/` and `tests/godot/`. Fix or delete the two broken scripts.
- Add a GitHub Actions workflow that installs the `bpy` wheel and runs `pf.py test --fast`. The Godot checks stay manual.

**Exit:** one documented command runs everything that can run headless, and CI runs it on each PR.

### Phase 5: Docs

- Rewrite `README.md` as a short overview: what it is, install, quick start, a command table and the layout.
- Move the details into `docs/`: `editor.md`, `recipes-and-parts.md`, `animation-and-runtime.md`, `ai-loop.md` and `architecture.md`. `architecture.md` replaces the stale `PLAN.md`.
- Trim `AGENTS.md` to agent-specific workflow that links to `docs/`.
- Use one name throughout.

**Exit:** no doc describes removed features or the old Godot-first design.

### Phase 6: Core code tidy (behavior-preserving)

- `cli.py`: replace the dense one-line `add_parser` chains with a table of commands and their help text.
- `ai/`: make it a package. Resolve the duplicate `ai/pf.py` wrapper versus the root `pf.py`.
- Audit the compatibility layers: v1 migration, legacy paint, `head.LEGACY` and `COMPLEMENTARY`. Keep what shipped recipes need and delete the rest, with tests that load every example.
- Construction modes: document when to use each one. Consider merging `skin` into `solid` only after the serpent case has an answer. That would be its own proposal, not part of this refactor.
**Exit:** fast suite green, and every example builds, rigs and exports the same as at baseline.

### Phase 7: Rename `polyforge` to `globberator`

- Rename the package, the add-on module ID and every import, and update `tools/install.py` so it removes the old add-on folder.
- Recipes are unaffected. Existing Blender installs need to run `tools/install.py` again, and the release notes must say so.

**Exit:** no `polyforge` references remain outside the changelog. Fast suite green.

## Decision log

| # | Question | Decision |
| --- | --- | --- |
| 1 | Draft parts | **Keep and reorganize** into region modules (Phase 1). |
| 2 | Research data | **Freeze `part_library.json` as package data and drop the rest**, including the species files and the source ledgers (Phase 2). |
| 3 | PR #26 | **Fix its must-fix items and merge it first** (Phase 0). |
| 4 | Package rename | **Yes**, as the last phase (Phase 7). |
