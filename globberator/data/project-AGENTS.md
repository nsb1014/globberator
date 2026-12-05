# Work on this creature

Use the supplied framework checkout and absolute workspace path. Read the checkout’s AGENTS.md. Run its pf.py with Blender from this project directory as described in docs/workspace.md in the checkout.

Use the user's brief and references in `work/references/`. Keep the live recipe in `work/recipe.json`, editable shapes, motion inputs and notes in `work/src/`, and attribution in `work/credits.md`. Put review images and generated exports under `scratch/`. Use `pf project save ID LABEL` with selected evidence and deliverables when the user wants a named handoff.

- Use a stock part when its silhouette and articulation fit. Adapt its instance when its controls can reach the target. Author a local shape or limb chain when the reference calls for different geometry.
- Fit into scratch first and run `pf project promote ID scratch/FIT.json` to update the live recipe. Use `set_part` or `set_limb` with the existing UID so mounted children keep their host. `attach` embeds a normalized copy of the source.
- Use supported animation inputs for supported actions. For other movement, record what is missing and the explicit authoring route, such as a private runtime or an authored Blender scene. Source files here are stored as data.
- Run `pf project status ID` before a build, especially after importing a recipe. Correct unsafe recipe names before exporting, since the legacy build command uses the name for output filenames. Inspect the current review images in `scratch/review/`. Regenerate review after changes to the recipe or its inputs.
- For a handoff, run `pf project status ID --verify LABEL`. Read `saved/LABEL/revision.json` for the exact export. Read its sibling provenance record for the command, runtime and framework commit or included source archive. Open that export in a clean scene and play any clips you intend to deliver. Continue editing under `work/` and save a new label for the next handoff.
