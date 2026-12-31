# Set the anatomy before fitting

`globberator anatomy validate RECIPE.json` measures rest geometry and pivots without targets.

## Observe without targets

The same observations appear in `proportions.observations`, build `restProportions`, and check `diagnostics.proportions`. They do not impose a gate.

- `whole` and `regions` report XYZ spans and bounds of dense rest vertices using exact region IDs, in recipe units. A count of zero means unmeasured.
- `limbs` reports exact instance names and sides, joint heads, segment lengths, end-to-end spans and joint bounds. Tip and girdle segments are excluded.
- Measurements use grounded XYZ (+X left, +Y up, +Z forward), regardless of rig orientation, before export scaling.

Legacy `bodyLength` and `ratios` use the trunk skin's Z span, not its longest axis. Zero or unmeasured Z produces null. Repeated fore, hind or tail roles are ambiguous and listed in `unavailableRatios`. Use exact joints or instances; existing normalized spans are unchanged.

## Pin a measurement

Use [PNG measurement](reference-measure.md) or `anatomy validate RECIPE --views side,top,front`. A nonempty `anatomy.checks` array pins targets.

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

Provide a unique `name`, a `source` and a positive absolute `tolerance`. Set `confidence` to measured, estimated or design. `required:false` makes the check advisory. Cost is the sum of absolute error divided by tolerance. A check passes if its error is at most one tolerance. The report gives actual, target, tolerance and pass. Missing landmarks or malformed checks are errors even for advisory checks. Coordinates use grounded dense XYZ in recipe units, before scaling.

| metric | Inputs |
| --- | --- |
| distance | two `bones`, Euclidean or absolute separation along optional `axis` |
| offset | two `bones`, second−first along `axis`, actual pivots |
| landmark_ratio | absolute separation of two `bones` along `axis` / `baseline`: spine (first-last station Z), withers (ground-trunk top), joints (second `reference` pair on same axis) |
| ratio | `key` in legacy ratios; ambiguous/unavailable forbidden |
| aspect | two distinct `axes` e.g. xz, whole-mesh span first/second |
| width_ratio | `side` L/R; max lateral reach in `band` and `reference` Z intervals, same Y `height`; lower-inclusive |
| silhouette | reference `view`, 64-value `profile`, target 0; mean absolute error / projected width; missing strip costs 1 per coordinate |
| coverage | 1–128 `points` on two distinct `axes`, fraction covered by projected triangles; xz=[X,Z] recipe; 1=join, 0=gap |
| paired_part | number of lateral sides with additive primitive bounds centered there, exact `tag`; placement not visibility |
| limb_count | instantiated chains including mirrors, exact `role` |

## Enforcement

Required failures fail only the selected pieces diagnostic and are disclosed in kept and delivered versions. `changes.anatomyChecksChanged` identifies changed locks. Rig edits report measurements. Both optimizers validate the start, skip trials that violate constraints and recheck the result. The optional objective is `{"metric":"anatomy"}`. Targets remain fixed when geometry, skin or pivots change. A silhouette hides depth. Rest checks do not establish motion quality.
