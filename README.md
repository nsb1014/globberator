# Globberator

Globberator builds rigged, animated creatures from a reference and a library of sculpted parts. The Rust engine in [`rust/`](rust/README.md) builds the creature, checks it and exports a game GLB. Blender takes over for detail work and animation cleanup through a [verified handoff](docs/local-handoff.md). Globberator is not tied to a particular game engine.

**Start with the [agent workflow](AGENTS.md)** for a new creature, a part edit, or motion on an existing rig.

For original work, follow [Design a creature from a brief](rust/docs/designing-a-creature.md). The [Beagle, moth and ray](rust/examples) are completed showcases you can rebuild to study fitting, rigging and animation.

The [Blender builder](docs/blender-builder.md) remains available as an option, for assets it built and for Blender recipes. Its [examples](examples/README.md) build the same three creatures in Blender. [Import and compare a single skinned GLB](docs/glb-import.md) from any source.

![Part library](preview/parts.png)

## Install

**Rust engine.** Requires Rust with Cargo. `pf rust` builds the engine in this checkout on first use and whenever its source changes. The review video needs ffmpeg. For Khronos GLB validation, also install Node and run `npm ci --prefix rust/tools`.

```sh
python3 pf.py rust help
```

**Blender, for the handoff and the optional Blender builder.** Requires Blender 4.2 or later, with SciPy available to Blender's Python.

```sh
<blender python> -m pip install scipy     # once
blender -b -P tools/install.py             # install the add-on and app template
blender --app-template Globberator         # open Blender as Globberator
```

The editor is in the 3D viewport sidebar, under the **Globberator** tab. For headless use, install Blender as a Python module with `pip install bpy numpy scipy pillow`. Every Blender command also runs through a regular Blender: `blender -b --python-exit-code 1 -P pf.py -- <command>`.

The [toolkit and GLB review commands](docs/glb-toolkit.md) can preview, ship and audit an animated GLB from a Blender scene without a recipe.

## Editing exercise — fit stock hooves

This example replaces the feet of the quadruped template with a stock hoof and delivers a reviewed GLB.

```sh
mkdir -p out/asset
python3 pf.py rust new --name "My creature" --template quadruped --out out/asset/recipe.json
python3 pf.py rust search hoof
python3 pf.py rust describe --part foot_hoof
echo '{"part":"foot_hoof","contactMode":"tipMesh"}' > out/asset/hoof.json
python3 pf.py rust attach out/asset/recipe.json out/asset/hoof.json --on-limb fore --out out/asset/fore.json
python3 pf.py rust attach out/asset/fore.json out/asset/hoof.json --on-limb hind --out out/asset/fitted.json
python3 pf.py rust render out/asset/fitted.json --views side,front,paw --out out/asset/review
```

Inspect the images in `out/asset/review` and check that each hoof sits under its leg from the side and front. Then record the candidate, accept it with your observation and build the delivery:

```sh
python3 pf.py rust run init out/asset/run --recipe out/asset/recipe.json --brief "Hoofed quadruped" --project out/asset
python3 pf.py rust run candidate out/asset/run out/asset/fitted.json --note "Stock hooves on all four legs" --ref-view side
python3 pf.py rust run accept out/asset/run --note "YOUR INSPECTION NOTE"
python3 pf.py rust run finish out/asset/run
```

`out/asset/run/final` holds the GLB, `review.mp4` and a contact sheet. The command reports whether the delivery gates passed, including whole-mesh ground clearance on each game LOD for grounded clips. Open the GLB in a fresh scene to check the hooves and play the baked clips. For a headless Three.js comparison against the Rust sampler, see the [playback check](tests/README.md#rust-engine-and-blender-handoff). To continue in Blender, run `python3 pf.py rust handoff out/asset/fitted.json --out out/asset/blender`.

## Documentation

- [General-purpose animal construction roadmap](docs/construction-roadmap.md) — proposed milestones and acceptance tests
- [Rust engine](rust/README.md) · [Rig workflow](rust/docs/rig-workflow.md) · [Motion controls](rust/docs/motion-controls.md) · [Blender handoff](docs/local-handoff.md)
- Blender builder: [Agent workflow](docs/blender-builder.md) · [Recipes, parts and custom geometry](docs/recipes-and-parts.md) · [Animation](docs/animation.md) · [Blender editor](docs/editor.md) · [Image-to-creature AI loop](docs/ai-loop.md)
- [Architecture](docs/architecture.md) · [Tests](tests/README.md) · [Library research](research/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
