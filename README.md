# Globberator

Globberator builds rigged, animated creatures in Blender from a reference and a library of sculpted parts. Export the result as a game asset or an editable Blender file.

**Start with the [agent workflow](AGENTS.md)** for a new creature, a part edit, or motion on an existing rig.

Build and reimport a complete [Beagle, moth or ray from source](examples/README.md). Each guide includes the expected clips and checks for the exported GLB.

## Install

**Command line, headless.** Uses Blender as a Python module.

```sh
pip install bpy numpy scipy pillow
python3 pf.py --help
```

Every command also runs through a regular Blender: `blender -b --python-exit-code 1 -P pf.py -- <command>`.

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

`pf review` renders views into `out/asset/review` and runs coded checks: build warnings, tip fits, seating, buried, hidden and duplicate parts, and proportions when a reference is given. Review is optional on this branch: look at the images and fix what differs from the reference.

```sh
python3 pf.py build out/asset/fitted.json --out out/asset/export --formats glb,blend
```

Open the GLB from `out/asset/export` in a fresh scene to check the attachment and play the baked clips.

## Documentation

- Agents: [AGENTS.md](AGENTS.md). Worked builds: [examples](examples/README.md). Reference animations: [animation library](animation_library/README.md).
