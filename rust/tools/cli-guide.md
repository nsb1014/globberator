# Globberator CLI for agents

Extract the entire archive. Keep the executable beside viewer.html and add its
directory to PATH. From the extracted directory you can also substitute
`./globberator` on Linux or `.\globberator.exe` in PowerShell.

## Build a creature

Use `globberator find "feet slide"` to discover a tool, `globberator help COMMAND`
for command arguments, and `globberator describe --field PATH` for exact recipe
facts. `globberator skills` lists five optional skills by name and description;
`globberator skills NAME` reads one. Skill hosts can register the same folders in
`plugins/globberator/skills`. Guide pages remain available with `globberator guide`.
Work in a writable project directory.

```sh
globberator new --template blank --out base.json
globberator try base.json --views side,front
```

Edit the recipe directly or pass an optional ops file to `try`. `describe --examples`
shows small edits. `try` runs no checks; `keep RECIPE` saves the actual export
and sheet without checks. Request diagnostics only for a question you need
answered, e.g. `keep RECIPE --check ground` with the same build settings.

## Something looks wrong

Start with the exported GLB you will deliver if you have it. Replace the example
clip, part and bone names below with yours; use `help COMMAND` for options.

| What looks wrong | Targeted command |
| --- | --- |
| Shape or motion looks wrong from one angle | `globberator render --glb model.glb --clip walk --frames 4 --views side,front,top --out look` |
| Two parts clip through each other | `globberator motion touch model.glb --recipe recipe.json --between fore_L,body --clips walk --lod all --out contact` |
| Skin pinches or stretches at a joint | `globberator motion deform model.glb --clips walk --bones fore_lower_L --diagnose strain` |
| Feet slide or sink, or a knee bends backward | `globberator motion audit model.glb --recipe recipe.json --clips walk --out audit.json` |
| Need to see the support and gait on an export | `globberator inspect recipe.json --glb model.glb --clips walk --out gait` |
| Lower detail levels lose shape | `globberator lod review model.glb --clip walk --times 0,0.5 --out levels` |

For contacts, name both sides and one clip first; `motion touch` without names
can be slow and distant sheet-depth estimates are not confirmed collisions.
With the recipe, it respects declared contact intent. Look at the witness and
before/after frames; measurements are sampled, not a continuous clearance.
`motion deform --diagnose` draws one LOD (0 by default); without `--diagnose`
it measures every LOD. `motion audit` uses LOD0 for ground and foot motion,
not part-to-part clipping; omit the recipe only if you do not need its
authored chains, hinge limits or conflicts. An audit with `clean: null` is
incomplete; read its named missing chains and any measured findings.
`inspect recipe.json --out problems --clips walk` finds and draws problems on a rebuilt recipe, not the saved GLB.
Use the explicit `--glb` form above for playback/support review, not overlap.


## Runtime and MCP

Commands return JSON on stdout except help, guide, find and version. `find --json` does too. Check exit status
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
root, file tools require an explicit project. Help, skills, guide and find still work.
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
`globberator preview model.glb --out review.html`. The MCP tool is `preview`
with `glb` and `out` paths. Use a fresh output filename and a self-contained
GLB with embedded resources. Anyone who receives the HTML can extract the
model. Keep the original viewer.html beside the CLI.
