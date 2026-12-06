# Globberator

Globberator builds rigged, animated creatures in Blender from a reference and a library of sculpted parts. Export the result as a game asset or an editable Blender file.

**Start with the [agent workflow](AGENTS.md)** for a new creature, a part edit, or motion on an existing rig.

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

`pf review` renders views into `out/asset/review` and runs coded checks: build warnings, tip fits, seating, buried, hidden and duplicate parts, and proportions when a reference is given ([review checks](docs/checks.md#review-checks)). Animated builds require an accepted review of the current recipe ([rules](AGENTS.md#rules)). Look at the images, fix or answer each warning, then accept. Acceptance is refused while any failure or warning is open:

```sh
python3 pf.py review out/asset/fitted.json --out out/asset/review --accept
python3 pf.py build out/asset/fitted.json --review out/asset/review/review.json --out out/asset/export --formats glb,blend
```

Open the GLB from `out/asset/export` in a fresh scene to check the attachment and play the baked clips.

## Documentation

- Agents: [AGENTS.md](AGENTS.md) routes every task and links the references.
- [Recipes and parts](docs/recipes.md) · [Animation](docs/animation.md) · [Custom motion](docs/custom-motion.md) · [Checks](docs/checks.md) · [Workspaces](docs/workspace.md)
- [Blender editor](docs/editor.md) · [AI loop](docs/ai-loop.md) · [Architecture](docs/architecture.md) · [Tests](tests/README.md) · [Library research](research/README.md)

## License

Globberator is distributed under the [MIT License](LICENSE).
