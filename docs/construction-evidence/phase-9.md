# Phase 9 closeout evidence: compatibility, performance, packaging and workflow

Evidence and disposition report for [phase 9 of the construction roadmap](../construction-roadmap.md#phase-9).
This PR stages Phase 9 verification evidence for independent clearance. **No stack merge, release publication, or paid holdout run is performed here.**

## Closeout status summary

| Phase 9 area | Status | Summary / exact-revision evidence |
| --- | --- | --- |
| **Blank-only public starter & updated help** (`ops.rs`, `cmd.rs`, `mcp.rs`, `AGENTS.md`, `cli-guide.md`, `blank_default.rs`, `legacy_controls.rs`) | **Verified** | Removed public `new --template quadruped` (`templates/quadruped.json` deleted); CLI/MCP help updated for blank-only creation and guarded `migrate --to 1\|2` (asserted in unit tests and packaged smoke); explicit `--template quadruped` fails cleanly via CLI and MCP pointing to `new --template blank` without writing output; legacy four-legged loading/rigging/animation/export (`legacy/quadruped.recipe.json`, `examples/beagle/recipe.json`) remains unchanged. |
| **Linux musl, Linux GNU & native Windows packages** (`package_cli.py`, `phase9_package_smoke.sh`, [Windows CI job](https://github.com/nsb1014/globberator/actions/runs/50909586350/job/157150509839)) | **Verified (at `4b24ba8`)** | Exact-target enforcement, explicit 6-file showcase manifest, locked library check, symlink rejection, post-archive inventory verified on `.tar.gz` and `.zip`. All three OS/ABI archives (`1,131` files each) passed clean extraction smoke in paths with spaces and stripped env, plus recovery check against published `v0.1.1` Linux and Windows archives ([independent report `2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification)). *Note:* crate version currently reports `0.1.0` (< published `0.1.1`); resolve versioning before distribution. |
| **Packaged CLI & MCP agent workflow (Linux + Windows)** (`phase9_agent_workflow.sh`, [`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification)) | **Verified (at `4b24ba8`)** | Built from `blank`: identical diagnosis (`reference.region`, `snout`, `/parts/1`), JSON Pointer + literal-dot track fix, matched before/after comparison (`IoU 0.987213 → 1.0 → 0.987213`), and **byte-identical** undo (`read_bytes()`) across packaged CLI and MCP (5 calls each) on Windows (`0.461 s` / `0.378 s`), Linux musl (`1.029 s` / `0.746 s`), and Linux GNU (`0.298 s` / `0.283 s`). |
| **Browser viewer verification** (`test_viewer_browser.mjs`) | **Verified** | Empty viewer prompt, missing WebGL 2 fallback message, single-LOD (`#lod` hidden), and multi-LOD (`LOD 0/1/2` switching) verified in headless Chrome (`157` locally; Chromium `138` / Windows Chrome in [`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification)) with `0` uncaught errors. |
| **Packaged Phase 4 reconstruction & non-overwriting recovery** (`phase9_agent_workflow.sh`, [`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification)) | **Verified (at `4b24ba8`)** | Curved v2 swimmer with sail, hinged mirrored fin tree, and anchored membrane passed `motion audit` (`clean: true`) and `check` (`pass: true`) on Linux and Windows; `migrate` refused overwriting existing files (`sha256` unchanged); unchanged v1 `moth` rebuilt on both current packages and published `v0.1.1` Linux/Windows archives. |
| **Blender 4.3.2 handoff & Khronos/Three.js cross-runtime checks** ([`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification)) | **Verified with documented limitations (at `4b24ba8`)** | Untouched import, keyed walk FK edit + rebake, and paw pivot edit (`+0.005 m` X inverse bind) passed round-trip checks; Khronos validator `2.0.0-dev.3.10` found `0` errors across all 6 GLBs; Three.js parity `< 1e-6 m` across all 9 clip/file pairs. **Explicit limitations carried below:** stale Blender `rigJson` pivot metadata after pivot editing, and 1 Khronos `NODE_SKINNED_MESH_NON_ROOT` warning on node 44 of Blender exports. |
| **Compatibility matrix, downgrade & `apply` paths** (`compatibility_v9.rs`) | **Verified** | v1→v2 idempotence across 6 recipes; v1 vs. v2 GLB parity (clips, joint parent hierarchy, sockets & joint positions `< 0.02 m` + 3×3 world bases `< 5°`, LOD0 per-bone influence weight share `< 0.02`, clean `motion audit`, identical `stanceWindows`) across `quadruped`, `moth`, `beagle`, and `ray` (native core), with negative controls for in-place socket rotation and weight redistribution; local preset + custom skeleton; lossy v2→v1 downgrade rejected with pointers; literal-dot `apply` + schema-guided numeric key creation/replay on missing `motion.clips`. |
| **Nested v2 validation & numeric catalog controls** (`gb-rig/src/params/strict.rs`, `strict_v9.rs`) | **Verified (integrated & revised from [`b1621621`](https://github.com/nsb1014/globberator/commit/b1621621f106790b3543362e4d2138dede62ed05))** | Checks fixed field names in `body`, `body.params`, `motion` (including `bell`), `skin`, `anatomy`, `expectations`, and `rig`, plus numeric catalog control types (`recipe.invalidControl`). Rejects in v2 and emits `recipe.ignoredField` warnings in v1 at exact escaped JSON Pointers while keeping dynamic map keys open. |
| **`mount review` pilot disposition** (`mount_review.rs`, `mount_review_v8.rs`) | **Verified (kept as standalone CLI)** | Fixed mirrored `_L`/`_R` per-side reporting (`097b75f`); `8/8` tests pass. Kept as a standalone inspection command (not folded into `render`); closed-shell ray-parity and fused-part host-normal caveats stay documented. |
| **Performance, internal stage timings, 1 vs. 4 workers & max-resolution limits** (`phase9_perf_profile.py`, `compatibility_v9.rs`) | **Verified** | Command-level timings, internal `*.report.json` per-stage timings (`layout`, `field`, `sculpt`, `sculptRepair`, `mesh`, `skin`, `rom`, `motion`, `lod`, `unwrap`, `bake`, `export`, `build`), 1 vs. 4 worker scaling (`2.84×–3.20×`), peak RSS (`14.9–131.4 MB`), high-res `voxel: 0.004` (`200k` tris), over-limit sparse (`>1B` cells) and sculpted (`>64M` cells) resolution caps, verbose `> 128 KB` stdout + timeout cancellation self-test, and exact error-diagnostic checks verified on 4-vCPU Xeon. |
| **Disposable holdout-staging dry run** ([`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification)) | **Verified (not the sealed holdout)** | Demonstrated clean isolated staging of the extracted package, packaged `AGENTS.md`, and a disposable `BRIEF.json` across Linux and Windows without editing frozen files. Confirms stock `benchmark prepare` cannot register an external unseen brief. |
| **Sealed Phase 8/9 packaged holdout** (Exit test) | **Open (not launched)** | Disposable staging, synthetic compatibility fixtures, and Phase 4 reconstruction do **not** replace the sealed holdout requirement. No real holdout was selected or run. |

---

## 1. Cross-OS packages, browser viewer, agent workflow, and Blender checks

### Independent cross-OS verification at `4b24ba8` ([`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification))

- **Native Windows CI run:** [Actions job `50909586350/157150509839`](https://github.com/nsb1014/globberator/actions/runs/50909586350/job/157150509839) on `windows-2025` (Rust `1.100.1`, `x86_64-pc-windows-gnu`, `1,131` files, archive SHA-256 `b3aedbc01188cc066dff9a89420522ca4a580dc8fabab98d8887664b846442f4`, executable SHA-256 `ee8f3d7d5171783740d71096b15624c1704d6050402d2db2400ff427ce8457e5`).
- **Linux archives verified at `4b24ba8`:**
  - `x86_64-unknown-linux-musl` (`1,131` files): CLI `1.029 s`, MCP `0.746 s` (`2977d4c2` at `4b24ba8` archive SHA-256 `52ffa76139c045e37bb4c55848b34076fe7336de8c5b8499acc058d7713bf3a5`; integrated head musl build SHA-256 `f517cd12abe911b15dcb07d0216eb7dd3a0693ced4761738cbbf2d29a87631e7`, CLI `0.746 s` / MCP `0.744 s`).
  - `x86_64-unknown-linux-gnu` (`1,131` files): CLI `0.298 s`, MCP `0.283 s` (`2977d4c2` archive SHA-256 `eea5e30e933c059141eec8337fbf9587a0920b4b6cf7187233a2e921e54d5924`).
- **Previous-version recovery (`v0.1.1`):** verified against published [v0.1.1](https://github.com/nsb1014/globberator/releases/tag/v0.1.1) Linux (`61777c2a...`) and Windows (`b4acaa70...`) archives rebuilding the unchanged `moth` showcase cleanly into separate directories.
- **Packaging integrity (`package_cli.py`):** enforces exact target binary (`target/<TARGET>/release/globberator*`, no untargeted fallback), distinct archive names per target, explicit 6-file `APPROVED_EXAMPLES` manifest, exact `LOCK.json` file enumeration, symlink rejection, and post-archive member verification on both `.tar.gz` and `.zip`.
- **Versioning note (open before release):** `Cargo.toml` currently builds `0.1.0`, which sorts earlier than published `v0.1.1`. Bump version intentionally before distribution, and retain exact archive checksums for any selected candidate builds.

### Packaged CLI vs. MCP agent-review replay (`phase9_agent_workflow.sh`)

Executed from extracted packages outside the checkout in paths with spaces and stripped env, starting from `new --template blank` with a synthetic `head` + `snout` rig (`radii.2: 0.11 → 0.18`) and literal-dot track (`bone:pelvis.translation`):

- Both packaged CLI and packaged MCP made `5` calls, reported identical fault `reference.region` (`snout`, owner `/parts/1`, control `/parts/1/params/radii/2`), moved side IoU `0.987213 → 1.0 → 0.987213`, produced matching before/after overlays, and restored the normalized `fault.json` **byte-for-byte** on undo (`read_bytes()`).
- Headless browser viewer (`test_viewer_browser.mjs`) verified empty viewer prompt, missing WebGL 2 fallback message, single-LOD (`#lod` hidden), and multi-LOD (`LOD 0/1/2` toggle) with `0` uncaught errors.

### Blender 4.3.2 handoff & cross-runtime checks ([`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification))

- Untouched import passed round-trip and hash verification; `walk` FK edit changed midpoint `fore_paw_L` rotation by `0.27000028 rad` (`< 1e-6 rad` in `idle`); paw pivot edit changed only `fore_paw_L` inverse bind by `+0.005000003 m` along X.
- Khronos validator `2.0.0-dev.3.10` reported `0` errors across all 6 tested GLBs (dense source, both edited Blender exports, swimmer, Beagle, moth). Packaged `motion samples` vs. Three.js (`three_motion_parity.mjs`) passed all 9 clip/file pairs with max error `< 1e-6 m` (tolerance `1e-4 m`).
- **Explicit limitations carried from Blender handoff verification:**
  1. **Stale `rigJson` pivot metadata after Blender pivot editing:** scene and animation extras round-trip, but `rigJson` still records `X = 0.06516330 m` while the edited bind places the pivot at `0.07016329 m`. Treat `rigJson` metadata as stale after Blender pivot edits; the handoff does not rewrite the source recipe or regenerate game LODs.
  2. **Khronos warning on Blender exports:** each Blender-shipped export carries one `NODE_SKINNED_MESH_NON_ROOT` warning on node 44 (`0` errors; the four Rust-exported GLBs had `0` warnings).

---

## 2. Compatibility matrix, nested v2 validation, performance, and dispositions

### Compatibility matrix (`rust/crates/gb-tools/tests/compatibility_v9.rs`)

| Case | Checks verified | Fields, samples & tolerances |
| --- | --- | --- |
| `blank`, `partial_draft` | v1→v2 idempotence (byte-identical on 2nd migrate), zero bone shift (`moved = 0`) | `1e-6` layout tolerance |
| `quadruped` (`6000` tris, `idle,walk`) | v1→v2 idempotence + GLB parity: clip names, joint parent hierarchy, rest & `t = 0.25 s` joint/socket positions + 3×3 world bases, LOD0 per-bone influence weight shares, `motion audit` clean, identical `stanceWindows` | Position `< 0.02 m`, basis `< 5.0°`, per-bone weight share `< 0.02` (curved-spine evaluator shift documented by `migrate.moved`) |
| `moth` (`20000` tris, `wingbeat`) | Same v1 vs. v2 GLB parity checks | Same (`< 0.02 m`, `< 5.0°`, `< 0.02` weight share, 0 audit findings) |
| `beagle` (`20000` tris, `idle,walk`) | Same v1 vs. v2 GLB parity checks | Same (`< 0.02 m`, `< 5.0°`, `< 0.02` weight share, 0 audit findings) |
| `ray` (`20000` tris, `pelagic_cruise`, native core) | Same v1 vs. v2 GLB parity checks | Same (`< 0.02 m`, `< 5.0°`, `< 0.02` weight share, 0 audit findings) |
| Parity negative controls | In-place `30°` socket basis rotation (zero position delta) fails basis parity; `0.15` weight redistribution keeping identical bone keys fails weight-share parity | Verified in `parity_checks_catch_in_place_socket_rotation_and_weight_redistribution` |
| Local preset + custom `skeleton.joints` | `preset derive` + `preset apply` on migrated v2 + mirrored authored fin skeleton build & parent hierarchy verification | Exact parent bone bindings (`fin_L → chest`, `fin_tip_R → fin_R`) |
| Lossy v2→v1 downgrade (`migrate --to 1`) | Rejects v2 features (`/spine/1/x`, `/spine/1/roll`, `/sculpt`, `/parts/0/part`) with `recipe.lossyDowngrade` and refuses to write output; lossless downgrade on plain `blank` v2 succeeds | Exact JSON Pointers checked |
| Literal-dot `apply` & numeric JSON Pointers | Blocks unescaped dot-splits on mixed paths (`walk\.fast` + unescaped `bone:tail_1.rotation`) and pre-existing stray nested keys; round-trips numeric clip keys (`"0"`, `"01"`) on a baseline **without** `motion.clips` (schema-guided `{}` creation); rejects leading-zero array indices (`"01"`), invalid `~2` escapes, and ambiguous unknown missing parents (`/custom_meta/unknown_bag/0/x`) | Exact `pointer` and JSON equality checked |

### Nested v2 validation (`rust/crates/gb-rig/src/params/strict.rs`, `tests/strict_v9.rs`)

Integrated and revised from [`b1621621`](https://github.com/nsb1014/globberator/commit/b1621621f106790b3543362e4d2138dede62ed05):
- Audited all 801 catalog controls across the 328 library parts (`parts_geometry/*.json.gz`): every catalog control is numeric, confirming `recipe.invalidControl` numeric-type enforcement is compatible with the full catalog.
- Revised `b1621621` to add `/motion/bell` (read in `gb-motion/src/anim/rig.rs:441`), check `/body` keys (`part`, `params`), and wire `strict::warnings` into `gb_rig::params::warnings` so version 1 recipes emit `recipe.ignoredField` warnings at exact escaped JSON Pointers while version 2 rejects them before layout. Dynamic map keys (clip names, bones, limb IDs, track keys) stay open; existing typed readers continue to enforce variant-specific schemas (`ops`, `finWave`, `paint`, `anatomy` metrics, `diffusion`, `deformations`).

### Performance, internal stage timings & diagnostic limits (`rust/tools/phase9_perf_profile.py`)

**Hardware:** `Intel(R) Xeon(R) Processor`, `4` vCPUs, `Linux-6.12.120+-x86_64` (`glibc 2.39`), Rust `1.100.1`, release `globberator` binary (`3` runs per stage: 1 cold + 2 warm).

| Workload / stage | Cold (s) | Warm median (s) | Peak RSS (MB) | Output / mesh |
| --- | --- | --- | --- | --- |
| `blank` — `rig resolve` (parse + layout) | 0.032 | 0.030 | 14.92 | — |
| `blank` — `build --no-anim` (`3000` tris) | 0.925 | 0.927 | 65.30 | 688 KB |
| `blank` — `render` (`side,front`, `480×320`) | 0.079 | 0.081 | 51.12 | — |
| `blank` v2 — `--sculpt off` vs `--sculpt bounded` | 0.948 / 1.413 | 0.929 / 1.414 | 65.16 / 65.05 | — |
| `blank` high-res (`voxel: 0.004`, `--no-anim`, `20k` tris) | 2.494 | 2.488 | 66.61 | `82×83×330` grid, `100,170` verts / `200,336` tris |
| `beagle` (dense) — `rig resolve` | 2.027 | 2.034 | 44.73 | — |
| `beagle` (dense) — `build --no-anim` (`20k/8k/3k`, `256px`) | 9.452 | 9.445 | 130.98 | — |
| `beagle` (dense) — `build` full (+6 clips) | 9.517 | 9.532 | 130.74 | 2.43 MB |

**Internal `build` stage timings (`*.report.json` `timings`, ms):**

| Workload | `layout` | `field` | `sculpt` | `sculptRepair` | `mesh` | `skin` | `rom` | `motion` | `lod` | `unwrap` | `bake` | `export` | `build` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `small_blank_static` | 0 | 9 | 0 | 0 | 13 | 2 | 373 | 0 | 124 | 39 | 302 | 89 | 926 |
| `sculpt_bounded` | 0 | 41 | 1 | 456 | 12 | 6 | 367 | 0 | 132 | 47 | 286 | 91 | 1405 |
| `high_res_blank_v004` | 0 | 64 | 0 | 0 | 63 | 10 | 1239 | 0 | 445 | 69 | 514 | 132 | 2479 |
| `dense_beagle_full` | 4 | 59 | 0 | 0 | 79 | 1867 | 5679 | 18 | 583 | 200 | 526 | 203 | 9483 |

Key bottleneck breakdown on `dense_beagle_full`: `rom` sweep accounts for **59.9%** (`5.68 s`) and `skin` (diffusion + paint) for **19.7%** (`1.87 s`), while `field` (`59 ms`), `mesh` (`79 ms`), and `motion` (`18 ms`) are small fractions of total build time; on `sculpt_bounded`, `sculptRepair` adds `456 ms`.

**Worker scaling (`RAYON_NUM_THREADS=1` vs. `4`):**

| Workload | 1 worker warm median (s) | 4 workers warm median (s) | Speedup | Peak RSS 1t / 4t (MB) |
| --- | --- | --- | --- | --- |
| `beagle` (dense, `20k/8k/3k`, 6 clips) | 27.124 | 9.563 | **2.84×** | 88.91 / 131.37 |
| `moth` (many-appendage, `20k/8k/3k`) | 29.714 | 9.291 | **3.20×** | 74.44 / 110.79 |
| `hexapod` (6-leg support-group gait, `6k/3k/1.2k`) | 28.977 | 9.793 | **2.96×** | 75.87 / 120.26 |

**Diagnostic, maximum-resolution & cancellation checks (`phase9_perf_profile.py` + `compatibility_v9.rs`):**
- `malformed_json` (`1.2 ms`), `zero_voxel` (`1.3 ms`), `negative_voxel` (`1.2 ms`), and `oversized_motion_budget` (`0.40 s`) all exit with `rc == 1`, valid JSON error envelopes, and expected error strings.
- **Maximum-resolution caps:**
  - `max_resolution_sparse_exceeded` (`blank` at `voxel: 0.0002`, `1507×1507×6462` > `1B`-cell cap): `rc == 1` in `1.2 ms` with `"grid of 1507×1507×6462 is too large; raise the voxel size"`.
  - `max_resolution_sculpt_exceeded` (`sculpted` at `voxel: 0.001`, `307×328×1298` > `64M`-cell dense sculpt cap): `rc == 1` in `6.58 s` with `"a sculpted grid of 307×328×1298 is too large; raise the voxel size"`.
  - Note: intermediate sparse grids (`voxel: 0.0005`) that pass the `1B`-cell bound also hit the `60M` surface-brick sample cap (`"surface bricks exceed the 60 million sample budget; raise the voxel size"`) cleanly without panic or OOM.
- Self-test (`--self-test`, run in `compatibility_v9.rs`) verifies `123,456`-byte stdout completes without pipe deadlock and bounded timeout cancels cleanly.

### Explicit dispositions & carried limits

- **`mount review`:** **Kept** as a standalone CLI command (`mount review RECIPE UID[,UID...] --out DIR`), with mirrored `_L`/`_R` per-side reporting fixed (`097b75f`, `8/8` tests pass). Closed-shell ray-parity and approximate fused-part host normal caveats remain documented.
- **Intentional behavior changes:**
  - `new --template quadruped` removed (`templates/quadruped.json` deleted); `blank` is default and only public starter; explicit `--template quadruped` fails cleanly via CLI and MCP pointing to `new --template blank`; existing four-legged recipes and quadruped gait support remain unchanged.
  - `apply`: unescaped dot-paths targeting literal dotted keys (e.g., `bone:tail_1.rotation`) and ambiguous numeric tokens on unknown missing parents fail with JSON Pointer guidance instead of silently creating the wrong container shape.
- **Carried unsupported capabilities (excluded from release claims):** bounded sliding attachments & auxiliary bones (cat sliding shoulder remains blocked), 1 cm per-pair clearance symmetry (deferred at 2 cm bound), authored root hinge limits, authored-branch game-LOD foot rechecks, and contact-patch pressure/friction.

---

## 3. Integration baseline, stack heads, and sealed holdout requirement

### Exact stack heads (baseline for review; no merge performed)

| PR | Branch | Head SHA | Role |
| --- | --- | --- | --- |
| base | `main` | `fdad0cd` | Current default branch |
| ref | `release/cli-v0.1.1` | `f972bc4` | Reconciled offline viewer & packaging reference |
| #58 | `docs/construction-roadmap` | `c28117b` | Roadmap + reduced-scope Phase 8 closeout (`e6fcc7d`) + separate `docs/autonomous-iteration-follow-up.md` (`ee14371`–`c28117b`, intentionally kept separate from Phase 9) |
| #59 | `claude/ecstatic-euler-vbnfba` | `f565d18` | Phase 1: blank default, legacy controls, warn-only diagnostics |
| #60 | `claude/phase-2-spines` | `5af4a80` | Phase 2: 3D spines and section profiles |
| #61 | `claude/phase-3-skeleton` | `d97c9fd` | Phase 3: skeleton authoring, branching limbs and constraints |
| #62 | `claude/phase-4-volumes` | `f756483` | Phase 4: volumes, individual parts and surface connections |
| #63 | `claude/phase-5-sculpt` | `97fd1d6` | Phase 5: reproducible local sculpting |
| #64 | `claude/phase-6-reference` | `bf874d9` | Phase 6: reference comparison and visual review |
| #65 | `claude/phase-7-motion` | `ad7cc9e` | Phase 7: composable motion, support-group gaits, GLB audits and Three.js parity |
| #66 | `claude/phase-8-benchmarks` | `5cf7a7e` | Phase 8: benchmark harness, pilots, reduced-scope closeout evidence |
| #67 | `cursor/phase-9-compatibility-release-3a0b` | *(head of this PR)* | Phase 9: compatibility, nested validation, performance, packaging, browser viewer and agent workflow |

### Sealed holdout requirement (distinct exit requirement — open, not launched)

- The disposable staging dry run ([`2977d4c2`](https://github.com/nsb1014/globberator/tree/2977d4c2a301e7d41993c4733b4651a84386fe50/verification), `verification/phase9_disposable.py`) proved isolated staging of the extracted package, packaged `AGENTS.md`, and a disposable `BRIEF.json` across Linux and Windows without touching frozen `astra-medium-2` files, and confirmed that stock `benchmark prepare` cannot register an external unseen brief.
- Disposable staging is **not** the sealed holdout. The original Phase 9 holdout requirement remains open (requiring a sealed unseen brief, isolated per-target machines with no checkout/developer paths, verified candidate archives, and an external-brief runner under `gpt-6.3-astra` / `medium` / 120 min wall clock without altering frozen `astra-medium-2`).
