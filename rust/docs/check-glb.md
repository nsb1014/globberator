# Check a GLB without its recipe

`check --glb` runs every check that needs only the file. Use it on an export
edited in Blender, or on a model from another tool.

```sh
globberator check --glb creature.glb
globberator check --glb creature.glb --clips idle,walk --out checks
```

`--clips` names clips the file must hold. `--out` also saves the result as
`NAME.check.json`. The file is never changed.

## Read the result

- **`pass` and `gates`** cover the file's structure, its loops, planted feet and
  ground contact, and pieces that have come loose.
- **`findings`** are things to look at. They don't fail the check.
- **`skipped`** lists what needs the recipe, such as clipping between body
  parts and range-of-motion sweeps.
- **`jointLimitContract`** reports the actual exported local rotation,
  translation and scale channels against the frozen joint contract when present.
  It checks keys, interpolation midpoints and held endpoints; it does not
  reconstruct skin or surface motion. A malformed contract or measured motion
  outside the declared range fails, even without loop or ground declarations.
  A foreign or older GLB without a contract is `unmeasured`, not compliant;
  this check is listed under `skipped`. Native surface coverage can also be
  `partial`: see the affected clip rows.
- **`undeclaredClips`, `partlyDeclaredClips` and `unplayedClips`** list clips the
  checks could not fully judge.

A file that isn't valid glTF fails on that alone. Its other checks are listed
under `skipped` until you fix the errors under `validation`.

For a file this engine exported, the shared checks give the same results as
`check` on its recipe, when `--clips` names the clips the recipe expects.

## What counts as a failure

Beyond structural validity, physical checks are held to what the file declares. Our exports record which clips
loop, which stand on the ground and how coarse the clay was, so a clip that
breaks its loop or sinks fails.

Files from other tools rarely say any of that. A death clip should not loop, and
a swimmer may go below zero. For those clips the same measurements appear under
`findings`. The same goes for loose pieces when the file does not record its
clay size, which includes exports made before this command existed.

A clip that says only whether it loops, or only whether it stands on the ground,
is held to that half. The other half appears under `findings`.

Units are read as meters. Morph targets are measured at the weights the file sets.

One of our own hand-made clips that never said whether it stands on the ground is marked
`groundAssumed`. Its measurements are in the gate's detail and don't fail it.

## What is refused

The check stops, and says how to export again, when it would misread the file:

- compression, quantized positions or another required extension that changes
  the shape
- data stored outside the GLB
- more than four bone weights per vertex
- points, lines or triangle strips, or GPU instancing

Morph targets are played. A clip that cannot be played, for example one that moves targets
its mesh does not have, is listed under `unplayedClips` with the reason. If `--clips` names it, the check fails.
