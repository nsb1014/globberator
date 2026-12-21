# Phase 9 verification: compatibility, packaging and workflow (initial slice)

Evidence and verification status for [phase 9 of the construction roadmap](../construction-roadmap.md#phase-9).
This PR opens Phase 9 on the reconciled integration baseline for review. **It is not a release publication, does not merge the stack, and does not replace the explicit holdout requirement.**

## Exact integration baseline

- **Stack base:** `claude/phase-8-benchmarks` at `5cf7a7e` ([PR #66](https://github.com/nsb1014/globberator/pull/66))
- **Reconciled roadmap updates:** preserves both [PR #58](https://github.com/nsb1014/globberator/pull/58)'s reduced-scope closeout and disposition (`27501da`, `e6fcc7d`) and PR #66's Phase 8 harness and carried dispositions in `docs/construction-roadmap.md`.
- **Reconciled distribution tooling:** ports offline HTML preview, `--version`, executable-adjacent library discovery, MCP `preview`, and packaging tools from [`release/cli-v0.1.1`](https://github.com/nsb1014/globberator/tree/release/cli-v0.1.1) (`f972bc4`) without enabling any automated release publication workflow.

## Verified in this PR

### 1. Literal-dot edit-path workflow fix (`rust/crates/gb-tools/src/ops.rs`)

Addresses the highest-impact workflow obstacle surfaced in the Phase 8 Pass B edit probes (`bone:tail_1.rotation` silently mutating a nested `bone:tail_1` -> `rotation` key):

- `apply` (`set` and `scale`) now accepts **RFC 6901 JSON Pointers** (`/motion/clips/canter/overlay/bone:tail_1.rotation`), **explicit segment arrays** (`["motion", "clips", "canter", "overlay", "bone:tail_1.rotation"]`), and **backslash-escaped dots** (`\.`) in legacy dot-paths.
- Legacy unescaped dot-paths that split an existing literal dotted key or a track key inside `overlay`/`tracks` (even on a brand-new `overlay`) are rejected with an error naming the exact JSON Pointer instead of silently writing the wrong field.
- Every `set` / `scale` entry in `changes` now includes the canonical RFC 6901 `"pointer"` of the exact mutated field.

### 2. Compatibility matrix and lossy downgrade rejection (`rust/crates/gb-tools/src/migrate.rs`, `tests/compatibility_v9.rs`)

- `migrate RECIPE --to 1 --out NEW.json` inspects version 2 recipes and rejects lossy downgrades with `recipe.lossyDowngrade` listing every incompatible feature pointer (`/skeleton`, `/sculpt`, `/spine/<i>/x|roll|left|right|dorsal|ventral|exponent|contour`, `/parts/<i>/part` for `membrane`/`volume`, `connect`, `mount.socket`, non-`world` `mount.frame`, or any bone shift > `1e-6`). Lossless downgrades succeed cleanly.
- `compatibility_v9.rs` exercises v1 -> v2 migration idempotence (migrating twice is byte-identical) across `blank`, `quadruped`, a minimal spine-only partial draft, and the three legacy showcases (`beagle`, `moth`, `ray`), verifies exported clip names, joint hierarchy, bounded bone deltas, and clean `motion audit` on migrated `quadruped`, and verifies literal-dot `apply` behavior.

### 3. Clean Linux package smoke (`rust/tools/phase9_package_smoke.sh`)

Built `viewer.html` (`npm ci --prefix rust/tools && npm run viewer --prefix rust/tools`), compiled release `gb-cli` (`rustc 1.100.1`), packaged `globberator-v0.1.0-linux-x64.tar.gz` via `rust/tools/package_cli.py`, and executed `rust/tools/phase9_package_smoke.sh` outside the checkout in paths containing spaces under `env -i PATH=/usr/bin:/bin`:

- Confirmed `LICENSE`, `AGENTS.md`, `viewer.html`, and `library/` (validated against `LOCK.json`) are present while `docs/benchmarks`, `work`, and `.globberator` are excluded.
- Verified `--version`, executable-adjacent library discovery (`search hoof` -> `foot_hoof`), `blank` default construction, literal-dot `apply` via JSON Pointer (and rejection of unescaped split), project-local `preset derive`/`apply`, animated `quadruped` export + `motion audit` (`clean: true`), offline `preview` verified by `test_preview.py`, and CLI/MCP parity (`tools/list`, `new`, `preview`).

### Commands and results

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-cli
# 5 passed, 0 failed

cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --lib
# 67 passed, 0 failed

cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools \
  --test library_lock --test compatibility_v9 --test benchmark_rules \
  --test benchmark_v8 --test benchmark_preflight_v8 -- --test-threads 2
# 31 passed, 0 failed (1 + 3 + 3 + 11 + 13)

cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test gates showcases_pass_hard_gates
# 1 passed, 0 failed (beagle maxErrorM 3.4e-8, moth 7.1e-9, ray 1.3e-7; tol 1e-4)

rust/tools/phase9_package_smoke.sh rust/target/dist/globberator-v0.1.0-linux-x64.tar.gz /tmp/phase9-pkg-smoke
# PASS
```

## Remaining Phase 9 items (not yet complete)

- **Windows package smoke:** cross-build / native `x86_64-pc-windows-gnu` archive packaging and clean extraction smoke with spaces in paths and no developer env vars.
- **Standalone viewer browser check:** verify empty start, missing WebGL 2 fallback message, and single/multi-LOD switching in a browser runtime.
- **Performance profiling (item 2):** per-stage timings (parse, resolution, field sampling, meshing, sculpt replay, skinning, motion, baking, review), single vs. multi-worker medians, peak memory, output size, and resource-limit error handling.
- **Optional Blender handoff round-trip (item 3):** untouched import, deliberate pivot correction, and nonzero motion rebake.
- **Remaining Phase 3 deferral (item 1):** strict unknown-field validation inside `body.params`, `motion`, `skin`, `anatomy`, `expectations`, `rig`, and catalog control values.
- **`mount review` disposition:** decide whether to keep, fold into `render`, or drop the Phase 8 pilot command (and fix paired `_L`/`_R` reporting if kept).
- **Explicit holdout requirement:** synthetic compatibility fixtures and the clean package smoke do **not** replace the Phase 8/9 holdout requirement. No paid holdout run was started and no release is published here.
