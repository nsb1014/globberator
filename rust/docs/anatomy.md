# Set the anatomy before fitting

`globberator anatomy validate RECIPE.json` measures actual resting geometry
and pivots, without needing targets. Use exact region/bone names to inspect
proportions; add checks only for project measurements you want to pin.

## Observe without targets

Validation returns `proportions.observations`; the same observations
appear in build `restProportions` and check `diagnostics.proportions`.
No new gate is implied.

- `observations.whole` and `observations.regions`: XYZ bounds and spans
  of **actual dense rest vertices**, in recipe units before export scale.
  Region keys are exact source region IDs; count zero means no surface
  measurement, not zero size.
- `observations.limbs`: full instance names, including sides (e.g.
  `appendage_L`), regardless of role. Actual resolved rest joint heads,
  segment lengths, end-to-end span and joint bounds. Separate tip bones
  and girdles aren't counted as chain segments.
- Upright, horizontal and spineless rigs need no normalization axis.
  Observations use grounded XYZ recipe axes, Y up; spans are independent
  of export scale.

Legacy `bodyLength` and `ratios` normalize by trunk-dominated skin's Z
extent, not longest-axis length. Named spans retain their definitions for
existing locks. Without a measurable nonzero Z extent the ratio is
unavailable/null. Repeated fore/hind/tail roles have no unique alias;
`unavailableRatios` lists conflicting instances. Use exact joint pairs or
per-instance observations instead of silently changing a lock.

## Pin a measurement

[Measure a PNG](reference-measure.md) or use
`anatomy validate RECIPE --views side,top,front` on a reference recipe.
Distinguish visible landmarks from inferred pivots, document a proxy
or design choice, and keep source evidence locally. For repeated
comparison put a nonempty `anatomy.checks` array in the recipe and retain
its targets across edits. Example:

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
absolute error divided by tolerance to the summed cost. A check passes
when that error is at most one. Validation reports `actual`, `target`,
`tolerance` and `pass`. Missing landmarks or malformed checks
are errors even for advisory observations.

The coordinate frame is the grounded dense rest mesh before export scaling.
Use recipe units. X points left, Y up and Z forward.

| Metric | Inputs and interpretation |
| --- | --- |
| `distance` | Two `bones`, straight-line distance or absolute separation along optional `axis`. |
| `offset` | Two `bones`, second minus first along `axis`. Uses actual rest pivots. |
| `landmark_ratio` | Absolute separation of two `bones` along `axis` divided by `baseline`. Use `spine` for the first-to-last station Z span, `withers` for ground to trunk top, or `joints` with a second `reference` bone pair on the same axis. |
| `ratio` | A `key` from `proportions.ratios`, normalized by the legacy measured trunk Z extent. Ambiguous or unavailable legacy aliases cannot be pinned. |
| `aspect` | Two distinct `axes` such as `xz`, first whole-mesh span divided by second. |
| `width_ratio` | For `side` L or R, compare maximum lateral reach in two Z intervals, `band` and `reference`, within the same Y `height` interval. Bounds include the low end only. |
| `silhouette` | Copy `view` and the 64-value `profile` from a reference. Target zero. Mean absolute error in fractions of projected width. A missing strip costs one per coordinate. |
| `coverage` | Fraction of 1–128 `points` covered by projected triangles on two distinct `axes`. For `xz` use [X,Z] recipe coordinates. Target one to protect a join, zero for empty space. |
| `paired_part` | Number of lateral sides with additive primitive bounds centered on that side for the exact `tag`. Checks placement, not visibility. |
| `limb_count` | Count instantiated chains with the exact `role`, including mirrored chains. |

## Enforcement

A required failure fails the requested pieces diagnostic. It stays disclosed in a kept version
and delivery; without that diagnostic the requirement is not run. When a kept version has other anatomy checks than the earlier measured
one, `changes.anatomyChecksChanged` says so: a looser target is not a better fit.
Rig edits show the measurements too.

Both optimizers check the starting model, skip trials that violate required
constraints, and recheck the rebuilt result. To fit within the allowed
range, add `{"metric":"anatomy"}` to generic optimization objectives.
Geometry, weights and joint positions can be adjusted without rewriting the
specification. A silhouette cannot detect hidden surfaces, and rest checks cannot
establish realistic motion; see [visual review](review.md).
