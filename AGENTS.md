# Globberator agent guide

Build rigged, neutral-clay creatures in Blender from a reference and the part library, and export GLB and `.blend` files.

## Run

- `pf` means `python3 pf.py` when `python3 -c "import bpy"` succeeds. Otherwise it means `blender -b --python-exit-code 1 -P pf.py --`. Run it from the checkout.
- `pf CMD --help` documents every flag. `pf describe` lists ops; `pf describe --part ID` describes a part; `pf search TERM` finds parts.
- Every `pf` command ends with one line `GLOBBERATOR_RESULT {json}` with `status`, `exit_code` and the outputs. It is on stdout, except for commands that print a JSON document to stdout (`search`, `surface`, `animations list`, and `describe` or `normalize` without `--out`), which put it on stderr.
- Start with `pf new --out RECIPE`. Get any part's shape with `pf part PART_ID --out DIR`, place it with `pf attach`, edit with `pf apply`, look with `pf render` and `pf part` ([recipes](docs/recipes.md#shapes)). Animated exports (`pf build` without `--no-anim`) need an accepted `pf review RECIPE --checks CHECKS.json --out DIR --accept` of the current recipe; see [checks](docs/checks.md#review-checks).

## Rules

1. Place parts by reading positions from the model, not by guessing: read the landmark's X Y Z, get `u` and `theta` with `pf surface RECIPE X Y Z`, then `pf attach`.
2. When no part's shape matches the reference, author one: `pf part PART_ID --edit-geometry NEW_ID --out BUILD` copies the geometry of the part that mounts the same way into `BUILD/local_parts/` to edit (`--blank` keeps only the mount). Fit it like any part ([recipes](docs/recipes.md#build-a-local-part)).
3. Set form and orientation from the reference, never to satisfy a check.
4. Report every loosened tolerance and every answered review warning (ID and reason) to the user.
5. Never edit library part files; author with `pf part --edit-geometry` instead.
6. Limb segments are visible: give a limb only the segments and thickness the reference shows. A limb that continues smoothly into the body is shaped with its segments and radii in metaball construction, and its tip can fuse in with a `field` region. A `foot` socket tip bears weight and steps ([recipes](docs/recipes.md#shapes)).

## References

| Doc | Read when |
| --- | --- |
| [recipes](docs/recipes.md) | Editing recipes, fitting parts, building a local part |
| [animation](docs/animation.md) | Choosing clips, library studies |
| [custom motion](docs/custom-motion.md) | Actions not covered by native clips |
| [checks](docs/checks.md) | Review checks, audits, tolerances |
| [workspace](docs/workspace.md) | `GLOBBERATOR_WORKSPACE` is set |
| [examples](examples/README.md) | Complete worked builds |
