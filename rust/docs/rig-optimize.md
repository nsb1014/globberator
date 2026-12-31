# Optimize a rig while preserving the rest mesh

Shape-preserving search for joint fold/stretch/volume faults; no clips required.

```sh
globberator rig optimize work/recipe.json --preserve-shape --out work/rig-1 --joints fore_upper_L --rounds 1
```

Minutes, not seconds (single pose: [rig pose](rig-pose.md)); [anatomy checks](anatomy.md) constrain trials. `--preserve-shape` always on. `--joints` takes `rom` bone names; default highest cost. Matching `_L`/`_R` optimized together, X mirrored.

Tries two `skin.diffusion` strengths, then axis pivot moves halved each of 1–4 `--rounds`. Changes only diffusion/pivots, never shape.

## Read the results

The report records the worst value of each measurement across positive and
negative bend, side bend and twist poses.

| Field | Measurement |
| --- | --- |
| `volume` | Absolute volume change divided by the volume of the smaller side of the joint |
| `fold` | Area fraction of blended triangles whose normals reverse relative to the expected rotation |
| `stretch` | Area-weighted root mean square of relative edge-length changes across the blend |

A lower sum of `volume + 3 × fold + stretch` wins. The joints beside it may not get noticeably worse.
If nothing helps, `changed` is false and you keep what you had.

- `candidate.json` holds the editable recipe.
- `rig-optimization.json` records the trial history, measurements before and
  after the rebuild, and the paths to the renders.
- `comparison.png` previews the first joint. Each entry in `strips` shows all
  six poses at the same camera and original rotations, before above and after
  below.

Rest mesh preservation does not certify motion, contacts or posed silhouette; verify clips/LODs.
