# Find where a clip clips, pinches or tears

```sh
globberator inspect RECIPE.json --out review [--clips walk,run] [--top 4]
```

Look at `review/inspect.png`. Each row is one finding, worst first: the whole animal at
that moment, and a close-up. `inspect.json` has the clip, `peakTime` in seconds, the bone
and `at`, the place in recipe units. `--top` takes 1 to 12 rows.

| On the sheet | Means |
| --- | --- |
| Ring | The place, even when other skin hides it |
| Pink | Skin squeezed or stretched |
| Orange, then blue | Skin of one bone that goes into another, and where it would come out |
| Red | Skin below the floor |

These are places to look at, not proof of a fault. A fold under a tucked paw can be
right. Look at the frames before and after, then choose:

| You see | Try |
| --- | --- |
| Skin pinched or thinned round a joint | [`motion mend`](mend.md), or the [limb's shape](limb-shape.md) |
| Two parts that go into each other | [`motion touch`](touch.md) for how deep, then [`motion clear`](clear.md) |
| Skin that should give way | [Soft skin](soft.md) or a [pad](pads.md) |
| A tear along the edge of a limb | [Skin weights](rig-controls.md#refine-the-weights), or `motion deform --diagnose` in [motion audit](motion-audit.md#diagnose-one-fault-and-measure-one-edit) |
| "distant ray exit" | A local fold whose ray left the body far away. The bone named second may have nothing to do with it |

`inspect` draws the dense clay. To look at the file you will ship, run `check`, or add
`--glb GAME.glb` for a picture of how the body carries its weight in each clip. See
[body transfer](motion-audit.md#body-transfer-on-a-gait).

## What counts as a finding

- **Squeezed or stretched skin:** a patch of at least four triangles, below half its area
  at rest or stretched more than 1.7 times. It is a warning from 0.3 of the area or 2.5
  times the length. Every key is looked at.
- **Clipping:** at least three newly buried vertices with confirmed ray hits and
  median depth at least the smaller of one clay voxel or 1% of body height.
  Ordinary events group by unordered source-region pair (bone pair within one
  region); the deepest qualifying directed bone group supplies the representative
  depth when available. The ground threshold is still one voxel. Declared folds
  retain their own bone-specific limits. Clips are sampled 15 times a second,
  at least six samples per clip. Ordinary collision warnings are advisory:
  a single qualifying sample at 5% of height or deeper warns. Shallower
  events also warn when qualifying depths affect at least 10% of either
  participant's rest surface (bone area for same-region pairs), or 0.5% for
  distinct regions not joined by a mesh edge at rest. These area-based
  alternatives require at least 0.1 s and 10% of the clip in qualifying
  samples, not the span from first to last.
- **Skin that is one with the body at rest** is found by `check`, and joints bent as far as
  they go by [`rom`](rig-pose.md). Neither needs a clip.

The sheet shows up to `--top` findings across clips, prioritizing violated
declarations and then advisory findings. The clipping diagnostics retain all
qualifying events, not a fixed count per clip.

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

## What `check` measures in the file

| In the report | Says |
| --- | --- |
| `gates.behavior.clips` | For each clip: slipping feet, joints past their `bendLimits`, jumps where a loop repeats, a trunk that stays stiff |
| `detail.wholeMeshGround` | The deepest skin below the floor, at each detail level. It fails when three points are more than 3 mm under. A clip that is [off the ground](motion-controls.md#say-when-a-clip-is-on-the-ground) is skipped, and one that doesn't say gets a warning |
| `game.deformedContacts` | How far each foot's skin is from its marker at each detail level |
| `diagnostics.deformation`, `diagnostics.clipping` | The findings above, for the clips you built |

A loop fails when its ends differ by more than 0.1% of the creature's height or 0.1°. A
joint fails when it passes its limit by more than 0.1°.

Slipping is looked at twice. `gates.behavior.clips` warns when a foot that seems to be planted
drifts, in any clip. A clip that [says it is on the ground](motion-controls.md#say-when-a-clip-is-on-the-ground)
also fails if a foot it plants slides or sinks.

`detail.wholeMeshGround` measures all the skin at every detail level, on each key and halfway between
keys. A dip at any other moment is missed, so watch the clip too.
