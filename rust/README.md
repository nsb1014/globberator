# Rust engine

This directory holds Globberator's Rust engine and its tests.
See [LICENSE](LICENSE). It builds from this checkout alone and is
Globberator's default builder.

## Run the CLI

Use an installed `globberator` executable if you have one. When working from
this source checkout, build the release CLI once if it is not already built.
From the repository root:

```sh
cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli
./rust/target/release/globberator guide start
```

For asset work, call that binary directly from your writable project folder,
using its absolute path or adding its directory to PATH. If you set
`CARGO_TARGET_DIR`, use the matching release binary there. Recipe edits do
not require another Cargo invocation. The guides use `globberator` for this
executable. Rebuild after changing engine source. Separate Python/Blender
commands provide the [handoff and additive-control baking](../docs/local-handoff.md).

For engine development, run `cargo test --locked --release --workspace` from
this directory.

To find the tool for a problem, run `globberator find "feet slide"`.
For how to do anything with it, run `globberator guide`. It prints the pages in
[`docs`](docs/start.md), which are built into the program.
To see an edit in seconds while you work, use [`try`](docs/try.md). To check a
version while you go on editing, use [`keep`](docs/keep.md).
To check a GLB that has no recipe, use [`check --glb`](docs/check-glb.md).

Cargo downloads crates on first build. Video export uses ffmpeg. For Khronos GLB validation beyond the
structural checks, run `npm ci --prefix tools` from this directory. A Cargo build
finds its source checkout even with an external `CARGO_TARGET_DIR`. An installed
copy does not look up the checkout on the build machine or use the current
project folder. The other recognized executable locations are the repository root,
its `rust/` directory, and that workspace's conventional Cargo target/profile
directories. The Rust workspace manifest must identify Globberator's repository
and the CLI and validator source files must be present; a folder name alone
does not identify a checkout. To opt in elsewhere, set `GLOBBERATOR_TOOLS` to a trusted checkout's
installed `rust/tools` directory. Use an absolute path for MCP; the direct CLI
also accepts a path relative to its launch directory. An unusable explicit
setting is reported in `validation`; the structural check still runs and no
other validator is substituted. For Blender editing, use the
[local handoff](../docs/local-handoff.md). The recipe format is `globberator.recipe`, version 1.

## Package a release (maintainers only)

From the repository root, generate the offline viewer, then build and
package the exact release target. For portable Linux x64 (with a musl
target/toolchain available):

```sh
npm ci --prefix rust/tools
npm run viewer --prefix rust/tools
cd rust
rustup target add x86_64-unknown-linux-musl
cargo build --locked --release --target x86_64-unknown-linux-musl
strip "${CARGO_TARGET_DIR:-target}/x86_64-unknown-linux-musl/release/globberator"
archive=$(python3 tools/package_cli.py x86_64-unknown-linux-musl)
bash tools/package_smoke.sh "$archive" /tmp/globberator-release-smoke
```

For native GNU Linux, substitute `x86_64-unknown-linux-gnu` for the
target. The viewer build is required for release packaging, not for
ordinary native CLI use. The smoke test extracts
the package to a new directory outside the checkout and runs CLI/MCP
and preview commands with a clean environment.

For a Windows x64 cross-build on Linux, install the `mingw-w64` cross
compiler and, from `rust/` after generating the viewer, run:

```sh
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --locked --release --target x86_64-pc-windows-gnu
python3 tools/package_cli.py x86_64-pc-windows-gnu
```

Cross-building and packaging Windows on Linux does not verify runtime
execution on Windows. Test the extracted Windows executable on Windows
before claiming runtime support.

For an approved GitHub Actions release, use full commit pins:

```yaml
- uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
- uses: actions/setup-node@49933ea5288caeca8642d1e84afbd3f7d6820020 # v4.4.0
- uses: actions/setup-python@a26af69be951a213d495a4c3e4e4022e16d87065 # v5.6.0
- uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02 # v4.6.2
- uses: actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093 # v4.3.0
```

Review the exact workflow commit before running it and recheck these pins
against upstream releases and security fixes then. Keep workflow permissions
at `contents: read`, granting `contents: write` only to the publish job. Build
the exact reviewed source commit. Use `cargo build --locked` and `npm ci`.

**Pinned dependency review.** The native CLI lockfile pins `heapless` 0.8.0 via `rapier3d-f64` → `parry3d-f64` → `rstar` 0.13.1.
RustSec lists sorted-list pop/zeroize ([RUSTSEC-2026-0574](https://rustsec.org/advisories/RUSTSEC-2026-0574.html), [RUSTSEC-2026-0578](https://rustsec.org/advisories/RUSTSEC-2026-0578.html)), SPSC peek ([RUSTSEC-2026-0575](https://rustsec.org/advisories/RUSTSEC-2026-0575.html)), and map truncate/insert ([RUSTSEC-2026-0576](https://rustsec.org/advisories/RUSTSEC-2026-0576.html), [RUSTSEC-2026-0582](https://rustsec.org/advisories/RUSTSEC-2026-0582.html));
panicking destructors in deque/history/map operations and vector-iterator drop ([RUSTSEC-2026-0577](https://rustsec.org/advisories/RUSTSEC-2026-0577.html)), deque conversion/rearrangement ([RUSTSEC-2026-0579](https://rustsec.org/advisories/RUSTSEC-2026-0579.html), [RUSTSEC-2026-0581](https://rustsec.org/advisories/RUSTSEC-2026-0581.html)), and pool operations ([RUSTSEC-2026-0580](https://rustsec.org/advisories/RUSTSEC-2026-0580.html)).
These affected paths are **not used by this build**: rstar directly uses only `heapless::binary_heap` for nearest-neighbor search, and Parry's only rstar caller is in its `spade`-gated mesh-intersection module. From `rust/`, check that `spade` is absent with `cargo tree --locked --offline -p gb-cli -e features -i parry3d-f64`.
Recheck the advisories, callers and features before each release and whenever the locked heapless, rstar, Parry or Rapier version or feature selection changes.
