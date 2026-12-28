# Optimize a rig while preserving the rest mesh

Use this when the silhouette already matches the project standard but skin
folds, stretches, or loses volume around a joint. Work in a new output
directory. The command needs no animation clips.

```sh
globberator rig optimize work/recipe.json --preserve-shape --out work/rig-1 --joints fore_upper_L --rounds 1
```

This optional search takes minutes rather than seconds; for one pose use [rig pose](rig-pose.md). Declared [anatomy checks](anatomy.md) constrain trials. `--preserve-shape` is always on. Select swept bone names from `rom`. The optimizer includes matching `_L` and
`_R` joints together and mirrors the displacement across X. Omit `--joints`
to start with the joint with the highest measured cost and its mirror.

It tries two strengths of `skin.diffusion`, then small moves of the pivot along each axis, halved in
each of 1 to 4 `--rounds`. It changes only `skin.diffusion` and `rig.pivots`, never the shape.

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

Check the strips against your project standard. Review affected clips, contacts and exported LODs as appropriate. Preserving
the rest mesh does not guarantee good motion, valid contacts or a better
silhouette under load.
