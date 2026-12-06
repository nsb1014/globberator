# Globberator

Build rigged, neutral-clay creatures in Blender from a reference, and export GLB and `.blend` files.

## Goal

Make the best model and animation you can of the animal in the reference: it should look like that animal and move the way that animal really moves. Judge your work by comparing renders and clips with the reference, not by whether a command passes. Report to the user what still differs, what you inferred, and what you could not do.

## Tools

- `pf` means `python3 pf.py` when `python3 -c "import bpy"` succeeds, otherwise `blender -b --python-exit-code 1 -P pf.py --`. Run it from the checkout. `pf CMD --help` documents every flag.
- Every command ends with one line `GLOBBERATOR_RESULT {json}` (on stderr for commands that print a JSON document: `search`, `surface`, `animations list`, `describe` and `normalize` without `--out`).
- Recipe: `pf new --out RECIPE`, then `pf apply RECIPE OPS.json --out NEXT.json` (`pf describe` lists ops). Place a part with `pf attach RECIPE SHAPE --u U --theta THETA --out NEXT.json` (`--on LIMB_UID` for a limb tip); `pf surface RECIPE X Y Z` gives `u` and `theta` for a point on the body.
- Parts: `pf search TERMS`, `pf describe --part ID`, `pf part ID --out DIR` (shape and renders). `pf part ID --edit-geometry NEW_ID --out BUILD`, with BUILD the folder holding the recipe, copies that part's generator into `BUILD/local_parts/NEW_ID.py` to edit into your own part, with its shape in `BUILD/local_parts/NEW_ID.shape.json` (`--blank` keeps only how it mounts). Afterwards `pf part NEW_ID --out BUILD/preview` previews it. Never edit the library's files.
- Look: `pf render RECIPE --views VIEWS [--pose CLIP@SECONDS] --out DIR`.
- Construction: `"construction": "metaball"` fuses body and limb chains into one skin; a local part with `"regions": {"skin": "field"}` in its `PART` fuses into it too.
- Export: `pf build RECIPE --formats glb,blend --out DIR` bakes the native clips (`--no-anim` for a static rig). `pf animations list FILE` and `pf animations bake FILE --entry ID --out DIR` use library studies.
- Optional checks: `pf review RECIPE --out DIR` renders standard views and measures seating and proportions; `pf audit FILE.glb --out audit.json` measures playback, ground contact and skin strain.

## Resources

- `examples/`: complete builds (a real dog from photos, an invented moth and ray), with how they measured references, authored local geometry and skin weights, and scripted motion from observations.
- `library/` and `globberator/parts/`: the part library (`pf search`, `pf describe`).
- `animation_library/`: reference pose sheets and decks for many body plans and actions.
