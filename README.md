# Globberator

A Spore-style creature builder that runs inside Blender. You assemble a creature from a library of sculpted parts on a bendable spine. The body, limbs and skin parts fuse into one neutral-clay surface. The creature rigs itself, animates procedurally, and exports to glTF/GLB, FBX, USD or OBJ for any engine. An AI loop can build a creature from a reference image within the library's style.

![Part library](preview/parts.png)

Agents building or revising an asset can start with the [agent workflow](AGENTS.md).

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

## Quick start

Start with the reference. Identify the landmarks and movements that make the subject recognizable. Block out the major forms and check them from two views. As you fit each feature, look up a stock part, adjust its controls, or build the missing shape locally. Review the assembled creature and check the exported file. The [agent guide](AGENTS.md) walks through those decisions.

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

Open the images in `out/asset/review` and inspect the fit. To export animated GLB and Blender files, record your inspection with `python3 pf.py review out/asset/fitted.json --out out/asset/review --accept "YOUR INSPECTION NOTE"`, then run `python3 pf.py build out/asset/fitted.json --review out/asset/review/review.json --out out/asset/export --formats glb,blend`. For a specific action, start with `python3 pf.py animations list out/asset/fitted.json` and follow the [selected-clip workflow](docs/animation.md#animation-library).

For a feature that needs a different shape or joint chain, follow the [build-local part guide](docs/recipes-and-parts.md#build-local-parts-and-motion).

## Commands

| Command | Purpose |
| --- | --- |
| `new`, `normalize`, `apply` | Start a recipe, clamp it into the style ranges, apply editor operations |
| `search`, `describe` | Find part families, and read their controls, placement rules and operations |
| `part`, `attach`, `surface` | Inspect or extract one shape, attach it to a creature, locate a body landmark |
| `review` | Render assembly review views and record acceptance. Animated builds, clip previews and turntables require an accepted review. Use `build --no-anim` for a static export. |
| `build` | Export GLB, FBX, USDZ, OBJ or .blend with baked clips. Optional extras: directional and turning clips (`--directions`, `--turns`), path walks (`--path`), walks over a terrain mesh (`--terrain`), a reach toward a point (`--reach-target`) and a contact report. |
| `render`, `animate`, `turntable`, `gallery` | Stills, clip videos, turntables, contact sheets |
| `animations list`, `animations bake` | Select and bake animation-library motions for a completed creature |
| `character` | Compile a humanoid brief or a version 2 creature brief into a rigged clay asset |
| `library`, `thumbs` | Export parts as standalone GLBs, render palette thumbnails |
| `test [--fast]` | Run the test suite from a source checkout |

## Documentation

| Page | Covers |
| --- | --- |
| [Editor](docs/editor.md) | The Blender panels and the editing workflow |
| [Recipes and parts](docs/recipes-and-parts.md) | The recipe format, placement, shapes, construction modes and the part library |
| [Animation](docs/animation.md) | Procedural motion, baked clips and the animation library |
| [AI loop](docs/ai-loop.md) | Image-to-creature fitting, one-shot characters and benchmarks |
| [Architecture](docs/architecture.md) | How the pieces fit together, and the module map |
| [Agent workflow](AGENTS.md) | Reference-driven builds with independent review |
| [Tests](tests/README.md) | The suite, integration scripts and development tools |
| [Research process](research/README.md) | Adding parts to the library, a development task |

## Layout

| Path | What it is |
| --- | --- |
| `globberator/` | The Blender add-on: sculpt kit, parts, recipe, builder, animator, baker, export, render, UI, CLI |
| `globberator/data/` | Read-only package data: the measured part spec and part comparisons |
| `animation_library/` | Original pose sheets, decks and manifest for 15 body plans |
| `ai/` | Image-to-recipe loop, numeric fitting and benchmarks |
| `library/` | Palette thumbnails and clay references for the parts |
| `tests/` | Test suite, plain test rigs, and Blender integration scripts |
| `tools/` | Installer and development tools |
| `research/` | The process for adding parts, with a worked example |
| `app_template/` | Starts Blender as Globberator |
| `pf.py` | Command-line entry point |

## License

Globberator is distributed under the [MIT License](LICENSE).
