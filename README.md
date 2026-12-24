# Globberator

Globberator is a fast 3D generation suite for rigged, animated creatures. The Rust engine in [`rust/`](rust/README.md) builds a creature from a recipe, checks it and exports a game GLB. Blender takes over for detail work and animation cleanup through a [verified handoff](docs/local-handoff.md). Globberator is not tied to a particular game engine.

**To build or animate a creature,** run `python3 pf.py rust guide`, or read [Build a creature](rust/docs/start.md). The guide lists a page for each task. **To change Globberator itself,** see [AGENTS.md](AGENTS.md).

## Install

**Rust engine.** Requires Rust with Cargo. `pf rust` builds the engine in this checkout on first use and whenever its source changes. The review video needs ffmpeg. For Khronos GLB validation, also install Node and run `npm ci --prefix rust/tools`.

```sh
python3 pf.py rust help
```

**Blender, for the handoff.** Requires Blender 4.2 or later, with SciPy available to Blender's Python. For headless use, install Blender as a Python module with `pip install bpy numpy scipy pillow`. Every Blender command also runs through a regular Blender: `blender -b --python-exit-code 1 -P pf.py -- <command>`.

## Bring models in and out

| Task | Command |
| --- | --- |
| See an edit under the version before it in seconds | [`pf rust try`](rust/docs/try.md) |
| Use a GLB or OBJ inside a creature | [`pf rust import`](rust/docs/import.md) |
| Continue a creature in Blender | [`pf rust handoff`](docs/local-handoff.md) |
| Open any single skinned GLB in Blender and verify the round trip | [`pf glb import`](docs/glb-import.md) |
| View, audit or export a Blender scene | [`pf look`, `audit`, `ship`](docs/glb-toolkit.md) |

## Try it: edit, look, edit

```sh
python3 pf.py rust new --template blank --out base.json
python3 pf.py rust describe --examples
```

Save one example's `ops` as `ops.json`, then see it on the blank body:

```sh
python3 pf.py rust try base.json ops.json --views side,front
```

`try` draws the edit and saves the edited recipe for the next one. Repeat until it looks right, then
[keep](rust/docs/keep.md) the version, which checks it while you go on. [Review and deliver](rust/docs/review.md) covers the rest.

## Documentation

- [Build a creature](rust/docs/start.md) · [Architecture](docs/architecture.md) · [Rust engine](rust/README.md) · [Tests](tests/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
