# Globberator

A Spore-style creature builder that runs inside Blender. You assemble a creature from a library of sculpted parts on a bendable spine. The body, limbs and skin parts fuse into one neutral-clay surface. The creature rigs itself, animates procedurally, and exports to glTF/GLB, FBX, USD or OBJ for any engine. An AI loop can build a creature from a reference image within the library's style.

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

Every command also runs through a regular Blender: `blender -b -P pf.py -- <command>`.

## Quick start

```sh
mkdir -p out/asset
python3 pf.py new --name "My creature" --out out/asset/recipe.json
python3 pf.py search "webbed foot"                     # find parts by shape, anatomy or function
python3 pf.py describe --part foot_webbed_long         # exact controls and ranges
python3 pf.py attach out/asset/recipe.json SHAPE.json --u .3 --theta -40 --out out/asset/recipe.json
python3 pf.py review out/asset/recipe.json --out out/asset/review          # render review views
python3 pf.py review out/asset/recipe.json --out out/asset/review --accept "what you checked"
python3 pf.py build out/asset/recipe.json --review out/asset/review/review.json --out out/asset/export --formats glb,blend
python3 pf.py animations list out/asset/export/CREATURE.blend               # matching motions from the animation library
```

The repository has no example creatures. Build each one from the part library and match its motion with the animation library.

## Commands

| Command | Purpose |
| --- | --- |
| `new`, `normalize`, `apply` | Start a recipe, clamp it into the style ranges, apply editor operations |
| `search`, `describe` | Find part families, and read their controls, placement rules and operations |
| `part`, `attach`, `surface` | Inspect or extract one shape, attach it to a creature, locate a body landmark |
| `review` | Render assembly review views and record acceptance. Building, animating and turntables require an accepted review. |
| `build` | Export GLB, FBX, USDZ, OBJ or .blend with baked clips. Optional extras: directional and turning clips (`--directions`, `--turns`), path walks (`--path`), walks over a terrain mesh (`--terrain`), a reach toward a point (`--reach-target`) and a contact report. |
| `render`, `animate`, `turntable`, `gallery` | Stills, clip videos, turntables, contact sheets |
| `animations list`, `animations bake` | Select and bake animation-library motions for a completed creature |
| `character` | Compile a classified humanoid brief into a rigged clay character |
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
