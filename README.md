# Globberator

Globberator is a fast 3D generation suite for rigged, animated creatures. The Rust engine in [`rust/`](rust/README.md) builds a creature from a recipe, checks it and exports a game GLB. Blender takes over for detail work and animation cleanup through a [verified handoff](docs/local-handoff.md). Globberator is not tied to a particular game engine.

**To build or animate a creature with Globberator,** run `globberator guide start`, or read [Build a creature](rust/docs/start.md). Author its base geometry, rig and motion in a Rust recipe with the compiled CLI. Bring externally modeled custom shapes, props and armor into the recipe with native GLB/OBJ import. Blender is an optional downstream editor for detail and clip refinement. `guide` alone lists a page for each task, and `globberator find "feet slide"` finds the tool for a problem. **To change Globberator itself,** see [AGENTS.md](AGENTS.md).

## Install

**Rust engine.** Use an installed `globberator` executable, or [build the release CLI once from this checkout](rust/README.md#run-the-cli). Call the compiled binary directly for asset edits, previews and exports. Rebuild with Cargo when changing engine source. Core modeling needs no Python, Cargo or Blender at runtime. The review video needs ffmpeg. For Khronos GLB validation, also install Node and run `npm ci --prefix rust/tools`.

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

Work in a folder of your own beside this checkout, so that nothing you make lands in it. Use `globberator` on PATH in the examples, or substitute the absolute path to the [source-built executable](rust/README.md#run-the-cli).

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
and repeat until it looks right. Then keep that version using the `recipe` path printed by `try`, which checks it while you go on:

```sh
globberator keep PATH_FROM_TRY_RECIPE
```

See [keep](rust/docs/keep.md), then [review and deliver](rust/docs/review.md).

## Documentation

- [Build a creature](rust/docs/start.md) · [Architecture](docs/architecture.md) · [Rust engine](rust/README.md) · [Tests](tests/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
