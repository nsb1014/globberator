# Globberator

Globberator is a fast 3D generation suite for rigged, animated creatures. The Rust engine in [`rust/`](rust/README.md) builds a creature from a recipe, checks it and exports a game GLB. Blender takes over for detail work and animation cleanup through a [verified handoff](docs/local-handoff.md). Globberator is not tied to a particular game engine.

**To build or animate a creature with Globberator,** run `globberator guide start`, or read [Build a creature](rust/docs/start.md). Author its base geometry, rig and motion in a Rust recipe with the compiled CLI. Bring externally modeled custom shapes, props and armor into the recipe with native GLB/OBJ import. Blender is an optional downstream editor for detail and clip refinement. `guide` alone lists a page for each task, and `globberator find "feet slide"` finds the tool for a problem. **To change Globberator itself,** see [AGENTS.md](AGENTS.md).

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
    $ProgressPreference = 'SilentlyContinue'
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

Review video needs ffmpeg. Optional Khronos GLB validation needs Node and the matching release checkout's `rust/tools` (see [validation setup](rust/README.md#run-the-cli)). Build from source when changing the engine, needing an unreleased feature, or using an unsupported platform such as macOS. See [source build](rust/README.md#run-the-cli).

**Blender, for the handoff.** Requires Blender 4.2 or later, with SciPy available to Blender's Python. For headless use, install Blender as a Python module with `pip install bpy numpy scipy pillow`. From the checkout, run `python3 blender_tools.py --help` to list the optional tools. Every Blender command also runs through a regular Blender: `blender -b --python-exit-code 1 -P blender_tools.py -- <command>`.

## Bring models in and out

| Task | Command |
| --- | --- |
| See an edit under the version before it in seconds | [`globberator try`](rust/docs/try.md) |
| Use a GLB or OBJ inside a creature | [`globberator import`](rust/docs/import.md) |
| Continue a creature in Blender | [`python3 blender_tools.py handoff RECIPE.json --out DIR`](docs/local-handoff.md) |
| Open any single skinned GLB in Blender and verify the round trip | [`python3 blender_tools.py glb import FILE.glb --out DIR`](docs/glb-import.md) |
| View a GLB or Blender scene | [`python3 blender_tools.py look FILE.glb --out DIR`](docs/glb-toolkit.md) |
| Audit a GLB or Blender scene | [`python3 blender_tools.py audit FILE.glb --out REPORT.json`](docs/glb-toolkit.md) |
| Export a Blender scene | [`python3 blender_tools.py ship SCENE.blend --out DIR`](docs/glb-toolkit.md) |

## Try it: edit, look, edit

Work in a folder of your own beside this checkout, so that nothing you make lands in it. In the examples, substitute the absolute path to your verified installed or [source-built executable](rust/README.md#run-the-cli) for `globberator`.

```sh
mkdir ../my-creature && cd ../my-creature
globberator new --template blank --out base.json
globberator try base.json --views side,front
```

Edit `base.json` directly, or use `globberator describe --examples`
to find a small edit. Save an example's `ops` as `ops.json` to apply it without
changing the source:

```sh
globberator try base.json ops.json --views side,front
```

`try` draws the edit and saves the edited recipe. Its report gives the file under `recipe`. Start the next edit from that one,
and repeat until it looks right. Then keep that version using the `recipe` path printed by `try`, which freezes the export and contact sheet without automatically running diagnostics:

```sh
globberator keep PATH_FROM_TRY_RECIPE
```

See [keep](rust/docs/keep.md), then [review and deliver](rust/docs/review.md).

## Documentation

- [Build a creature](rust/docs/start.md) · [Architecture](docs/architecture.md) · [Rust engine](rust/README.md) · [Tests](tests/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
