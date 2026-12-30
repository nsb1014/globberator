# Rust engine

This directory holds Globberator's Rust engine and its tests.
See [LICENSE](LICENSE). It builds from this checkout alone and is
Globberator's default builder.

## Install

Install the pinned [v0.3.0 prerelease](https://github.com/nsb1014/globberator/releases/tag/v0.3.0) binary into a fresh directory from a writable folder. No Rust, Python or Blender is needed for core modeling. Use the exact version URL: GitHub's `releases/latest` API returns 404 while only prereleases are available.

**Linux x64** (Bash, with curl, coreutils and tar):

```sh
(
  set -eu
  mkdir globberator-v0.3.0-install
  cd globberator-v0.3.0-install
  base=https://github.com/nsb1014/globberator/releases/download/v0.3.0
  archive=globberator-v0.3.0-linux-x64.tar.gz
  curl -fL "$base/$archive" -o "$archive"
  curl -fL "$base/checksums.txt" -o checksums.txt
  awk -v file="$archive" '$2 == file { print; n++ } END { if (n != 1) exit 1 }' checksums.txt > archive.sha256
  sha256sum --check --strict archive.sha256
  tar -xzf "$archive"
  ./globberator-v0.3.0-linux-x64/globberator --version
  ./globberator-v0.3.0-linux-x64/globberator guide start
)
```

**Windows x64** (PowerShell):

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $install = New-Item -ItemType Directory -Path 'globberator-v0.3.0-install'
    Push-Location -LiteralPath $install.FullName
    try {
        $base = 'https://github.com/nsb1014/globberator/releases/download/v0.3.0'
        $archive = 'globberator-v0.3.0-windows-x64.zip'
        Invoke-WebRequest -UseBasicParsing "$base/$archive" -OutFile $archive
        Invoke-WebRequest -UseBasicParsing "$base/checksums.txt" -OutFile checksums.txt
        $lines = @(Get-Content checksums.txt | Where-Object { $_ -match '^[0-9a-fA-F]{64}\s+\*?globberator-v0\.3\.0-windows-x64\.zip$' })
        if ($lines.Count -ne 1) { throw 'Missing or ambiguous archive checksum' }
        if ((Get-FileHash -Algorithm SHA256 $archive).Hash -ne $lines[0].Substring(0,64)) {
            throw 'Archive checksum mismatch'
        }
        Expand-Archive -LiteralPath $archive -DestinationPath .
        & '.\globberator-v0.3.0-windows-x64\globberator.exe' --version
        if ($LASTEXITCODE -ne 0) { throw 'Version check failed' }
        & '.\globberator-v0.3.0-windows-x64\globberator.exe' guide start
        if ($LASTEXITCODE -ne 0) { throw 'Guide failed' }
    } finally {
        Pop-Location
    }
}
```

Both commands stop before unpacking if verification fails. Use the absolute path to the verified executable in your project folder for the `globberator` commands in the guides. The built-in `guide` matches the installed version; pages on main may describe unreleased tools.

Review video needs ffmpeg. Optional Khronos GLB validation needs Node and the matching release checkout's `rust/tools` (see [validation setup](#run-the-cli)). Build from source when changing the engine, needing an unreleased feature, or using an unsupported platform such as macOS.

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
To see an edit in seconds while you work, use [`try`](docs/try.md). To check a
version while you go on editing, use [`keep`](docs/keep.md).
To check a GLB that has no recipe, use [`check --glb`](docs/check-glb.md).

Cargo downloads crates on first build. Video export uses ffmpeg. For Khronos GLB validation beyond the
structural checks, run `npm ci --prefix tools` from this directory. A program
built from this checkout finds it, even with a separate `CARGO_TARGET_DIR`.
For a program anywhere else, set `GLOBBERATOR_TOOLS` to the full path of a
trusted checkout's `rust/tools` matching the installed version. If that setting can't be used, `validation`
says why and only the structural check runs. For Blender editing, use the
[local handoff](../docs/local-handoff.md). The recipe format is `globberator.recipe`, version 1.

## Package a release (maintainers only)

When publishing a new prebuilt release, update the pinned version and archive names in the install commands in both READMEs; verify the new checksums and run the commands again.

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
