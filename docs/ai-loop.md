# AI loop

The scripts in `ai/` turn a reference image into a recipe. They drive the same CLI and operations as the editor, so the AI never writes mesh data, only recipes. Model calls use the `anthropic` package and `ANTHROPIC_API_KEY`. Set `GLOBBERATOR_MODEL` to choose the model; the default is a Claude Haiku model. Set `PF_BLENDER` to a Blender executable to run the CLI through Blender instead of the `bpy` module.

## Image to creature

```sh
pip install anthropic
python3 ai/forge.py photo.png --out runs/photo                  # also --iterations, --tolerance, --part-rounds
```

The loop runs as follows:
1. Segment the reference image.
2. Draft a recipe from the part library.
3. Render it and score it. Feature match, silhouette IoU and proportions are weighted 4:3:2.
4. Propose edit operations, then fit proportions numerically.
5. Repeat until the score reaches the tolerance or stops improving.

For each identified feature, the loop reads that family's controls and critiques isolated views before fitting the assembly. `--part-rounds` sets that revision budget. Exports happen only after the assembled creature passes visual review. The run writes the best recipe, a rigged GLB with baked clips, previews, and `report.json`, which holds the scores, history and library gaps.

Numeric fitting only, with no model calls:

```sh
python3 ai/forge.py photo.png --out runs/x --init RECIPE.json --no-llm --accept "checked the review views"
```

`--accept` records your visual review so the run can export. Without it, the run stops after writing the recipe and review views.

## One-shot characters

For an upright humanoid, one classification request produces a rigged clay character:

```sh
PF_BLENDER=blender python3 ai/forge.py reference.png --one-shot --out out/character
```

A pipeline that has already classified the image can pass `--brief brief.json` and skip the model call. The format is defined in [character_brief.py](../polyforge/character_brief.py). `pf.py character BRIEF.json --out DIR` runs the same compiler directly.

The compiler handles proportions, paired limbs, face, hair, footwear and rigging. It writes:
- `character.glb`: neutral clay with skin weights, and no baked clips
- `character.motion.json`: role bindings and pose rules for the runtime controller
- `recipe.json`, `preview.png`, the classification and `report.json`

Changing the head fraction recomputes the body proportions and attachment positions. The recipe's `scale` controls resize joint chains together with their hands or footwear.

`--one-shot --general`, or a version 2 brief, is the experimental general path. The brief records the body plan, proportions, locomotion profile and desired features by host, function and silhouette. The compiler reports features it couldn't resolve, and produces Blender actions, a .blend and an animated GLB.

## Benchmarks

```sh
python3 ai/benchmark.py --recipes A.json B.json              # known-answer numeric fit, no API key
python3 ai/benchmark.py --reference held-out.png --out runs/held-out
python3 ai/benchmark.py --held-out index.json --out out/held-out
```

- **Known-answer fit:** each given recipe is rendered as a reference, perturbed, and fitted back. The report shows the recovered silhouette and knob error.
- **`--reference`:** runs a fresh draft on a held-out image and reports first-pass validity, edit turns, renders and token usage. Artistic acceptance still needs a person to look at the renders.
- **`--held-out`:** aggregates a frozen, annotated reference set. The index maps each case to reference, candidate and incumbent views and their review evidence. A case can declare `required_views`, a `validation_report` and `accepted_families`. The report covers rig validity, likeness, joint first-pass results and top-five retrieval separately.

`python3 -m polyforge.asset_validation held-out.json --out fidelity.json` writes a fidelity report from reference and rendered masks, independently marked landmarks and a visual review record. Missing evidence stays pending.
