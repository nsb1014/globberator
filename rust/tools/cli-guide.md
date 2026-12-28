# Globberator CLI for agents

Extract the entire archive. Keep the executable beside viewer.html and add its
directory to PATH. From the extracted directory you can also substitute
`./globberator` on Linux or `.\globberator.exe` in PowerShell.

## Build a creature

Start with `globberator guide start`. When you need a tool, say what you want or
what looks wrong: `globberator find "feet slide"`. `globberator help COMMAND` says
what one command takes, and `globberator guide` lists a page for each task. Work
in a writable project directory.

```sh
globberator new --template blank --out base.json
globberator try base.json --views side,front
```

Edit the recipe directly or pass an optional ops file to `try`. `describe --examples`
shows small edits. `try` runs no checks; use `keep` when a version is ready to check.

## Runtime and MCP

Commands return JSON on stdout except help, guide, find and version. `find --json` does too. Check exit status
and read stderr for errors. Use fresh output paths. If you keep
`viewer.html` elsewhere, set `GLOBBERATOR_HOME` to its folder.

For an MCP client, use the executable's absolute path as the command and
`["mcp", "--project", "/absolute/project"]` as arguments. The server uses stdio.
Codex and VS Code can also set the server's working directory to the project;
Claude Code and Claude Desktop can pass the explicit project path in the
server arguments or set `GLOBBERATOR_PROJECT` in its launch environment.
If neither is supplied, the server uses its startup directory, except a home
or an ancestor of home, including a filesystem/drive root: file tools then require a project. Guide and find
still work. Relative MCP paths are relative to the selected project.

MCP file tools read and write within that project. Files elsewhere must be
explicitly allowed at launch for reads, using one `--read-root DIR` per extra
folder or `GLOBBERATOR_READ_ROOTS` (the platform's path-list separator). The
server checks paths in files as well as tool arguments. It attaches only
pictures made by the current call; earlier pictures remain file paths.
This prevents mistakes and tricked agents, not an OS sandbox; it does not
protect against paths being changed concurrently. Direct CLI paths work as before.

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
