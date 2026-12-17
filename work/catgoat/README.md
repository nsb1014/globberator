# Horned cat (cat-goat chimera)

Built with the Rust engine from the user's reference image (`ref/reference.png`).

## Deliverables (`run/final/`)
- `horned_cat.glb`: game GLB, one clay material, one skin (55 joints), LODs 20000/8000/3000 triangles.
  Clips: idle, walk, trot, gallop, sniff, eat, lie, pounce, headbutt.
- `review.mp4`, `contact_sheet.png`: review video and sheet. `summary.json`, `horned_cat.report.json`: gates and diagnostics.
- `recipe.json`: the accepted recipe (same as `run/candidates/002/recipe.json`).

## Sources
- `ref/front_measure.json` + `.out.json`: landmark ratios measured on the reference (eye spacing baseline).
- `ref/MOTION.md`: expected clips, motion sources and unknowns.
- `tools/`: blockout generator, horn/spike shape builders and the authored motion (`motion.py` writes `ops9.json`).
- `r6.json` + `ops9.json` -> `r9.json` (accepted candidate 002).

Rebuild: `python3 pf.py rust run finish work/catgoat/run` (from the repo root).
