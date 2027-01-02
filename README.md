# Globberator

**Globberator lets an agent that works in code see what it makes.** It keeps the time between an edit and a picture of the result as short as possible, so the agent can look, change and look again.

An agent writes or edits a 3D asset as a recipe. Globberator previews its actual geometry and motion, and returns pictures directly in the MCP reply. Ordinary recipe previews took 0.2–0.6 seconds on three reviewer-tested bodies; joint ranges and full builds take longer.

| To see | Use |
| --- | --- |
| An edit, next to the version before it | `try RECIPE EDIT.json --compare` |
| A whole clip, from selected angles | `try RECIPE --clip NAME --frames N --views side,front` |
| Each selected joint at its declared limits | `rom RECIPE --out DIR` |
| Where skin stretches or squeezes, parts overlap, or skin sinks below the floor | `try RECIPE --clip NAME --frames N --show stretch` (or `overlap`, `floor`) |
| A finished GLB, including one made elsewhere | `render --glb FILE --out DIR` |

The command line saves pictures as PNG files. The agent decides what to look at, when and how to change the asset. Diagnostics are on demand, not automatic quality gates. Globberator builds, rigs and animates assets, exports GLB or FBX, and is not tied to a particular game engine.

`globberator help` lists what the installed version supports. See [Documentation](#documentation), the [Rust engine](rust/README.md), [AGENTS.md](AGENTS.md) for engine development, and the optional [Blender handoff](docs/local-handoff.md).

## Install

Install the pinned [v0.4.0 prerelease](https://github.com/nsb1014/globberator/releases/tag/v0.4.0) binary into a fresh directory from a writable folder. No Rust, Python or Blender is needed for core modeling. Use the exact version URL: GitHub's `releases/latest` API returns 404 while only prereleases are available.

**Linux x64** (Bash, with curl, coreutils and tar):

```sh
(
  set -eu
  mkdir globberator-v0.4.0-install
  cd globberator-v0.4.0-install
  base=https://github.com/nsb1014/globberator/releases/download/v0.4.0
  archive=globberator-v0.4.0-linux-x64.tar.gz
  curl -fL "$base/$archive" -o "$archive"
  curl -fL "$base/checksums.txt" -o checksums.txt
  awk -v file="$archive" '$2 == file { print; n++ } END { if (n != 1) exit 1 }' checksums.txt > archive.sha256
  sha256sum --check --strict archive.sha256
  tar -xzf "$archive"
  version=$(./globberator-v0.4.0-linux-x64/globberator --version)
  test "$version" = "globberator 0.4.0"
  printf '%s\n' "$version"
  ./globberator-v0.4.0-linux-x64/globberator help
)
```

**Windows x64** (PowerShell):

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $install = New-Item -ItemType Directory -Path 'globberator-v0.4.0-install'
    Push-Location -LiteralPath $install.FullName
    try {
        $base = 'https://github.com/nsb1014/globberator/releases/download/v0.4.0'
        $archive = 'globberator-v0.4.0-windows-x64.zip'
        Invoke-WebRequest -UseBasicParsing "$base/$archive" -OutFile $archive
        Invoke-WebRequest -UseBasicParsing "$base/checksums.txt" -OutFile checksums.txt
        $lines = @(Get-Content checksums.txt | Where-Object { $_ -match '^[0-9a-fA-F]{64}\s+\*?globberator-v0\.4\.0-windows-x64\.zip$' })
        if ($lines.Count -ne 1) { throw 'Missing or ambiguous archive checksum' }
        if ((Get-FileHash -Algorithm SHA256 $archive).Hash -ne $lines[0].Substring(0,64)) {
            throw 'Archive checksum mismatch'
        }
        Expand-Archive -LiteralPath $archive -DestinationPath .
        $version = & '.\globberator-v0.4.0-windows-x64\globberator.exe' --version
        if ($LASTEXITCODE -ne 0 -or $version -ne 'globberator 0.4.0') { throw 'Version check failed' }
        $version
        & '.\globberator-v0.4.0-windows-x64\globberator.exe' help
        if ($LASTEXITCODE -ne 0) { throw 'Help failed' }
    } finally {
        Pop-Location
    }
}
```

Both commands stop before unpacking if verification fails. Use the absolute path to the verified executable in your project folder. Its built-in help matches the installed version.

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

- `globberator help` lists commands; `globberator help COMMAND` gives inputs and listed sections (`results` for report meanings).
- `globberator describe --field PATH` describes exact recipe fields; `globberator find QUERY` discovers commands and fields.
- `globberator skills` lists five optional skills on current source builds; `globberator skills NAME` reads one.
- [Architecture](docs/architecture.md) · [Rust engine](rust/README.md) · [Tests](tests/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
