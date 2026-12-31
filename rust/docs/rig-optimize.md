# Optimize a rig while preserving the rest mesh

`globberator rig optimize RECIPE --preserve-shape --out DIR --joints fore_upper_L --rounds 1` (minutes; quick [pose](rig-pose.md)). Shape preservation always on, [anatomy checks](anatomy.md) constrain trials; rom names/default highest cost, paired _L/_R together/X mirrored. Two skin.diffusion strengths then axis pivot moves halved each round (1–4); no shape changes.

## Read the results

Worst ±bend/side/twist metrics:

| Field | Metric |
|---|---|
| volume | Absolute volume change / smaller joint-side volume |
| fold | Area fraction blended triangles reversing normals vs expected rotation |
| stretch | Area-weighted RMS relative edge-length change across blend |

Minimize volume+3×fold+stretch; adjacent joints mustn't noticeably worsen. `changed:false` no improvement.
`candidate.json` recipe; `rig-optimization.json` trials/before/after rebuild metrics/render paths; `comparison.png` first joint, `strips` six poses same camera/rotations, before above. Does not measure clips/contacts/posed silhouette.
