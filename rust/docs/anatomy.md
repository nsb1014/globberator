# Set the anatomy before fitting

`globberator anatomy validate RECIPE.json`: rest geometry/pivots, no targets required.

## Observe without targets

`proportions.observations` = build `restProportions` = check `diagnostics.proportions`; no gate.

- `whole`, `regions`: XYZ spans/bounds of dense rest vertices, exact region IDs, recipe units; count 0 = unmeasured.
- `limbs`: exact instance names/sides, actual joint heads, segment lengths, end-to-end span, joint bounds; excludes tip/girdle segments.
- Grounded XYZ (+X left, +Y up, +Z forward), any rig orientation, before export scale.

Legacy `bodyLength`/`ratios`: trunk skin Z span, not longest axis. Zero/unmeasured Z → null; repeated fore/hind/tail roles → ambiguous `unavailableRatios`. Use exact joints/instances; existing normalized spans unchanged.

## Pin a measurement

[PNG measurement](reference-measure.md) or `anatomy validate RECIPE --views side,top,front`. Nonempty `anatomy.checks` pins targets.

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

Unique `name`, `source`, positive absolute `tolerance`; `confidence`: measured/estimated/design; `required:false` advisory. Cost = Σ absolute error/tolerance; pass ≤1 per check. Report actual/target/tolerance/pass. Missing landmarks/malformed checks error even advisory. Units: grounded dense recipe XYZ, before scale.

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

Required failures fail selected pieces diagnostic only; disclosed in kept/delivered version. Changed locks: `changes.anatomyChecksChanged`. Rig edits report measurements. Both optimizers validate start, skip violating trials, recheck result. Optional objective `{"metric":"anatomy"}`. Targets remain fixed as geometry/skin/pivots change. Silhouette hides depth; rest checks don't prove motion.
