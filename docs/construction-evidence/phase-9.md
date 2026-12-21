# Phase 9 closeout evidence: compatibility, performance, packaging and workflow

Evidence and disposition report for [phase 9 of the construction roadmap](../construction-roadmap.md#phase-9).
This PR stages Phase 9 verification evidence for independent clearance. **No stack merge, release publication, or paid holdout run is performed here.**

## Closeout status summary

| Phase 9 area | Status | Summary / owner decision |
| --- | --- | --- |
| **Linux musl & GNU candidate packages** (`package_cli.py`, `phase9_package_smoke.sh`) | **Verified** | Exact-target enforcement, explicit 6-file showcase manifest, locked library check, symlink rejection, post-archive member inventory verified on `.tar.gz` and `.zip`; clean `env -i` smoke in paths with spaces passed on static musl (`globberator-v0.1.0-linux-x64.tar.gz`) using a blank-derived synthetic animated control + opt-in Beagle showcase playback. |
| **Blank-only public starter (scope change)** (`ops.rs`, `cmd.rs`, `mcp.rs`, `blank_default.rs`, `legacy_controls.rs`) | **Verified** | Removed public `new --template quadruped` (`templates/quadruped.json` deleted); `blank` is default and only public starter; explicit `--template quadruped` fails cleanly via CLI and MCP pointing to `new --template blank` without writing output; legacy four-legged loading/rigging/animation/export (`legacy/quadruped.recipe.json` + `examples/beagle/recipe.json`) remains unchanged. |
| **Packaged CLI & MCP agent workflow (Linux)** (`phase9_agent_workflow.sh`) | **Verified** | Built from `blank`: identical diagnosis (`reference.region`, `snout`, `/parts/1`), JSON Pointer + literal-dot track fix, matched before/after comparison (`IoU 0.987213 → 1.0`), and byte-identical undo across packaged CLI (5 calls, `0.749 s`) and MCP (5 calls, `0.731 s`). |
| **Browser viewer verification** (`test_viewer_browser.mjs`, Chrome 157) | **Verified** | Empty viewer prompt, missing WebGL 2 fallback message, single-LOD (`#lod` hidden), and multi-LOD (`LOD 0/1/2` switching) verified in headless Chrome with 0 uncaught errors. |
| **Packaged Phase 4 reconstruction & non-overwriting recovery** (`phase9_agent_workflow.sh`) | **Verified** | Curved v2 swimmer with sail, hinged mirrored fin tree, and anchored membrane built (single + 3-LOD) and passed `motion audit` (`clean: true`) + `check` (`pass: true`); `migrate` refused overwriting existing files (`sha256` unchanged); unchanged v1 `moth` rebuilt cleanly. |
| **Compatibility matrix & downgrade rejection** (`compatibility_v9.rs`) | **Verified** | v1→v2 idempotence across 6 recipes; v1 vs. v2 GLB parity (clips, joint parent hierarchy, sockets & joint positions `< 0.02 m` + 3×3 world bases `< 5°`, LOD0 per-bone influence weight share `< 0.02`, clean `motion audit`, identical `stanceWindows`) across `quadruped`, `moth`, `beagle`, and `ray` (native core), with negative controls for in-place socket rotation and weight redistribution; local preset + custom skeleton; lossy v2→v1 downgrade rejected with pointers; literal-dot `apply` + schema-guided numeric key creation/replay on missing `motion.clips`. |
| **Command-level performance, 1 vs. 4 workers & diagnostic limits** (`phase9_perf_profile.py`) | **Partially verified** | Command-level timings, 1 vs. 4 worker scaling (`2.07×–2.25×`), peak RSS (`13.8–89.6 MB`), verbose >128 KB stdout + timeout cancellation self-test, and exact error-diagnostic checks (`rc == 1` + expected JSON message) verified on 4-vCPU Xeon. Fine-grained internal `build` sub-stage instrumentation (sampling vs. meshing vs. skinning vs. baking) and maximum-resolution profiling remain **outstanding**. |
| **`mount review` pilot disposition** (`mount_review.rs`, `mount_review_v8.rs`) | **Verified (kept as standalone CLI)** | Fixed mirrored `_L`/`_R` per-side reporting (`097b75f`); `8/8` tests pass. Kept as a standalone inspection command (not folded into `render`); closed-shell ray-parity and fused-part host-normal caveats stay documented. |
| **Native Windows build & packaged workflow** (`x86_64-pc-windows-gnu`) | **Blocked (Linux VM)** | `.zip` manifest/symlink format logic is verified in `compatibility_v9.rs`, kept strictly distinct from native Windows execution. Needs a Windows host/runner to build `globberator.exe`, run `phase9_package_smoke` / CLI+MCP workflow / Phase 4 reconstruction, and verify checksums. |
| **Optional Blender handoff round-trip** (Phase 9 item 3) | **Blocked (Linux VM)** | `blender` / `bpy` is not installed on this VM. Requires a Blender-equipped host to verify untouched import, deliberate pivot correction, nonzero motion rebake, and metadata round-trip reporting. |
| **Phase 3 nested-validation deferral** (`body.params`, `motion`, `skin`, `anatomy`, `expectations`, `rig`, catalog control values) | **Proposed for explicit deferral** | Top-level, spine, limb, part, mount, tip, connect, blob, skeleton, membrane, volume, sculpt, and catalog control keys remain strictly validated in v2. Remaining dynamic sub-blocks are proposed for deferral until a unified schema registry exists, to avoid false rejections on valid controls. |
| **Packaged Phase 8/9 holdout** (Exit test) | **Blocked / owner decision needed** | Synthetic compatibility fixtures and Phase 4 reconstruction do **not** replace the holdout requirement. No paid holdout was launched. Environment and handoff instructions are ready below; requires owner decision before any release claim. |

---

## 1. Packages, browser viewer, and packaged agent workflow

### Candidate archives & packaging integrity

`rust/tools/package_cli.py` enforces:
- Exact target binary (`target/<TARGET>/release/globberator*`, no fallback to untargeted host release binaries).
- Distinct archive names per target: `globberator-v0.1.0-linux-x64.tar.gz` (`x86_64-unknown-linux-musl`), `globberator-v0.1.0-linux-gnu-x64.tar.gz` (`x86_64-unknown-linux-gnu`), `globberator-v0.1.0-windows-x64.zip` (`x86_64-pc-windows-gnu`).
- Explicit 6-file showcase manifest (`APPROVED_EXAMPLES`: `beagle`, `moth`, `ray` recipe+study) and exact `library/LOCK.json` file enumeration.
- Symlink rejection (`ensure_no_symlink_in_tree`) and post-archive inventory assertion matching exact `.tar.gz` / `.zip` file members to expected entries.
- Negative test `package_cli_excludes_untracked_examples_and_rejects_external_symlinks` confirms nested untracked files (`examples/temporary-run/untracked-test.glb`) and unlocked library files are excluded in **both** `.tar.gz` and `.zip`, and external symlinks fail packaging.

Verified Linux static musl candidate build (built with `rust/tools/package_cli.py x86_64-unknown-linux-musl`):
- **Archive:** `globberator-v0.1.0-linux-x64.tar.gz`
- **Target:** `x86_64-unknown-linux-musl`
- **SHA-256:** `7d56ed0287297431fb858e97658403ca1dee5b7dde5e5ad07930343357aacd21`
- **Archive file count:** `1131` (binary, `LICENSE`, `AGENTS.md`, `viewer.html`, 6 approved showcase files, locked `library/` + `LOCK.json`, crate `licenses/`; zero banned `docs/benchmarks`, `work`, or `.globberator` entries).
- **Clean extraction smoke (`rust/tools/phase9_package_smoke.sh`):** extracted outside checkout into paths with spaces under `env -i PATH=/usr/bin:/bin` — **PASS** (`--version`, `search hoof` → `foot_hoof`, default & explicit `blank` byte-identical, CLI & MCP rejection of `--template quadruped` pointing to `new --template blank` with no output written, literal-dot `apply` JSON Pointer + unescaped split rejection, local preset derive/apply, blank-derived synthetic animated swimmer export + `motion audit clean: true`, opt-in Beagle four-legged showcase playback + `motion audit clean: true`, offline HTML `preview` + `test_preview.py`, CLI/MCP `tools/list` + `new` + `preview`).
- **Native Windows execution:** **Blocked** (no Windows host on this Linux VM; `.zip` archive-inventory test does not claim Windows runtime verification).

### Packaged CLI vs. MCP agent-review replay (`rust/tools/phase9_agent_workflow.sh`)

Executed from the extracted musl archive outside the checkout (`env -i PATH=/usr/bin:/bin`, paths with spaces) starting from `new --template blank` with a synthetic `head` + `snout` blob rig locked on `side` + held-out `front`, a seeded snout length fault (`radii.2: 0.11 → 0.18`), and a literal-dot track (`bone:pelvis.translation`):

| Interface | Fault detected | Owner & control | Side IoU (before → after → undo) | Tool calls | Elapsed | Static evidence |
| --- | --- | --- | --- | --- | --- | --- |
| **Packaged CLI** | `reference.region` (`snout`) | `/parts/1`, `/parts/1/params/radii/2` | `0.987213 → 1.0 → 0.987213` | 5 | `0.749 s` | `cli_before/overlay_side.png`, `cli_after/overlay_side.png` |
| **Packaged MCP** | `reference.region` (`snout`) | `/parts/1`, `/parts/1/params/radii/2` | `0.987213 → 1.0 → 0.987213` | 5 | `0.731 s` | `mcp_before/overlay_side.png`, `mcp_after/overlay_side.png` |

- Both CLI and MCP applied the snout fix and literal-dot `/motion/clips/bob/tracks/bone:pelvis.translation` edit cleanly via JSON Pointer, reported identical findings and owners, cleared the fault at the same `lockId`, and restored the baseline recipe byte-for-byte on undo. No workarounds were needed.

### Headless Chrome browser viewer check (`rust/tools/test_viewer_browser.mjs`)

Verified in `Google Chrome 157.0.8103.50` (headless with SwiftShader WebGL 2 + CDP):
- **Empty standalone `viewer.html`:** `mainHidden: false`, `footerHidden: true`, `openHidden: false`, status `"Choose a self-contained GLB with Open GLB. Your file stays on this device."`.
- **Single-LOD preview (`swimmer_single`):** `mainHidden: true`, `footerHidden: false`, `lodHidden: true`, `lodCount: 1`, `clips: ["swim"]`.
- **Multi-LOD preview (`swimmer_multi`, `6000,3000,1200`):** `mainHidden: true`, `footerHidden: false`, `lodHidden: false`, switched cleanly across `["LOD 0", "LOD 1", "LOD 2"]`, `clips: ["swim"]`.
- **Missing WebGL 2 (stubbed `getContext → null`):** `mainHidden: false`, `footerHidden: true`, status `"WebGL 2 is unavailable. Enable hardware acceleration or try another browser."`.
- **Uncaught browser exceptions:** `0`.

### Packaged Phase 4 reconstruction & non-overwriting recovery (`rust/tools/phase9_agent_workflow.sh`)

- Constructed the Phase 4 curved-spine v2 swimmer (`mid` station `x = 0.35`, `sail`, mirrored hinged `fin` tree, anchored mirrored `membrane` web), exported single-LOD and 3-LOD `swim` GLBs from the extracted musl binary: `motion audit` → `clean: true`, `check` → `pass: true`.
- Confirmed `migrate swimmer_v1.json --to 2 --out swimmer_v2.json` refuses to overwrite an existing file (`sha256` `14825f88f6ea12151cb5718bcbaa24be78bab01fca3d087d4b49b17fb81d5e63` unchanged) and rebuilding an unchanged v1 `moth` showcase in a fresh directory recovers cleanly.

---

## 2. Compatibility matrix, performance profiling, and explicit dispositions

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

### Performance & resource-limit profiling (`rust/tools/phase9_perf_profile.py`)

**Hardware:** `Intel(R) Xeon(R) Processor`, `4` vCPUs, `Linux-6.12.120+-x86_64`, Rust `1.100.1`, static musl release binary (`3` runs per stage: 1 cold + 2 warm).

| Workload / stage | Cold (s) | Warm median (s) | Peak RSS (MB) | Output GLB |
| --- | --- | --- | --- | --- |
| `blank` — `rig resolve` (parse + layout) | 0.124 | 0.123 | 13.77 | — |
| `blank` — `build --no-anim` (`3000` tris) | 1.476 | 1.852 | 66.04 | 688 KB |
| `blank` — `render` (`side,front`, `480×320`) | 0.385 | 0.360 | 47.81 | — |
| `blank` v2 — `--sculpt off` vs `--sculpt bounded` | 2.313 / 3.347 | 1.719 / 2.360 | 65.71 / 65.07 | — |
| `beagle` (dense) — `rig resolve` | 2.875 | 2.864 | 41.73 | — |
| `beagle` (dense) — `build --no-anim` (`20k/8k/3k`, `256px`) | 13.742 | 14.783 | 73.94 | 2.08 MB |
| `beagle` (dense) — `build` full (+6 clips) | 14.413 | 14.016 | 75.62 | 2.43 MB |
| `beagle` — `render --glb` (`3` views, `640×420`) | 0.157 | 0.154 | 71.90 | — |

**Worker scaling (`RAYON_NUM_THREADS=1` vs. `4`):**

| Workload | 1 worker warm median (s) | 4 workers warm median (s) | Speedup | Peak RSS 1t / 4t (MB) |
| --- | --- | --- | --- | --- |
| `beagle` (dense, `20k/8k/3k`, 6 clips) | 29.586 | 14.322 | **2.07×** | 76.21 / 74.57 |
| `moth` (many-appendage, `20k/8k/3k`) | 31.342 | 14.595 | **2.15×** | 74.24 / 89.59 |
| `hexapod` (6-leg support-group gait, `6k/3k/1.2k`) | 30.963 | 13.784 | **2.25×** | 71.62 / 74.41 |

**Invalid inputs & resource limits:**

| Case | Exit code | Elapsed (s) | Structured stderr |
| --- | --- | --- | --- |
| `malformed_json` | 1 | 0.0006 | `{"error":"key must be a string at line 1 column 2"}` |
| `zero_voxel` | 1 | 0.0007 | `{"error":"voxel size must be finite and positive"}` |
| `negative_voxel` | 1 | 0.0007 | `{"error":"voxel size must be finite and positive"}` |
| `oversized_motion_budget` (`1,000,000 s` @ `30 fps`) | 1 | 0.6135 | `{"error":"motion.clips.long: more than 8 million bone samples; check key times, chain delay, length and fps"}` |

### Explicit dispositions & known limits

- **`mount review`:** **Kept** as a standalone CLI command (`mount review RECIPE UID[,UID...] --out DIR`). Mirrored `_L`/`_R` parts now report per-side seats/tips (`097b75f`, `8/8` tests pass). Closed-shell ray-parity assumption and approximate fused-part host normals stay documented.
- **Phase 3 nested-validation deferral (`body.params`, `motion`, `skin`, `anatomy`, `expectations`, `rig`, catalog control values):** **Proposed for explicit deferral** to a post-Phase-9 unified schema registry pass. Existing strict v2 checks cover top-level, spine, limb, part, mount, tip, connect, blob, skeleton, membrane, volume, sculpt, and catalog control keys.
- **Intentional behavior changes:**
  - `new --template quadruped` was removed as a public starter (`templates/quadruped.json` deleted); `blank` is the default and only public starter, explicit `--template quadruped` fails cleanly via CLI and MCP pointing to `new --template blank`, and existing four-legged recipes (`tests/fixtures/legacy/quadruped.recipe.json`, `rust/examples/beagle/recipe.json`) and quadruped gait support remain unchanged.
  - `apply`: unescaped dot-paths targeting literal dotted keys (e.g., `bone:tail_1.rotation` in `overlay`/`tracks`) are now rejected with JSON Pointer guidance instead of silently creating a nested sub-object, and ambiguous numeric tokens on unknown missing parents are rejected with guidance.
- **Optional Blender handoff:** **Blocked** on this VM (`blender` absent); metadata round-trip loss reporting remains to be verified on a Blender host.
- **Carried unsupported capabilities (excluded from release claims):** bounded sliding attachments & auxiliary bones (cat sliding shoulder remains blocked), 1 cm per-pair clearance symmetry (deferred at 2 cm bound), authored root hinge limits, authored-branch game-LOD foot rechecks, and contact-patch pressure/friction.

---

## 3. Integration baseline, proposed stack heads, and holdout handoff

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
| #67 | `cursor/phase-9-compatibility-release-3a0b` | *(head of this PR)* | Phase 9: compatibility, performance, packaging, browser viewer and agent workflow |

### Packaged holdout handoff (distinct exit requirement — outstanding, not launched here)

The synthetic compatibility fixtures, Phase 4 swimmer reconstruction, and CLI/MCP workflow replay do **not** replace the packaged holdout requirement. No paid holdout run was started and the real holdout stays sealed.

- **Current staging gap (explicitly recorded):** `benchmark prepare` in `rust/crates/gb-tools/src/benchmark.rs` currently reads the locked public briefs (`docs/benchmarks/briefs.json`), copies repository docs/context, and copies only the specified binary—so it cannot yet select an external unseen brief or stage the packaged `AGENTS.md` and adjacent `library/`.
- **Ownership & next steps:** A separate implementation task owns native Windows CI, optional Blender round-trip verification, and the isolated disposable holdout-staging dry run (verifying packaged instructions, engine, adjacent library discovery, and brief identity on a disposable non-holdout input without altering frozen files).
- **Owner ruling (recorded):** The original Phase 9 exit requirements remain intact—a Linux-only reduced-scope closeout is **not** approved. Native Windows execution, optional Blender round-trip verification, fine-grained internal `build` sub-stage / max-resolution profiling, and the packaged holdout remain open exit requirements tracked separately from the Linux evidence above.
