# Work on this creature

Read `AGENTS.md` and `docs/workspace.md` in the framework checkout. Run its `pf.py` with Blender from this project directory, with `GLOBBERATOR_WORKSPACE` set to the workspace's absolute path.

- Inputs: the user's brief, and references in `work/references/`.
- Live recipe: `work/recipe.json`. Fit into `scratch/`, then `pf project promote ID scratch/FIT.json`.
- Build inputs (shapes, motion scripts): `work/src/`. Motion notes: `work/references/motion/`. Attribution: `work/credits.md`.
- Before a build, run `pf project status ID`. A change to the recipe or anything in `work/src/` makes the review stale.
- To take over a handoff: run `pf project status ID --verify LABEL`, read `saved/LABEL/revision.json` and its provenance, then continue in `work/`. Save each new handoff under a new label.
