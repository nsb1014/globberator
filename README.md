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

## Try it: build, edit, look

```sh
mkdir -p out/try
python3 pf.py rust new --template blank --out out/try/base.json
python3 pf.py rust describe --examples
```

Save one example's `ops` as `out/try/ops.json`, then apply it and look:

```sh
python3 pf.py rust apply out/try/base.json out/try/ops.json --out out/try/next.json
python3 pf.py rust render out/try/next.json --views side,front --out out/try/views
```

Repeat the edit and the render until it looks right. [Review and deliver](rust/docs/review.md) covers the rest.

## Documentation

- [Build a creature](rust/docs/start.md) · [Rust engine](rust/README.md) · [Rig workflow](rust/docs/rig-workflow.md) · [Motion controls](rust/docs/motion-controls.md) · [Blender handoff](docs/local-handoff.md)
- [Architecture](docs/architecture.md) · [Tests](tests/README.md) · [Roadmap](docs/construction-roadmap.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
