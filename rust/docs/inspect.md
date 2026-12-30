# Find where a clip clips, pinches or tears

```sh
globberator inspect RECIPE.json --out review [--clips walk,run] [--top 4]
```

Look at `review/inspect.png`. Each row is one finding, worst first: the whole animal at
that moment, and a close-up. `inspect.json` has the clip, `peakTime` in seconds, the bone
and `at`, the place in recipe units. `--top` takes 1 to 12 rows.

| On the sheet | Means |
| --- | --- |
| Ring | Selected measured location, even when foreground skin hides it |
| Pink | The measured squeezed or stretched skin patch |
| Orange / blue | The implicated parts, kept in whole-body context; a darker shade means dark skin on that part |
| Magenta dots | Captured buried vertices in the measured peak group, drawn see-through over the skin, not an intersection surface |
| Red dots | Captured vertices below the floor; the horizontal reference is recipe y=0 |

Missing drawing samples leave a ring without dots, not a failed inspect.
The close-up uses local visibility to show the implicated parts while preserving
intervening skin. A "not proof of a collision" title means a ray exited a
separate patch, not that the two parts intersect. The colors indicate measured
locations, not an extra collision test.

These are places to look at, not proof of a fault. A fold under a tucked paw can be
right. Look at the frames before and after, then choose:

| You see | Try |
| --- | --- |
| Skin pinched or thinned round a joint | [`motion mend`](mend.md), or the [limb's shape](limb-shape.md) |
| Two parts that go into each other | [`motion touch`](touch.md) for how deep, then [`motion clear`](clear.md) |
| Skin that should give way | [Soft skin](soft.md) or a [pad](pads.md) |
| A tear along the edge of a limb | [Skin weights](rig-controls.md#refine-the-weights), or `motion deform --diagnose` in [motion audit](motion-audit.md#diagnose-one-fault-and-measure-one-edit) |
| "not proof of a collision" (distant ray exit) | A local fold whose ray left the body far away. The bone named second may have nothing to do with it |

`inspect` currently draws the dense clay and uses its earlier ray sampler for ordinary clipping. It can disagree with the newer exported overlap check; use `check` and `motion touch` on its GLB to verify an actual collision. The same-file inspect migration is a separate change. To look at the file you will ship, run `check`, or add
`--glb GAME.glb` for a picture of how the body carries its weight in each clip. See
[body transfer](motion-audit.md#body-transfer-on-a-gait).

## What counts as a finding

- **Squeezed or stretched skin:** a patch of at least four triangles, below half its area
  at rest or stretched more than 1.7 times. It is a warning from 0.3 of the area or 2.5
  times the length. Every key is looked at.
- **Clipping:** at least three newly buried points with median depth at least
  the smaller of one voxel or 1% of body height. Below-floor findings still
  count from one voxel. Clips are sampled 15 times a second (at least six
  samples), plus the final pose of a nonlooping clip. The final pose is measured
  without counting an extra interval of persistence. A warning is advisory: one qualifying sample at 5% of height or
  deeper, or shallower clipping affecting enough rest surface (10%, or 0.5%
  for distinct regions with no shared mesh edge) in samples totaling at least
  0.1 s and 10% of the clip, or that same qualifying area in a one-shot's final
  pose (marked `atEnd`, with no extra duration). A [declared fold](#declare-intentional-deformations)
  keeps its own limits.
- **Skin that is one with the body at rest** is found by `check`, and joints bent as far as
  they go by [`rom`](rig-pose.md). Neither needs a clip.

The sheet shows up to `--top` findings across clips, prioritizing violated
declarations and then advisory findings. The coverage line counts the sampled
moments and the saved report has their times. No qualifying events yields a
rest-pose picture, not visual evidence of every sampled frame. It is not a
clearance of the rest, unmeasured intervals or exported LODs.

## Declare intentional deformations

To accept one finding, and be told if it gets worse, write a rule for it:

```json
"expectations": {"deformations": [
  {"clip": "tuck", "bone": "paw_L", "kind": "fold",
   "region": {"center": [0.1, 0.04, 0.2], "radius": 0.025}, "limit": 0.008}
]}
```

Copy the clip and bone names from the finding, and `center` from its `restAt` in
`inspect.json`. The report of a build has metres there, which don't fit.

| `kind` | `limit` |
| --- | --- |
| `compression` | Share of the area that may be lost, from 0 to below 1 |
| `stretch` | How many times its length the skin may reach, 1 or more |
| `fold` | How deep the fold may go, in **metres** |

- Within its limit the finding stays listed as `expected`. Past it, `check`, `keep` and
  `build --check` fail.
- A rule is checked even where the ordinary limits would find nothing. Where rules
  overlap, the lowest limit counts.
- A `fold` rule never excuses parts that really touch, or skin below the ground.
- `declaredDeformations.rules` lists each rule as passed, failed, or not tested.
  Compression and stretch need the stretch check; folds need overlap. A missing
  clip or sampler is not a pass, and leaves the declared-deformations gate null
  unless another tested rule fails. Passing means no matching violating event
  was found in the sampled poses, not proof of clearance between them or of
  qualifying geometry in every declared region. The sample count is for the
  whole clip. If a stricter (or earlier equal-limit) overlapping rule retains a
  peak that cannot settle the other region, the latter is not tested rather
  than passed. `evidenceEvent` points into the saved events array.

## What `check` measures in the file

The printed result lists behavior findings with their clip, joint or foot, and time,
plus coverage status. Open the saved JSON at `report` for the full joint, foot and
other motion measurements.

| In the report | Says |
| --- | --- |
| `gates.behavior.clips` | For each clip: slipping feet, joints past their `bendLimits`, jumps where a loop repeats, a trunk that stays stiff |
| `detail.wholeMeshGround` | The deepest skin below the floor, at each detail level. It fails when three points are more than 3 mm under. A clip that is [off the ground](motion-controls.md#say-when-a-clip-is-on-the-ground) is skipped, and one that doesn't say gets a warning |
| `game.deformedContacts` | Advisory lowest weighted-surface height and vertical marker gap for each foot at each detail level |
| `diagnostics.deformation`, `diagnostics.clipping` | Dense strain and [exported ordinary overlap](check.md), plus dense ground/declared-fold findings, for the clips you built |

A loop fails when its ends differ by more than 0.1% of the creature's height or 0.1°. A
joint fails when it passes its limit by more than 0.1°.

Slipping is looked at twice. `gates.behavior.clips` warns when a foot that seems to be planted
drifts, in any clip. A clip that [says it is on the ground](motion-controls.md#say-when-a-clip-is-on-the-ground)
also fails if a foot it plants slides or sinks.

`detail.wholeMeshGround` measures all the skin at every detail level, on each key and halfway between
keys. A dip at any other moment is missed, so watch the clip too.

`game.deformedContacts` measures sampled heights on the LOD skin, not horizontal slip.
For an anatomical tip built directly on its terminal bone, `source: "terminalHostProxy"`
means the sample can include ankle skin; it is not a separately fitted sole.
The authored heel, sole and toe remain unchanged. Dedicated tips use their existing
tip subtree. `denseVertices` counts candidates before simplification with the
same >50% dominant-weight rule as `vertices` after simplification.
If fewer than three remain, the nonblocking `unavailable` row says whether
coverage was insufficient already on the dense skin or only after LOD simplification.
With no grounded samples the row is `notApplicable`, not a warning. The printed
result counts those rows under `deformedContactsNotApplicable`; the report keeps each
foot and detail-level row.
The LOD contact report does not apply to dense-only exports or foreign GLB checks
without a recipe. None of these advisory states changes the marker or whole-mesh
ground gates.
