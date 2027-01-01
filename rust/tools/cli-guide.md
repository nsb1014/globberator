# Globberator CLI for agents

Extract the entire archive. Keep the executable beside viewer.html and add its
directory to PATH. From the extracted directory you can also substitute
`./globberator` on Linux or `.\globberator.exe` in PowerShell.

## Commands, fields and skills

Work in a writable project directory. Use `globberator help` for the command list,
`globberator help COMMAND` for arguments and sections (`results` for report meanings),
`globberator find QUERY` for discovery,
and `globberator describe --field PATH` for exact recipe facts.
`globberator skills` lists five optional skills by name and description;
`globberator skills NAME` reads one. Skill hosts can register the same folders in
`plugins/globberator/skills`.

Selected `try` or `render --show` overlays color measured geometry. Ordinary previews do not scan for issues. File integrity is enforced before export. Unmet declared targets are reported as measurements; `validate --glb FILE` inspects an existing file.

## Runtime and MCP

Commands return JSON on stdout except help, find and version. `find --json` does too. Check exit status
and read stderr for errors. Use fresh output paths. If you keep
`viewer.html` elsewhere, set `GLOBBERATOR_HOME` to its folder.

Start the MCP server with your project folder:

`globberator mcp --project /absolute/project`

In client configuration, use the executable's absolute path as the command
and `["mcp", "--project", "/absolute/project"]` as arguments. The server uses stdio. You can also set
`GLOBBERATOR_PROJECT` in the server's launch environment. Relative MCP paths
start from the selected project, and file tools read and write within it.

To read files from another folder, add `--read-root /absolute/references` to
the launch arguments. Repeat `--read-root` for more read-only folders, or set
`GLOBBERATOR_READ_ROOTS` using the platform's path-list separator.

Without an explicit project, the server uses its startup folder. Codex and
VS Code can set that working folder in their MCP configurations. If startup
is in a home folder or one of its ancestors, including a filesystem/drive
root, file tools require an explicit project. Help, skills and find still work.
An invalid explicitly configured folder stops the server with an explanation.

The server checks paths in files as well as tool arguments. This helps prevent
accidental or misleading file access requests. It is not an OS sandbox and does not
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
`globberator preview MODEL.glb --out VIEWER.html`. The MCP tool is `preview`
with `glb` and `out` paths. Use a fresh output filename and a self-contained
GLB with embedded resources. Anyone who receives the HTML can extract the
model. Keep the original viewer.html beside the CLI.
