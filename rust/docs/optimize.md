# Optimize a recipe against project measurements

`globberator optimize work/recipe.json --spec work/search.json --out work/pass-1`; [anatomy](anatomy.md) constraints. Use approved ratio landmarks from diagnostics.proportions.

```json
{"variables":[{"path":"/spine/0/h","min":0.10,"max":0.19}],"objectives":[{"metric":"ratio","name":"body_depth","target":0.33,"weight":2},{"metric":"volume_loss","name":"fore_upper_L"},{"metric":"collision","name":"walk","max_error":0.05,"weight":0}],"rounds":3}
```

Existing numeric JSON pointers, 0-based, bounds include current; unlisted fixed. No integer/count/key-time switches; voxel/smoothing/fps fixed. Probes reassemble at recipe voxel; ROM/clip expensive.

| Metric | Name; value |
|---|---|
| ratio | Proportion; span/body length, target positive |
| volume_loss | Swept bone; max abs ROM volume change/smaller side |
| surface_fold | Swept bone; max folded blended-surface share in ROM |
| collision | Clip; deepest qualifying median collision/height |
| ground | Grounded clip; deepest qualifying median floor penetration/height |
| rest_fusion | Omit; longest rest seam reach/height |
| anatomy | Omit; embedded anatomy cost |
| study | Spec-relative JSON; mean normalized landmark distance at reference phases |
| reference | Spec-relative refs.lock.json#side; 1−IoU ([compare/propose](reference-compare.md), held-out view) |

draft:true [skeleton](rig-fit.md), study only, guesses floor/no anatomy/contact; repeat assembled. Weight×abs(value−target), default weight1/target0 except ratio; max_error hard bound, weight0 constraint only; missing joint/clip/ratio invalid. Study path e.g. references/walk.json relative work/search.json; read once, game-project observations only, observed points only, no max_error.

1–16 vars ordered; both bounds first round then 1/2,1/4… range. 1–12 rounds default3, ≤1+2×vars×rounds evals. Min violation then weighted error; ties earlier. Local optimum can miss coordinated moves. No feasible → failure/no recipe. candidate.json (original may win), optimization.json all trials/changes.
