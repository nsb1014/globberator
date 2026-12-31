# Audit an exported clip

These measure actual exported GLB motion and skin; see [inspect](inspect.md) for visual review.

## Feet, joints and the ground: `motion audit`

```sh
globberator motion audit GAME.glb [--recipe RECIPE] [--clips a,b] [--out FILE]
```

Both `check` and `motion audit` identify feet from the exported `groundSupports` metadata: generated leg roles and authored chains ending in a heel-to-toe patch, including central supports. A user socket on a hand or prop is not a foot. Older or external files can identify supports only from footfall events with usable timing or paired heel/toe markers; an unknown socket is not evidence of a planted foot. The report says when support motion is unmeasured, separately from the independent whole-mesh floor check. If a clip explicitly stands on the ground but no feet are marked, `clean` is null and `unmeasuredSupportClips` names it. In-place stride and speed are then unmeasured, not zero; actual root travel is still measured. For a custom foot, mark the terminal joint's [heel and toe contacts](skeleton.md#mark-a-foot). A legless body can still pass the whole-mesh floor check.

With the matching recipe, audit resolves chain names and hinge intent from
the exported bind and recipe skeleton without rebuilding the clay. Recipe
conflicts are still checked. The report names the dense fallback for a
recipe without a matching verified bind or with a skin-directed hold whose
dense target needs validation. If the supplied recipe asks for a hinge chain
that the export lacks, `clean` is null; `unmeasuredRecipeChains` names the clip,
chain, joint and missing joints. Any measured findings remain in the report.
A null result is incomplete, not a clearance.

The audit samples each clip at every key and at every key midpoint, plus the plant and release events. It reports findings with the clip, the chain and the interval in seconds:

| Kind | Meaning |
| --- | --- |
| `slip` | A planted contact drifts more than 2 % of body height during a stance window. Drift is measured in travel space: the in-place clips add speed × t, and root-motion clips use world space. Windows wrap the loop. |
| `doubledRoot` | On a root-motion clip, two or more planted supports travel with the root in its direction (cosine above 0.9) and at 0.6–1.4 times its distance. The ratios, the smallest cosine and the pelvis's motion relative to the root over the same window are reported. A single support that does this stays a `slip`, with the comparison under `hypothesis`. Every world-space slip reports its ratio and direction against the root under `againstRoot`. |
| `reversedAxis` | A bend joint bends past rest against its reference for longer than a sample. The peak and its interval are reported. |
| `jointLimit` | A bend exceeds the authored limit by more than 8°. |
| `keyPenetration` | The deformed LOD0 surface is below the ground at one or more keys. Each run of keys is one finding, with the deepest key, its depth and the dominant bone's chain. |
| `betweenKeyCrossing` | Both keys around an interval are clear, but the surface passes below the ground at its midpoint. The chain comes from the dominant bone. |
| `conflict` | With `--recipe`: the recipe's ambiguous op or track writes, even when the build refuses them. |

Each floor finding also lists `affectedChains`: the deepest sampled vertex and dominant bone of each affected chain, with depth and worst key (or midpoint time) and number of affected keys (or one midpoint sample). Without a recipe the row uses the known bone name; unknown ownership is null. This adds localization, not another finding or proof of continuous clearance.

`strides` reports each clip's measured travel per cycle in metres and in recipe units:

- for root-motion clips, the root translation;
- for in-place clips, the planted contact speed.

## Check deformation on every LOD: `motion deform`

```sh
globberator motion deform GAME.glb [--clips a,b] [--bones a,b] [--against BEFORE.glb] [--out FILE]
```

The command samples every key on every LOD. For each owning bone it measures the triangle area scale, √(A/A₀), and reports `p99Stretch`, `p01Compression`, the extremes, and the clip and time of the worst sample.

With `--against`, it adds `weightChange`:

- LOD vertices are matched by rest position, because simplification depends on the weights.
- It reports the changed vertices and the summed weight change per bone.

`corrections` lists what the engine can repair:

- weight paint and diffusion, twist distribution, and [corrective shapes](mend.md): supported;
- auxiliary bones: unsupported, with the reason.

Simplification depends on weights; a repair on LOD0 can worsen coarser LODs.

## Diagnose one fault and measure one edit

```sh
globberator motion deform GAME.glb --diagnose DIR [--recipe RECIPE] [--clips a,b] [--bones a,b] [--lod N]
globberator motion deform EDITED.glb --diagnose DIR2 --recipe EDITED.json --like DIR/diagnosis.json
```

`--diagnose` finds the clip, key and bone with the highest p99 stretch on its own triangles (LOD0 unless `--lod`). `DIR/diagnosis.json` reports:

- the clip, the worst sample time, the LOD, the bone and its chain;
- the interval: the keys around the worst one where the region's p95 stretch stays above half the peak's excess;
- the region: a rest-space sphere, with its triangle count and weight mix;
- the region's p95 stretch at the previous, worst and next keys.

It renders five crops with one camera on the region:

- the rest surface, with the region marked;
- the bone's weight overlay;
- the previous, worst and next baked poses, as stretch heat with the bone's path over the clip.

Three heuristic indicators distinguish likely causes:

- **weights**: the median change of the bone's weight across the region's edges, against the rest of the bone;
- **geometry**: the median rest triangle aspect in the region, against the whole LOD;
- **motion**: the bone's rotation from rest, its largest step between neighbouring keys, and any `reversedAxis` or `jointLimit` finding on its chain in the clip.

`likely` names the highest score, and `control` names what to edit. For weights, that is a starting `skin.paint` stroke. For a far bend with sound weights, it is [`motion mend`](mend.md). These are review heuristics, not a gate.

`--like` repeats an earlier diagnosis on another export with the same clip, keys, LOD, region and camera. It reports the before, after and change in the region's stretch, plus `maxTimeShift` when the rebuild moved the keys. To verify recovery, run it again after an undo.

## Body transfer on a gait

`globberator inspect RECIPE --glb GAME.glb --clips trot --out DIR` adds `body-N.png` for each clip:

- front and side views with the pelvis and chest paths, drift removed and magnified ×5;
- one timeline of the support intervals, with the paths' lateral, vertical and forward offsets in millimetres.

`playback.json` reports each path's range in metres and the minimum and maximum support count. How much the body sways, and how, is the author's choice.
