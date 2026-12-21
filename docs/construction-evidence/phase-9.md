# Phase 9 verification: compatibility, packaging and workflow (initial slice)

Evidence and verification status for [phase 9 of the construction roadmap](../construction-roadmap.md#phase-9).
This PR opens Phase 9 on the reconciled integration baseline for review. **It is not release evidence, does not merge the stack, and does not replace the explicit holdout requirement.**

## Exact integration baseline

- **Stack base:** `claude/phase-8-benchmarks` at `5cf7a7e` ([PR #66](https://github.com/nsb1014/globberator/pull/66))
- **Reconciled roadmap updates:** preserves both [PR #58](https://github.com/nsb1014/globberator/pull/58)'s `#agent-review` procedure, Phase 7 item 7 & follow-up limits, Phase 8 development trials & reduced-scope closeout (`27501da`, `e6fcc7d`), and Phase 9 item 6 (`Verify the agent workflow`) alongside PR #59–#66's implementation dispositions in `docs/construction-roadmap.md`.
- **Reconciled distribution tooling:** ports offline HTML preview, `--version`, executable-adjacent library discovery, MCP `preview`, and packaging tools from [`release/cli-v0.1.1`](https://github.com/nsb1014/globberator/tree/release/cli-v0.1.1) (`f972bc4`) without enabling any automated release publication workflow.

## Verified in this PR

### 1. Literal-dot edit-path workflow fix (`rust/crates/gb-tools/src/ops.rs`)

Addresses the workflow obstacle surfaced in the Phase 8 Pass B edit probes (`bone:tail_1.rotation` silently mutating a nested `bone:tail_1` -> `rotation` key):

- `apply` (`set` and `scale`) accepts **RFC 6901 JSON Pointers** (`/motion/clips/canter/overlay/bone:tail_1.rotation`, with single-pass `~0`/`~1` unescaping and invalid-escape rejection), **explicit segment arrays** (`["motion", "clips", "canter", "overlay", "bone:tail_1.rotation"]`), and **backslash-escaped dots** (`\.`) in legacy dot-paths.
- String tokens are resolved against their target container: numeric object keys (e.g., clip `"01"` or `"0"`) remain literal object keys and round-trip cleanly when replaying the emitted `"pointer"`, while array traversal enforces canonical RFC 6901 indices (`"0"` or `[1-9][0-9]*`, rejecting leading zeroes like `"01"`).
- Legacy dot-paths keep the dotted-key guard active even when earlier segments contain escapes (such as a clip named `walk.fast`) and even when a stray nested key already exists from the older behavior, refusing silent splits and printing the exact suggested JSON Pointer.
- Every `set` / `scale` entry in `changes` reports the canonical RFC 6901 `"pointer"` of the exact mutated field.

### 2. Compatibility matrix (initial slice) and lossy downgrade rejection (`rust/crates/gb-tools/src/migrate.rs`, `tests/compatibility_v9.rs`)

- `migrate RECIPE --to 1 --out NEW.json` rejects lossy v2→v1 downgrades with `recipe.lossyDowngrade` listing every incompatible feature pointer (`/skeleton`, `/sculpt`, v2 spine fields, `membrane`/`volume`, `connect`, `mount.socket`, non-`world` `mount.frame`, or moved bones > `1e-6`), while allowing lossless downgrades.
- `compatibility_v9.rs` verifies:
  - **v1→v2 migration idempotence** (second migration reports `unchanged: true` and is byte-identical) on six recipes: `blank`, `quadruped`, a spine-only partial draft, `beagle`, `moth`, and `ray`.
  - **v1 vs. migrated v2 GLB parity** on **`quadruped`** (`idle,walk`) and **`moth`** (`wingbeat`): identical clip names, identical joint parent hierarchy and socket set, identical LOD0 dominant-bone skin ownership set, rest and `t = 0.25 s` joint/socket positions within `0.02 m`, clean `motion audit`, and identical `stanceWindows`.
  - **Exact-target packaging, explicit manifest & symlink guards:** `package_cli.py` requires the exact target binary (`x86_64-unknown-linux-musl` fails when only an untargeted or GNU binary exists), packages only the explicit 6-file showcase manifest (`APPROVED_EXAMPLES`) and locked library entries, rejects symlinks, verifies exact archive member inventory against expected files, and excludes nested untracked files (`examples/temporary-run/untracked-test.glb`) in both `.tar.gz` and `.zip` formats.

### 3. Clean Linux package smoke (`rust/tools/phase9_package_smoke.sh`)

`package_cli.py` requires the exact target binary (`target/<TARGET>/release/globberator*`) with no untargeted fallback and emits distinct archive names per Linux ABI (`globberator-v0.1.0-linux-x64.tar.gz` for `x86_64-unknown-linux-musl`, `globberator-v0.1.0-linux-gnu-x64.tar.gz` for `x86_64-unknown-linux-gnu`, `globberator-v0.1.0-windows-x64.zip` for `x86_64-pc-windows-gnu`).

Built `viewer.html`, compiled `cargo build --manifest-path rust/Cargo.toml --locked --release --target x86_64-unknown-linux-gnu -p gb-cli`, packaged `globberator-v0.1.0-linux-gnu-x64.tar.gz`, and executed `rust/tools/phase9_package_smoke.sh` outside the checkout in paths with spaces under `env -i PATH=/usr/bin:/bin`:

- Confirmed `LICENSE`, `AGENTS.md`, `viewer.html`, and `library/` (matching `LOCK.json`) are present while `docs/benchmarks`, `work`, and `.globberator` are absent.
- Verified `--version`, executable-adjacent library discovery (`search hoof` → `foot_hoof`), `blank` default construction, literal-dot `apply` via JSON Pointer (and rejection of unescaped split), project-local `preset derive`/`apply`, animated `quadruped` export + `motion audit` (`clean: true`), offline `preview` verified by `test_preview.py`, and CLI/MCP parity (`tools/list`, `new`, `preview`).

### Commands and results

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-cli
# 5 passed, 0 failed

cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --lib
# 67 passed, 0 failed

cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools \
  --test library_lock --test compatibility_v9 --test benchmark_rules \
  --test benchmark_v8 --test benchmark_preflight_v8 -- --test-threads 2
# 34 passed, 0 failed (1 + 6 + 3 + 11 + 13)

cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test gates showcases_pass_hard_gates
# 1 passed, 0 failed (beagle maxErrorM 3.4e-8, moth 7.1e-9, ray 1.3e-7; tol 1e-4)

cargo build --manifest-path rust/Cargo.toml --locked --release --target x86_64-unknown-linux-gnu -p gb-cli
(cd rust && python3 tools/package_cli.py x86_64-unknown-linux-gnu)
rust/tools/phase9_package_smoke.sh rust/target/dist/globberator-v0.1.0-linux-gnu-x64.tar.gz /tmp/phase9-pkg-smoke
# PASS
```

## Remaining Phase 9 items (not yet complete)

- **Packaged agent workflow verification (Phase 9 item 6):** the current smoke exercises blank construction, literal-dot `apply`, local preset, animated export, offline preview, and MCP `new`/`preview`; before Phase 9 exit, replay the full [agent review](../construction-roadmap.md#agent-review) cases (diagnosis, single-control edit, static before/after comparison, and undo recovery) through **both** packaged CLI and MCP on Linux and Windows targets, retaining fault locations, image paths, timings, call counts, and remaining workarounds.
- **Expanded compatibility parity:** add v1 vs. migrated v2 GLB playback/weight/socket/contact parity checks for `beagle` and `ray`, plus local presets, native cores, and custom skeletons.
- **Linux musl & Windows package smoke:** build and smoke-test `x86_64-unknown-linux-musl` and `x86_64-pc-windows-gnu` archives outside the checkout with spaces in paths and no developer env vars.
- **Standalone viewer browser check:** verify empty start, missing WebGL 2 fallback message, and single/multi-LOD switching in a browser runtime.
- **Performance profiling (item 2):** per-stage timings (parse, resolution, field sampling, meshing, sculpt replay, skinning, motion, baking, review), single vs. multi-worker medians, peak memory, output size, and resource-limit error handling.
- **Optional Blender handoff round-trip (item 3):** untouched import, deliberate pivot correction, and nonzero motion rebake.
- **Remaining Phase 3 deferral (item 1):** strict unknown-field validation inside `body.params`, `motion`, `skin`, `anatomy`, `expectations`, `rig`, and catalog control values.
- **`mount review` disposition:** decide whether to keep, fold into `render`, or drop the Phase 8 pilot command (and fix paired `_L`/`_R` reporting if kept).
- **Explicit holdout requirement:** synthetic compatibility fixtures and the clean package smoke do **not** replace the Phase 8/9 holdout requirement. No paid holdout run was started and no release is published here.
