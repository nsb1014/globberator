# Optimize a rig while preserving the rest mesh

`globberator rig optimize RECIPE --preserve-shape --out DIR --joints fore_upper_L --rounds 1` takes minutes (a single [pose](rig-pose.md) is quicker). Shape preservation is always on. [Anatomy checks](anatomy.md) constrain trials. `--joints` accepts `rom` names; the default is the highest cost. Paired `_L` and `_R` joints are optimized together, mirrored in X. It tests two `skin.diffusion` strengths, then moves pivots along axes, halving each round (1–4 rounds). Shape does not change.

## Read the results

Worst metrics across positive and negative bend, side bend and twist:

| Field | Metric |
|---|---|
| volume | Absolute volume change divided by smaller joint-side volume |
| fold | Area fraction of blended triangles whose normals reverse against expected rotation |
| stretch | Area-weighted root mean square of relative edge-length changes across the blend |

The lowest `volume + 3×fold + stretch` wins. Adjacent joints must not noticeably worsen. `changed:false` means no improvement.
`candidate.json` contains the recipe. `rig-optimization.json` records trials, metrics before and after rebuilding, and render paths. `comparison.png` previews the first joint. `strips` shows six poses with the same camera and rotations, before above. These results do not measure clips, contacts or posed silhouette.
