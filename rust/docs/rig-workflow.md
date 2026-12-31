# Build and review a rig before motion

[Fit](rig-fit.md) · [inspect](rig-inspect.md) · [pose](rig-pose.md)

## Build it in a clear pose

Touching rest clay in the same shell can fuse. [Tracks/ops](motion-controls.md) can set a different stance. `restFusion.joined` reports intended and actual joined length. A rest pose or shape change can create a gap; `rootReach` controls embedded limbs, `continuous` blends with the host throughout, and `independent` creates a separate shell without automatic weight sharing. [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing) widens a shared bend band (0.7 is an illustrative setting); [mend --form](mend.md#keep-the-form-of-a-shoulder-or-hip) changes locally hollow or flattened skin.

## Inspect

`globberator rig inspect RECIPE --out DIR --map-only`: reports names and intent without sweeps.

## Decide what should move

```sh
globberator rig edit RECIPE --mode construct --bone fore_lower_L --delta 0.01,0,0 --mirror --out sculpt.json
globberator rig edit sculpt.json --mode pivot --bone fore_upper_L --delta 0,0.01,0 --mirror --out rigged.json
```

`construct` changes proportions and descendant placement, not radii or rotations. For the first joint it changes `rootOffset`; otherwise it changes the preceding segment. Later vectors stay unchanged. Shape, cone and ring centers follow the nearest point on the old chain (check bends and rotated shapes). `rig.spine` moves `spine_body` stations ([trunk frames](trunk-frames.md)). Edit traced profiles directly; authored joints use `at`/`rotate` or [topology edits](topology-edits.md).
`pivot` changes only the center, on one or both sides. Both modes use ungrounded recipe XYZ distances, with +X left. Shared construction requires `--mirror` (X reflection). Absolute `rig.pivots` apply after construction. Remove overrides in a copy to reconstruct.

## Exercise and verify

[Manual poses](rig-pose.md). [Connected transfer/diffusion](rig-controls.md#keep-weights-within-connected-regions) cannot unfuse clay. [Rig optimize](rig-optimize.md) preserves shape and constrains anatomy. `keep RECIPE --no-anim --note TEXT` saves a version without clips.
