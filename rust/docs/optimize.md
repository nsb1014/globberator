# Optimize a recipe against project measurements

`globberator optimize work/recipe.json --spec work/search.json --out work/pass-1`. [Anatomy](anatomy.md) constrains trials. Approved reference ratios use `diagnostics.proportions` landmarks.

```json
{"variables":[{"path":"/spine/0/h","min":0.10,"max":0.19}],"objectives":[{"metric":"ratio","name":"body_depth","target":0.33,"weight":2},{"metric":"volume_loss","name":"fore_upper_L"},{"metric":"collision","name":"walk","max_error":0.05,"weight":0}],"rounds":3}
```

Use JSON pointers into existing numeric fields, with zero-based array indices. Bounds include the current value; unlisted controls stay fixed. Integer switches, counts, key times, voxel, smoothing and fps are fixed. Trials reassemble at recipe voxel size; range-of-motion and clip measurements can be expensive.

| Metric | Name and value |
|---|---|
| `ratio` | Proportion; span divided by body length. Positive target. |
| `volume_loss` | Swept bone; largest absolute ROM volume change as share of smaller side. |
| `surface_fold` | Swept bone; largest folded share of blended surface in ROM. |
| `collision` | Clip; deepest qualifying median collision depth divided by height. |
| `ground` | Grounded clip; deepest qualifying median floor penetration divided by height. |
| `rest_fusion` | Omit name; longest rest-seam reach divided by height. |
| `anatomy` | Omit name; embedded anatomy cost. |
| `study` | Spec-relative JSON; mean normalized landmark distance at reference phases. |
| `reference` | Spec-relative `refs.lock.json#side`; one minus IoU ([compare/propose](reference-compare.md), held-out view). |

`draft:true` fits a [skeleton](rig-fit.md) using study only. It guesses the ground and does not measure anatomy or contact; repeat assembled to measure them.

Cost is weight × absolute difference from target. Default weight is 1, default target 0 except for ratios. `max_error` is a hard bound; weight 0 is constraint only. Missing joint, clip or ratio makes a trial invalid. The study path (for example `references/walk.json`) is relative to `work/search.json`. It reads once, uses game-project observations and only observed points; no max_error.

The search visits 1–16 variables in order, trying both bounds in the first round, then half, quarter and progressively smaller range steps. It runs 1–12 rounds (default 3), at most 1 + 2 × variables × rounds evaluations. It minimizes violation first, weighted error second. Ties retain the earlier candidate. Local search can miss coordinated changes. No feasible trial means failure and no recipe. Outputs are `candidate.json` (the original may win) and `optimization.json` (all trials and changes).
