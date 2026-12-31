# Build and review a rig before motion

[Fit](rig-fit.md) · [inspect](rig-inspect.md) · [pose](rig-pose.md)

## Build it in a clear pose

Touching rest clay fuses. [Tracks/ops](motion-controls.md) set stance.
restFusion.joined: intended/actual joined length. Embedded limb rootReach; sliding shell independent; crease [skinSpread](limb-shape.md#let-the-skin-follow-a-deep-swing) ~0.7; hollow/flat [mend --form](mend.md#keep-the-form-of-a-shoulder-or-hip).

## Inspect

`globberator rig inspect RECIPE --out DIR --map-only`: names/intent, no sweeps.

## Decide what should move

```sh
globberator rig edit RECIPE --mode construct --bone fore_lower_L --delta 0.01,0,0 --mirror --out sculpt.json
globberator rig edit sculpt.json --mode pivot --bone fore_upper_L --delta 0,0.01,0 --mirror --out rigged.json
```

construct: proportions/descendants, not radii/rotations; first joint rootOffset, else preceding segment, later vectors unchanged; shape/cone/ring centers follow nearest old-chain point (check bends/rotated shapes). rig.spine moves spine_body stations ([trunk frames](trunk-frames.md)); traced profiles edit directly; authored at/rotate or [topology edits](topology-edits.md).
pivot: center only (one/both sides). Both deltas ungrounded recipe XYZ/+X left, shared construct requires --mirror (X reflection). Absolute rig.pivots applied after construct; remove overrides in copy to reconstruct.

## Exercise and verify

[Manual poses](rig-pose.md). [Connected transfer/diffusion](rig-controls.md#keep-weights-within-connected-regions) can't unfuse clay; [rig optimize](rig-optimize.md) preserves shape/anatomy. `keep RECIPE --no-anim --note TEXT` before clips.
