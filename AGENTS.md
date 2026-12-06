# Globberator agent guide

Build rigged, neutral-clay creatures in Blender from a reference and the part library, and export GLB and `.blend` files.

## Run

- `pf` means `python3 pf.py` when `python3 -c "import bpy"` succeeds. Otherwise it means `blender -b --python-exit-code 1 -P pf.py --`. Run it from the checkout.
- `pf CMD --help` documents every flag. `pf describe` lists ops; `pf describe --part ID` describes a part; `pf search TERM` finds parts.
- Every `pf` command ends with one line `GLOBBERATOR_RESULT {json}` with `status`, `exit_code` and the outputs. It is on stdout, except for commands that print a JSON document to stdout (`search`, `surface`, `animations list`, and `describe` or `normalize` without `--out`), which put it on stderr.
- Start with `pf new --out RECIPE`, edit with `pf apply` and `pf attach`, look with `pf render` and `pf part`. Animated exports (`pf build` without `--no-anim`) need an accepted `pf review RECIPE --checks CHECKS.json --out DIR --accept` of the current recipe; see [checks](docs/checks.md#review-checks).

## Rules

1. Place parts by reading positions from the model, not by guessing: read the landmark's X Y Z, get `u` and `theta` with `pf surface RECIPE X Y Z`, then `pf attach`.
2. Build a local part when no stock part's shape matches the reference: `pf copy-part STOCK_ID --id NEW_ID --out DIR` copies the closest one into `DIR/local_parts/` for you to edit ([recipes](docs/recipes.md#build-a-local-part)).
3. Set form and orientation from the reference, never to satisfy a check.
4. Report every loosened tolerance and every answered review warning (ID and reason) to the user.
5. Never edit library part files; copy them with `pf copy-part` and edit the copy.

## References

| Doc | Read when |
| --- | --- |
| [recipes](docs/recipes.md) | Editing recipes, fitting parts, building a local part |
| [animation](docs/animation.md) | Choosing clips, library studies |
| [custom motion](docs/custom-motion.md) | Actions not covered by native clips |
| [checks](docs/checks.md) | Review checks, audits, tolerances |
| [workspace](docs/workspace.md) | `GLOBBERATOR_WORKSPACE` is set |
| [examples](examples/README.md) | Complete worked builds |
