# Build and review a rig before motion

Use [rig fit](rig-fit.md) to build a starting skeleton from landmark measurements.
[Anatomy checks](anatomy.md) constrain assembled searches.

Start with a rest shape you can pose. Use the reference to place spine
stations, limb mounts and joint centers. Generate volumes around the chains,
then fit the tips and details. Keep an appendage clear of its neighbors
except where it actually joins them. Use an independent shell for surfaces
that slide past one another. [Surface controls](rig-controls.md) explain
which operations can cross a seam.

## Build it in a clear pose

The rest pose is for building the skin. No clip has to show it. Clay that meets there grows into one skin, and
an arm built against the chest or a thigh against its neighbor drags that skin along with every move. So:

- **Place each limb free of the body and of other limbs** past the root it grows from, even if the animal
  usually holds it close. A figure with arms is commonly built with them out and down, halfway between hanging and
  level. A folded wing or a tucked fin is built partly open.
- **Bend elbows and knees a little** the way they fold, so that the joints know their direction.
- **Make the usual stance in the clips.** For arms, a steady [`hand`](motion-controls.md#move-the-end-of-a-limb) in each
  clip lowers them, over a generated clip too:

  ```json
  "stand": {"base": "idle", "overlay": {"arm.hand": [[0, 0.25, -0.9, 0.1], [1, 0.25, -0.9, 0.1]]}}
  ```

- **Move the limb before you slim it.** `check` warns with `restFusion` where a limb is grown to something past its
  root, and `joined` gives how far out along the limb, and how far is meant. If it goes too far, first turn the limb
  further out. Taper its inner side or move its mount only if that isn't enough. If the animal's upper limb really lies in the
  body that far, say so with `rootReach`.
- **Look at the shoulder or hip in the usual stance,** where it is bent furthest from how it was built. If the crease
  is long and sharp, give the limb a [`skinSpread`](limb-shape.md#let-the-skin-follow-a-deep-swing) of about 0.7. If the shoulder or hip then
  looks flat or hollow, [`motion mend --form`](mend.md#keep-the-form-of-a-shoulder-or-hip) gives it back the roundness of the clay.
- **Look at the join** as well. A passing check doesn't mean that the armpit looks right.

## Inspect

```sh
globberator rig inspect work/recipe.json --out work/initial
```

[Inspect](rig-inspect.md) produces four sheets without recording any animation.
Check the silhouette in clay, map the numbered joints to the joint table,
verify which surfaces each bone owns, then look at the isolated bends.

## Decide what should move

Use `construct` while adjusting proportions. The following edit moves both
elbows out by 0.01 recipe units. The lower limbs, tips and attachments are
regenerated from their new chain positions. Supply a fresh output file.

```sh
globberator rig edit work/recipe.json --mode construct --bone fore_lower_L --delta 0.01,0,0 --mirror --out work/sculpt.json
```

- Deltas are XYZ in the ungrounded recipe frame. Positive X points left.
  On paired limbs the two sides share a definition, so supply `--mirror`.
  The named side gets the requested displacement and the other reflects X.
- Moving the first joint sets a limb's `rootOffset` relative to the mount.
  Moving a downstream joint changes the preceding segment, keeping later
  segment vectors fixed. For authored limb shapes, centers, cone endpoints
  and ring centers follow their closest points on the old chain. Inspect
  rotated shapes and tight bends manually. Radii and rotations stay fixed.
- Move a named `rig.spine` joint to reposition its station on a `spine_body`
  ([trunk frames](trunk-frames.md)). A traced profile has its own contour
  controls.
- Joints declared in `skeleton.joints` move through their own `at` and
  `rotate`, or through the topology edits in [joint trees](skeleton.md).
  `rig reach` poses their limits and solves reach targets.
- Construction edits precede absolute pivot overrides. Start from a copy
  without `rig.pivots` when you want to change proportions again.

Use `pivot` when the sculpt looks right and a rotation center needs to move.
This writes absolute rest coordinates to `rig.pivots`. A pivot edit can
target one side or both. The other joints and the clay stay as they are.

```sh
globberator rig edit work/sculpt.json --mode pivot --bone fore_upper_L --delta 0,0.01,0 --mirror --out work/rigged.json
```

Review weights after changing pivots. For unwanted pulls between nearby
surfaces, try [`skin.diffusion`](rig-controls.md#diffuse-skin-weights-over-the-surface) before
painting. It can't part surfaces that have fused. [Optimize](rig-optimize.md) can search
regional diffusion and pivot offsets while holding the sculpt fixed.

## Exercise and verify

```sh
globberator rig optimize work/rigged.json --preserve-shape --joints fore_upper_L --out work/trial
globberator rig pose work/trial/candidate.json --spec poses.json --out work/poses
globberator build work/trial/candidate.json --no-anim --out work/export
```

[Manual poses](rig-pose.md) exercise single joints and combined bends.
Check extension, compression, side clearance and twists. Repeat the poses
with the exported GLB and LOD index in the spec to check the actual game
mesh. The dense sculpt and simplified mesh can deform differently.

To save the version while only the rig is ready, use `keep RECIPE --no-anim --note TEXT`.
It checks the shape and the joints, and leaves the clips for later.
