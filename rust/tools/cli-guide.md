# Globberator CLI for agents

Extract the entire archive. Keep the executable beside library/ and add its
directory to PATH. From the extracted directory you can also substitute
`./globberator` on Linux or `.\globberator.exe` in PowerShell.

## Choose a starting point

For an original creature, derive its silhouette, stance and movement from
the brief. Use supplied views to estimate defining proportions. With a
text brief, make reasonable assumptions about hidden anatomy.

The Beagle, moth and ray under `examples/` are completed showcases.
Study their construction and reuse suitable parts, rigging techniques
and motion controls. Start from a complete asset when reproducing it,
continuing existing work or making a requested variant. A shared limb
count alone gives little guidance about body shape or gait.

## Build and inspect

Work in a writable project directory. Run `globberator help` for commands.
The default and only starting template `blank` is a minimal trunk with no
limbs, parts or clips. Opt-in showcases under `examples/` (`beagle`, `moth`,
`ray`) show complete rigs when you want a reference or variant. This example
starts from `blank` and explores feet for a grazing animal.

```sh
globberator new --template blank --out base.json
globberator search hoof
globberator describe --part foot_hoof
```

Shape the spine and position the joints to suit the intended stance.
A version 2 recipe can also move stations sideways and roll them; convert
an existing recipe with `globberator migrate base.json --to 2 --out v2.json`.
Fit compatible limbs and tips. Use `apply` for recipe edits (accepting
RFC 6901 JSON Pointers like `/motion/clips/canter/overlay/bone:tail_1.rotation`,
segment arrays, or dot-paths with `\.` for literal dots) or author the JSON
directly. Save the fitted recipe as `candidate.json`.

```sh
globberator render candidate.json --views side,front --out views
globberator animations list candidate.json
```

Check the outline and foot placement from both views. Would the animal
read correctly in plain clay? Revise any inherited features that work
against the brief. Check the rig supports the requested actions, then
run `globberator build candidate.json --out game`. Reopen the GLB and
inspect contacts and deformation during playback.

## Runtime and MCP

Commands return JSON on stdout except help and version. Check exit status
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
