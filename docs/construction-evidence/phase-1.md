# Phase 1 acceptance: motion-free blank default

Evidence for [phase 1 of the construction roadmap](../construction-roadmap.md#phase-1).
Every check runs from a repository checkout with Cargo. No CI or packaging
is involved.

```sh
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test blank_default --test legacy_controls --test benchmark_rules
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-cli
cargo build --manifest-path rust/Cargo.toml --locked --release -p gb-cli
rust/tools/phase1_evidence.sh rust/target/release/globberator work/phase1-evidence
```

| Check | Case | Result |
| --- | --- | --- |
| Default parity | `new` and `new --template blank`, CLI and MCP | Byte-identical recipes. Default response has `defaulted: true` and a note naming `--template quadruped`. `motion` is `{"include": []}` |
| Exported proof | Default blank, built | GLB has `[]` animations and 1 skin. Khronos validator: 0 errors, 0 warnings |
| Exported proof | Blank plus authored axial swim | GLB has exactly `["swim"]` |
| Legacy control | Explicit `--template quadruped` | Byte-identical to `rust/crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json`. Exports `idle, walk, trot, run, sniff` |
| Legacy control | Recipe made from the old blank | Still exports `idle, walk, run, roar` |
| Legacy control | Standalone native core | Bones `root, core`. Exports `idle` |
| Legacy control | Six legs (quadruped plus a middle pair) | Exports `idle, walk, trot, run, sniff`. `trot` and `sniff` dispatch to `quadruped fallback`, the baseline for phase 7 |
| Core swap | `swapCore` from the default blank to `urchin_test` | Removes `chest` and `pelvis`, adds `core`. Result has no `spine` or `rig.spine` |
| Atomic failure | Stale revision | `rig.stale`. Source digest unchanged, no output |
| Atomic failure | `apply` setting station `w` to -1 | `recipe.invalidField` at `/spine/0/w`. Source unchanged, no output |
| Atomic failure | `attach --on MISSING` | `rig.unknownHost` at `/parts/0/on`. Source unchanged, no output |
| Ignored field | Version 1 recipe with station `x: 0.35` | `recipe.ignoredField` warning at `/spine/1/x`. Resolved bones, contacts, sockets and decoded top-view pixels equal the control's, and the GLB is byte-identical |
| Version boundary | `"version": 2` | `recipe.unsupportedVersion` at `/version`. No output |
| Examples | `describe --examples` | Limb chain, primitive chain and spine mount each apply to a fresh blank and build with no warnings and no clips |
| Benchmarks | `docs/benchmarks` | Rules and 12 brief manifests frozen. The model and effort are pinned by the maintainer before the first baseline |
| Regression | `cargo test --workspace --locked --release` | 173 passed, 0 failed, 1 ignored |

## Behaviour changes

- `new` without `--template` writes `blank` instead of `quadruped`.
- The blank template adds `"motion": {"include": []}`.
- `Recipe::validate` rejects a present station `y`, `z`, `w` or `h` that is
  not a finite number, or a `w` or `h` that is not greater than 0. It also
  rejects a `version` above 1. No recipe in the repository is affected.
- `build`, `check`, `render`, `rig resolve`, `apply` and `describe RECIPE`
  add a `warnings` array when the recipe has fields the engine ignores.
  Output files and exit status are unchanged.
