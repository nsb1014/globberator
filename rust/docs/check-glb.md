# Check a GLB without its recipe

## Convert an FBX first

```sh
globberator glb convert IN.fbx --out OUT.glb [--textures DIR]
globberator glb inspect OUT.glb
globberator check --glb OUT.glb --only clips,ground
```

The FBX reader writes a new self-contained GLB and `OUT.report.json` (both paths must be unused). It reports converted counts, delivered clips, unresolved textures and unsupported features; the sidecar contains detailed source and sampling evidence. `--textures` searches the specified folder by file name only and reports missing or ambiguous matches. Without it, no external pictures are opened.

`check --glb FILE` lists the three available checks without opening the file. Select clips, ground, pieces or all. Use a selected check on an export
edited in Blender, or on a model from another tool.

```sh
globberator check --glb creature.glb --only all
globberator check --glb creature.glb --only clips --clips idle,walk --out checks
```

`--clips` names clips the file must hold when clips is selected. Every selected run saves `NAME.check.json`; without `--out` this is retained in a temporary result folder. The response gives its path, selected status and concise findings. The file is never changed. Recipe-only checks, build options and `--fresh` are refused.

## Read the result

The saved report keeps all measured rows; the console shows the selected result and worst actionable findings.

- **`pass` and `gates`** cover the file's structure, its loop endpoints (not smooth playback), planted feet and
  ground contact, and pieces that have come loose.
- **`findings` in the saved report** are advisory things to look at; they do not fail the check. The compact console also shows failed gates as errors.
- **`skipped`** lists what needs the recipe, such as clipping between body
  parts and range-of-motion sweeps.
- **`jointLimitContract`** checks exported local rotation, translation and
  scale against frozen joint ranges at keys, midpoints and held endpoints.
  Malformed contracts or out-of-range motion fail. An absent contract is
  `unmeasured` and skipped, not proof of compliance; native surface coverage
  may be `partial` (see clip rows).
- **`undeclaredClips`, `partlyDeclaredClips` and `unplayedClips`** list clips the
  checks could not fully judge.

A file that isn't valid glTF fails on that alone. Its other checks are listed
under `skipped` until you fix the errors under `validation`.

For a file this engine exported, the shared checks give the same results as
the same selected checks on its recipe, when `--clips` names the clips the recipe expects.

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
