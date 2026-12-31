# Optimize a recipe against project measurements

[Anatomy checks](anatomy.md) constrain assembled searches. Variables are selected continuous controls (omitted controls fixed); approved local reference ratios use `diagnostics.proportions` landmarks.

```sh
globberator optimize work/recipe.json --spec work/search.json --out work/pass-1
```

Example: spine station half-height 0.14, `fore_upper_L` joint, walk clip:

```json
{
  "variables": [
    {"path": "/spine/0/h", "min": 0.10, "max": 0.19}
  ],
  "objectives": [
    {"metric": "ratio", "name": "body_depth", "target": 0.33, "weight": 2},
    {"metric": "volume_loss", "name": "fore_upper_L"},
    {"metric": "collision", "name": "walk", "max_error": 0.05, "weight": 0}
  ],
  "rounds": 3
}
```

JSON pointers to existing numeric fields (0-based arrays); bounds include current value. Not integer switches, counts, key times; voxel/smoothing/fps fixed. Default probes reassemble at recipe resolution and measure; ROM/clip metrics costly.

| Metric | Name | Value |
| --- | --- | --- |
| `ratio` | Proportion | Span/body length; positive `target` |
| `volume_loss` | Swept bone | Largest absolute ROM volume change / smaller side of joint |
| `surface_fold` | Swept bone | Largest folded fraction of blended surface in ROM |
| `collision` | Clip | Deepest qualifying median collision depth / body height |
| `ground` | Grounded clip | Deepest qualifying median floor penetration / height |
| `rest_fusion` | Omit | Longest reported rest seam reach / height |
| `anatomy` | Omit | Embedded anatomy cost |
| `study` | Relative JSON study path | Mean normalized landmark distance to observations at reference phases |

`"draft":true`: [starting skeleton](rig-fit.md) before clay, study only; guesses floor, no anatomy/contact. Repeat assembled to measure those.

Objective = weight × abs(measurement − target); default weight 1, target 0 except ratios. `max_error` hard absolute-error bound; weight 0 constraint only. Missing joint/clip/ratio invalidates trial.

Locked silhouette: `{"metric":"reference","name":"refs.lock.json#side"}` = 1 − IoU; lock relative to spec. Held-out view outside objectives; [reference propose](reference-compare.md) fits and checks it.

Motion: `{"metric":"study","name":"references/walk.json","weight":2}`; `--spec work/search.json` reads `work/references/walk.json` once. Keep observations in game project. Study only weighted error, no max_error; observed points only.

Search: 1–16 variables in order; both bounds first round, then 1/2, 1/4… range steps. 1–12 rounds (default 3), ≤1 + 2 × variables × rounds evaluations. Min constraint violation then weighted error; ties retain earlier candidate. Local search can miss coordinated improvements. No feasible candidate → failure, no recipe. Writes `candidate.json`, `optimization.json` (all trials/changes); original may win.
