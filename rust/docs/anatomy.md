# Set the anatomy before fitting

Start with a view, a source and two or three features that define the animal.
Record the visible landmarks separately from inferred joint centers. For a
fictional design, name the proxy and what it can tell you. Keep the original
images, research notes and comparison renders in the local project. The recipe
carries the measurements so moving it between runs preserves the targets.

1. [Measure a PNG](reference-measure.md) with `reference measure --spec side.json`.
   Record its view, baseline, source and any inference. For a project reference
   recipe, use `anatomy validate RECIPE --views side,top,front` to obtain its
   profiles and proportions. The MCP actions are `reference` with `measure`
   and `anatomy` with `validate`.
2. Put a nonempty `anatomy.checks` array in the recipe. Copy a measured
   profile or ratio into the appropriate check. Keep that target fixed as the
   model changes. An example check for a left foreleg is shown below.
3. Run `globberator anatomy validate RECIPE.json`. Read
   `actual`, `target`, `tolerance` and `pass` for each check. If the input
   misses a required target, correct the construction or pivot first.
4. Compare clay, joints and bent poses with the reference. Review complementary
   angles and motion on the exported mesh. Give an independent reviewer the
   brief, original views and candidate renders without showing scores.

```json
{
  "anatomy": {
    "checks": [
      {
        "name": "elbow behind shoulder",
        "metric": "offset",
        "axis": "z",
        "bones": ["fore_upper_L", "fore_lower_L"],
        "target": -0.072,
        "tolerance": 0.035,
        "source": "Side photo, standing. The elbow is inferred under the ribs",
        "confidence": "estimated"
      }
    ]
  }
}
```

## Measurements

Use unique names, a source and a positive absolute tolerance. Confidence is
`measured`, `estimated` or `design`. Confidence describes the evidence.
Use `required: false` for advisory observations. All checks contribute
absolute error divided by tolerance to the summed cost. A required check
passes when that error is at most one. Missing landmarks or malformed checks
are errors even for advisory observations.

The coordinate frame is the grounded dense rest mesh before export scaling.
Use recipe units. X points left, Y up and Z forward.

| Metric | Inputs and interpretation |
| --- | --- |
| `distance` | Two `bones`, straight-line distance or absolute separation along optional `axis`. |
| `offset` | Two `bones`, second minus first along `axis`. Uses actual rest pivots. |
| `landmark_ratio` | Absolute separation of two `bones` along `axis` divided by `baseline`. Use `spine` for the first-to-last station Z span, `withers` for ground to trunk top, or `joints` with a second `reference` bone pair on the same axis. |
| `ratio` | A `key` from `proportions.ratios`, normalized by measured trunk length. |
| `aspect` | Two distinct `axes` such as `xz`, first whole-mesh span divided by second. |
| `width_ratio` | For `side` L or R, compare maximum lateral reach in two Z intervals, `band` and `reference`, within the same Y `height` interval. Bounds include the low end only. |
| `silhouette` | Copy `view` and the 64-value `profile` from a reference. Target zero. Mean absolute error in fractions of projected width. A missing strip costs one per coordinate. |
| `coverage` | Fraction of 1–128 `points` covered by projected triangles on two distinct `axes`. For `xz` use [X,Z] recipe coordinates. Target one to protect a join, zero for empty space. |
| `paired_part` | Number of lateral sides with additive primitive bounds centered on that side for the exact `tag`. Checks placement, not visibility. |
| `limb_count` | Count instantiated chains with the exact `role`, including mirrored chains. |

## Enforcement

A required failure fails `check` and a kept version, so it can't be delivered or
made a standard. When a kept version has other anatomy checks than the last good
one, `changes.anatomyChecksChanged` says so: a looser target is not a better fit.
Rig edits show the measurements too. Build and check still produce diagnostic outputs. The five file and motion gates
remain separate from the anatomy result in `diagnostics.anatomy`.
An unconfigured recipe returns `configured: false` from validation.

Both optimizers check the starting model, skip trials that violate required
constraints, and recheck the rebuilt result. To fit within the allowed
range, add `{"metric":"anatomy"}` to generic optimization objectives.
Geometry, weights and joint positions can be adjusted without rewriting the
specification. Review candidate renders even when every check passes. A
silhouette cannot detect hidden surfaces, and rest checks cannot establish
realistic motion.
