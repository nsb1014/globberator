# Build and review a rig before motion

Choose the hierarchy and measured landmarks first ([rig fit](rig-fit.md)).
For names, axes and joint intent, use [rig inspect](rig-inspect.md);
to test a particular combined bend, use [rig pose](rig-pose.md).

## Build it in a clear pose

Construction rest is for making the skin, not the animal's usual stance.
Clay that touches at rest fuses. Keep appendages clear beyond their intended
roots (arms away from chest, wings partly open); bend knees and elbows
slightly in their folding plane. Author the usual stance in
[clip tracks or timed ops](motion-controls.md), with declared joint ranges.

If `check` reports `restFusion`, read `joined` for intended vs actual joined
length. Turn the limb outward before slimming it; preserve anatomy. Use
`rootReach` for a genuinely embedded upper limb or an independent shell for
sliding surfaces. In the usual stance, inspect shoulder/hip joins: a long sharp
crease may benefit from [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing)
(e.g. 0.7); hollow or flattened clay may benefit from
[mend --form](mend.md#keep-the-form-of-a-shoulder-or-hip). A passing check
does not establish a convincing join.

## Inspect

```sh
globberator rig inspect work/recipe.json --out work/initial
```

Review actual clay, joint names, limits, weights and isolated bends.
Use `--map-only` for names and intent without sweeps.

## Decide what should move

**Construction:** change proportions and regenerate descendants (not radii
or rotations). This moves each elbow outward by 0.01 recipe units:

```sh
globberator rig edit work/recipe.json --mode construct --bone fore_lower_L --delta 0.01,0,0 --mirror --out work/sculpt.json
```

Delta is ungrounded recipe XYZ, +X creature left. Shared paired limbs require
`--mirror` (opposite side reflects X). A first joint changes `rootOffset`;
a downstream joint changes the preceding segment, keeping later vectors.
Authored shape centers, cone endpoints and ring centers follow closest points
on the old chain: check rotated shapes and tight bends. Named `rig.spine`
joints move `spine_body` stations ([trunk frames](trunk-frames.md)); traced
profiles need their own edits. Authored joint trees use `at`/`rotate` or
[topology edits](topology-edits.md).

**Pivot:** when clay is right, move the center only, on one side or both.
Construction comes before absolute `rig.pivots`; start from a copy without
these overrides to change proportions again.

```sh
globberator rig edit work/sculpt.json --mode pivot --bone fore_upper_L --delta 0,0.01,0 --mirror --out work/rigged.json
```

## Exercise and verify

Compare [manual poses](rig-pose.md) and the actual clip. For weight bleed,
choose [connected transfer or diffusion](rig-controls.md#keep-weights-within-connected-regions);
neither unfuses clay. Optional [rig optimize](rig-optimize.md) searches
weights and pivots while preserving shape under declared anatomy constraints.
Repeat relevant poses on exported LODs when simplifying. To keep a rig before
authoring clips, use `keep RECIPE --no-anim --note TEXT`.
