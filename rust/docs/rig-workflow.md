# Build and review a rig before motion

Hierarchy/landmarks: [rig fit](rig-fit.md); axes/intent: [rig inspect](rig-inspect.md); combined bend: [rig pose](rig-pose.md).

## Build it in a clear pose

Rest clay that touches fuses; construction rest needn't be usual stance. Author stance in [tracks/timed ops](motion-controls.md) with declared ranges.

`restFusion.joined`: intended/actual joined length. `rootReach` for embedded limb, independent shell for sliding surface. [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing) (e.g. 0.7) for sharp crease; [mend --form](mend.md#keep-the-form-of-a-shoulder-or-hip) for hollow/flattened clay.

## Inspect

```sh
globberator rig inspect work/recipe.json --out work/initial
```

`--map-only`: names/intent without sweeps.

## Decide what should move

**Construction:** moves proportions/descendants, not radii/rotations (elbow +0.01 units):

```sh
globberator rig edit work/recipe.json --mode construct --bone fore_lower_L --delta 0.01,0,0 --mirror --out work/sculpt.json
```

Delta = ungrounded recipe XYZ (+X left); shared pairs require `--mirror` (reflect X). First joint changes `rootOffset`, downstream changes preceding segment, later vectors unchanged. Shape/cone/ring centers follow closest points on old chain; inspect rotated shapes/tight bends. `rig.spine` joints move `spine_body` stations ([trunk frames](trunk-frames.md)); traced profiles edit directly. Authored tree: `at`/`rotate` or [topology edits](topology-edits.md).

**Pivot:** moves center only, one/both sides. Construction precedes absolute `rig.pivots`; remove overrides in a copy to reconstruct.

```sh
globberator rig edit work/sculpt.json --mode pivot --bone fore_upper_L --delta 0,0.01,0 --mirror --out work/rigged.json
```

## Exercise and verify

[Manual poses](rig-pose.md), actual clip and exported LODs. [Connected transfer/diffusion](rig-controls.md#keep-weights-within-connected-regions) cannot unfuse clay; [rig optimize](rig-optimize.md) preserves shape under anatomy constraints. `keep RECIPE --no-anim --note TEXT` saves before clips.
