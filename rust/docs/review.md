# Review and deliver

Visual review is separate from optional diagnostics; pass is not quality or brief compliance.

## When it is finished

`try` draws without checks; `keep` freezes; `kept RECIPE --deliver DIR` delivers that exact saved export without rebuilding. See [keep](keep.md).

## Look at it

`render --clip NAME --frames N`: one-shots include final pose (one frame = end); loops omit duplicate seam; foreign GLBs without explicit Globberator loop metadata use loop sampling. Video playback unchanged.

## Look at a GLB from another tool

`globberator render --glb MODEL.glb --views side,front,three_quarter --out look`. External GLB renders selected scene's meshes together (`--lod 0`); native uses actual LODs. Same render/video commands play named clips. Diffuse preview, not full engine material rendering/import.

- Embedded PNG/JPEG: sampled texture × base/diffuse factor × vertex RGB, linear space; UV sampler repeat/mirrored repeat/clamp, nearest only (no linear/mips). JPEG axis ≤8192, progressive ≤4096² pixels; RGB8/grayscale8, no CMYK. No remote fetch.
- TEXCOORD_0 only; transforms/unsupported image sources omitted. Normal/red occlusion maps require supported base; normal map needs normals+tangents, absent normals flat; map scale/strength ignored. No metallic/roughness, specular/gloss response, emissive, alpha/transparency or double-sided settings. Legacy spec/gloss diffuse texture+factor supported.
- Triangle primitives, ≤4 weights, morphs and ordinary animation tracks; nonuniform-scale normals approximate. Required unsupported extensions (incl Draco/meshopt) or missing conventional fallback refused with reason; optional unsupported extensions ignored.

Result notes limitations applicable to selected scene; no note ≠ engine fidelity. Compare difficult materials/deformation with target viewer.

## Record versions

| Operation | Command |
| --- | --- |
| Save | `globberator keep RECIPE --note TEXT` |
| Named diagnostic | `globberator keep RECIPE --check ground,overlap` |
| Restore/reject | `globberator kept RECIPE --id N --restore` or `--reject --note TEXT` |
| Reference review | `globberator keep RECIPE --references MANIFEST.json` each comparison; [reference-compare](reference-compare.md) |

## Look closer at one thing

| Tool | Example |
| --- | --- |
| [Inspect](inspect.md) | `globberator inspect RECIPE --clips a,b --out DIR` |
| Joint sweep | `globberator rom RECIPE --out DIR` |
| [Audit](motion-audit.md) | `globberator motion audit GLB --recipe RECIPE` |
| [Touch](touch.md) | `globberator motion touch GLB --lod all` |
| [Clear](clear.md) | `globberator motion clear RECIPE --clip NAME --out DIR` |
| [Mend](mend.md) | `globberator motion mend RECIPE --clip NAME --bone BONE --out DIR` |
| Motion capabilities | `globberator motion plan RECIPE` |
| [Check](check.md) | `globberator check RECIPE --only ground --clips walk`; `globberator check RECIPE --against DIR` |
| [GLB check](check-glb.md) | `globberator check --glb FILE` |

Failing gate = invalid export or unmet blocking requirement (declared contact/anatomy/deformation/required reference). Warnings advisory, may be intended; warning names guide topic.

## Export

| Output | Command |
| --- | --- |
| Game GLB + LODs | `globberator build RECIPE --out DIR` |
| Static | `globberator build RECIPE --no-anim --out DIR` |
| Kept GLB, contact sheet/video | `globberator keep RECIPE --wait`, then `kept RECIPE --deliver DIR` (ffmpeg for video; named checks explicit) |
| Editable Blender rig | [blender](blender.md) |

Blurry fine markings on many separate surfaces: `--texture 4096 --texture-padding 4` on build/recipe check/keep; more pixels per piece, possible distant seam bleed.

## Before you hand it over

Open the exact delivered file in a clean session; report unresolved/untested observations with delivery.

## Compare exported detail levels

```sh
globberator lod review model.glb --out lod-look
globberator lod review model.glb --clip walk --times 0,0.25,0.5 --views side,front --out posed-look
```

Pictures + `lod_review.json`: per-view ortho camera fitted to union of selected levels/times; actual exported meshes incl skin/morphs. Mask red missing projected coverage, blue excess, gray shared; pixel counts not quality score.

Baseline default LOD0, not dense clay. `--reference DENSE.glb` explicitly its LOD0, aligned in same units/pose. Posed comparisons require matching named skin joints and sample transforms; known scales match. Static unskinned relies on user co-registration, no auto-alignment. `--levels 0,2` actual GLB mesh-node indices (render convention). Multi-mesh must have native LOD metadata or generated sequential LOD names; arbitrary foreign objects refused (combine into mesh or use generated game/dense export). Sole mesh index 0, no inferred hierarchy. `--targets 14000,6000,2500` optional known provenance, not guessed. Vertex entries include splits; named-region counts only from exported labels, absent unknown not lost. No clip = rest; clip defaults 0,¼,½,¾ duration, `--times` seconds.

Limits: 8 levels, 8 times, 3 views, 128–1200 pixels/axis, sample/overall pixel-work limits. Optional visual diagnostic, no rebuild, fidelity gate or surface-distance test. Cannot distinguish decimation, construction, weights or morph transfer.
