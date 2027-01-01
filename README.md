# Globberator

Globberator is a fast 3D generation suite for rigged, animated creatures. The Rust engine in [`rust/`](rust/README.md) builds a creature from a recipe, supports optional diagnostics and exports a game GLB. Blender takes over for detail work and animation cleanup through a [verified handoff](docs/local-handoff.md). Globberator is not tied to a particular game engine.

**To build or animate a creature with Globberator,** run `globberator help`. Use `globberator find "feet slide"` to discover tools, `globberator help COMMAND` for arguments, and `globberator describe --field PATH` for exact recipe fields. Current source builds include five optional skills: `globberator skills` lists them and `globberator skills NAME` reads one. Native GLB/OBJ import can bring existing shapes into a recipe. Blender is an optional downstream editor. **To change Globberator itself,** see [AGENTS.md](AGENTS.md).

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
  ./globberator-v0.3.0-linux-x64/globberator help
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
        & '.\globberator-v0.3.0-windows-x64\globberator.exe' help
        if ($LASTEXITCODE -ne 0) { throw 'Help failed' }
    } finally {
        Pop-Location
    }
}
```

Both commands stop before unpacking if verification fails. Use the absolute path to the verified executable in your project folder. Its built-in help matches the installed version; current source features may not yet be in the pinned prerelease.

Review video needs ffmpeg. Optional Khronos GLB validation needs Node and the matching release checkout's `rust/tools` (see [validation setup](rust/README.md#run-the-cli)). Build from source when changing the engine, needing an unreleased feature, or using an unsupported platform such as macOS. See [source build](rust/README.md#run-the-cli).

**Blender, for the handoff.** Requires Blender 4.2 or later, with SciPy available to Blender's Python. For headless use, install Blender as a Python module with `pip install bpy numpy scipy pillow`. From the checkout, run `python3 blender_tools.py --help` to list the optional tools. Every Blender command also runs through a regular Blender: `blender -b --python-exit-code 1 -P blender_tools.py -- <command>`.

## Bring models in and out

| Task | Command |
| --- | --- |
| See an edit under the version before it in seconds | `globberator try` |
| Use a GLB or OBJ inside a creature | `globberator import` |
| Continue a creature in Blender | [`python3 blender_tools.py handoff RECIPE.json --out DIR`](docs/local-handoff.md) |
| Open any single skinned GLB in Blender and verify the round trip | [`python3 blender_tools.py glb import FILE.glb --out DIR`](docs/glb-import.md) |
| View a GLB or Blender scene | [`python3 blender_tools.py look FILE.glb --out DIR`](docs/glb-toolkit.md) |
| Audit a GLB or Blender scene | [`python3 blender_tools.py audit FILE.glb --out REPORT.json`](docs/glb-toolkit.md) |
| Export a Blender scene | [`python3 blender_tools.py ship SCENE.blend --out DIR`](docs/glb-toolkit.md) |

## Documentation

- `globberator help COMMAND` describes a command and its inputs.
- `globberator describe --field PATH` describes exact recipe fields; `globberator find QUERY` discovers commands and fields.
- `globberator skills` lists optional skills on current source builds.
- [Architecture](docs/architecture.md) · [Rust engine](rust/README.md) · [Tests](tests/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
