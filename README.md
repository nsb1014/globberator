# Globberator

Globberator builds rigged, animated creatures from a reference and a library of sculpted parts. Export the result as a game asset or an editable Blender file.

**Start with the [agent workflow](AGENTS.md)** for a new creature, a part edit, or motion on an existing rig. New standalone creatures are built with [globberator-rs](https://github.com/nsb1014/globberator-rs), a separate repository that needs no Blender and delivers a GLB with a review MP4. A dense GLB from it can then be opened here as an editable Blender scene ([Rust route](docs/rust.md)). Blender builds remain for existing Blender assets.

Agent-led builds and revisions are long, visual tasks: use a frontier model, such as Astra or Fable.

Build and reimport a complete [Beagle, moth or ray from source](examples/README.md). Each guide includes the expected clips and checks for the exported GLB.

![Part library](preview/parts.png)

## Install

**Blender editor.** Requires Blender 4.2 or later, with SciPy available to Blender's Python.

```sh
<blender python> -m pip install scipy     # once
blender -b -P tools/install.py             # install the add-on and app template
blender --app-template Globberator         # open Blender as Globberator
```

The editor is in the 3D viewport sidebar, under the **Globberator** tab.

**Command line, headless.** Uses Blender as a Python module.

```sh
pip install bpy numpy scipy pillow
python3 pf.py --help
```

Every command also runs through a regular Blender: `blender -b --python-exit-code 1 -P pf.py -- <command>`.

Keep ongoing creature work and selected exports outside the checkout with a [local workspace](docs/workspace.md). The recipe commands also work with paths you manage yourself.

For a Blender-built asset, the [optional toolkit and GLB review commands](docs/glb-toolkit.md) can preview, ship, and audit an animated GLB without a recipe.

## Basic tutorial: fit a stock eye

This example fits a stock eye to a blank body and prepares it for review.

```sh
mkdir -p out/asset
python3 pf.py new --name "My creature" --out out/asset/recipe.json
python3 pf.py search "eye"
python3 pf.py describe --part eye_camera
echo '{"part":"eye_camera","params":{}}' > out/asset/eye.json
python3 pf.py attach out/asset/recipe.json out/asset/eye.json --uid eye --u .85 --theta 0 --out out/asset/fitted.json
python3 pf.py review out/asset/fitted.json --out out/asset/review
```

Inspect the images in `out/asset/review` and check the eye placement from the front and side. Once the fit is acceptable, replace the inspection note with your observation and run:

```sh
python3 pf.py review out/asset/fitted.json --out out/asset/review --accept "YOUR INSPECTION NOTE"
python3 pf.py build out/asset/fitted.json --review out/asset/review/review.json --out out/asset/export --formats glb,blend
```

Open the GLB from `out/asset/export` in a fresh scene to check the attachment and play the baked clips.

## Documentation

- [Rust route and Blender handoff](docs/rust.md) · [Recipes, parts and custom geometry](docs/recipes-and-parts.md) · [Animation](docs/animation.md) · [Blender editor](docs/editor.md)
- [Image-to-creature AI loop](docs/ai-loop.md) · [Architecture](docs/architecture.md) · [Tests](tests/README.md) · [Library research](research/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
