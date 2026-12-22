# Globberator CLI for agents

Extract the entire archive. Keep the executable beside library/ and add its
directory to PATH. From the extracted directory you can also substitute
`./globberator` on Linux or `.\globberator.exe` in PowerShell.

## Build a creature

Run `globberator guide` for a page on each task, starting with
`globberator guide start`. Run `globberator help` for every command. Work in a
writable project directory.

```sh
globberator new --template blank --out base.json
globberator describe --examples
globberator try base.json --watch
```

## Runtime and MCP

Commands return JSON on stdout except help, guide and version. Check exit status
and read stderr for errors. Use fresh output paths. Set `GLOBBERATOR_LIBRARY`
to an absolute library
directory to override discovery. `GLOBBERATOR_HOME` points to its parent.

For an MCP client, use the executable's absolute path as the command and
`["mcp"]` as arguments. The server uses stdio. Use absolute project paths.

Core generation needs no Python, Cargo or Blender. Video export needs
FFmpeg on PATH. Optional Khronos validation and Blender workflows require
additional tools from https://github.com/nsb1014/globberator.

## Inspect or share a GLB

Open the bundled `viewer.html` in a WebGL 2 browser and select **Open GLB**.
The model stays local. Drag to orbit, zoom with the wheel or pinch, and
use the controls to inspect the skeleton, wireframe, clips and available
levels of detail. A static model has no playback controls.

To create a single offline file containing the model and its textures, use
`globberator preview model.glb --out review.html`. The MCP tool is `preview`
with `glb` and `out` paths. Use a fresh output filename and a self-contained
GLB with embedded resources. Anyone who receives the HTML can extract the
model. Keep the original viewer.html beside the CLI.
