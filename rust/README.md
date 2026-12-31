# Rust engine

This directory holds Globberator's Rust engine and its tests.
See [LICENSE](LICENSE). It builds from this checkout alone and is
Globberator's default builder.

## Install

Follow the [prebuilt Linux and Windows installation instructions](../README.md#install).

## Run the CLI

For a source build, from the repository root:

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
To see an edit in seconds while you work, use [`try`](docs/try.md). To save a
version and its exact export without checks, use [`keep`](docs/keep.md); optionally request named diagnostics.
To check a GLB that has no recipe, use [`check --glb`](docs/check-glb.md).

**Motion recipe migration (source-built versions):** the automatic support-schedule
gait generator has been removed. Legacy `motion.clips.NAME.supportSchedule` and
former gait controls such as `style` and `wholeBody` are rejected at their paths.
Author the trajectory and timing with explicit tracks, ops/holds and `rootMotion`
where needed. See [locomotion migration](docs/walks.md#migrate-an-old-recipe).
Previously exported GLB animation remains playable; this change concerns recipe authoring.

Cargo downloads crates on first build. Video export uses ffmpeg. For Khronos GLB validation beyond the
structural checks, run `npm ci --prefix tools` from this directory. A program
built from this checkout finds it, even with a separate `CARGO_TARGET_DIR`.
For a program anywhere else, set `GLOBBERATOR_TOOLS` to the full path of a
trusted checkout's `rust/tools` matching the installed version. If that setting can't be used, `validation`
says why and only the structural check runs. For Blender editing, use the
[local handoff](../docs/local-handoff.md). The recipe format is `globberator.recipe`, version 1.

## Package a release (maintainers only)

After publishing a new prebuilt release, update the pinned version and archive names in the install commands in [README.md](../README.md#install). Then run them on Linux and on Windows, including Windows PowerShell 5.1.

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
- uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
- uses: actions/setup-node@8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce # v7.2.0
- uses: actions/setup-python@6d4fd22b20465ccc0f7354476588e8df7c9ca0e0 # v7.1.0
- uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
- uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2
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
