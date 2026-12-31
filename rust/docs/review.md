# Review and deliver

## When it is finished

[Keep and deliver](keep.md). Build validity is not proof of quality or brief compliance.

## Look at it

For render with `--clip` and `--frames`, a one-shot includes its last pose (one frame shows the end). A loop omits the duplicate seam. Foreign GLBs without native loop metadata use loop sampling. Video playback is unchanged.

## Look at a GLB from another tool

`globberator render --glb MODEL.glb --views side,front,three_quarter --out look`. Foreign GLBs draw the selected scene's meshes together (`--lod 0`); native GLBs use actual detail levels. Render and video play named clips. This is a diffuse preview, not full rendering or import.

- Embedded PNG/JPEG texture color is multiplied by the base or diffuse factor and vertex RGB in linear space. Samplers repeat, mirror or clamp with nearest filtering only. JPEG is limited to 8192 pixels per axis and 4096² pixels for progressive JPEG. RGB8 and gray8 are supported, CMYK is not. No remote resources are fetched.
- Only TEXCOORD_0 is sampled. Texture transforms and unsupported image sources are omitted. Normal and red-channel occlusion maps require a base map. Normal maps require normals and tangents; missing normals give flat shading. Map scale and strength are ignored. Metallic/roughness, specular/gloss, emissive, alpha and double-sided settings are not interpreted. Legacy specular/gloss diffuse is supported.
- Triangle primitives, up to four weights, morphs and ordinary tracks are supported. Nonuniform-scale normals are approximate. Required unsupported extensions, including Draco/meshopt, or missing fallbacks are refused. Optional unsupported extensions are ignored.

The result names limitations for the selected scene; absence of a note is not proof of fidelity.

## Record versions

[Keep](keep.md) and [reference comparison](reference-compare.md).

## Look closer at one thing

| Symptom | Tool |
|---|---|
| Pinch or tear | [Inspect](inspect.md) |
| Joint range | [rom](rig-pose.md) |
| Foot or joint motion | [Audit](motion-audit.md) |
| Contact | [touch](touch.md) |
| Pose repair | [clear](clear.md) |
| Skin repair | [mend](mend.md) |
| Capabilities | motion plan |
| Selectable diagnostics | [check](check.md) or [GLB check](check-glb.md) |

`globberator find "feet slide"` searches actions. Failed gates mean invalid files or unmet declared requirements. Warnings are advisory and name a guide topic.

## Export

`globberator help build` describes game GLB with detail levels; `--no-anim` produces static output. [Keep](keep.md) saves exact output and video. [Blender](blender.md) gives an editable rig. For blurry markings on many separate surfaces, build, check or keep accept `--texture` and `--texture-padding`. For example, `--texture 4096 --texture-padding 4` gives more pixels per piece but may cause distant seam bleed. Larger maps cost more memory and baking time; more padding uses atlas space.

## Before you hand it over

[Delivery fields](keep.md#deliver).

## Compare exported detail levels

`globberator lod review model.glb --clip walk --times 0,0.25,0.5 --views side,front --out posed-look`. Pictures and `lod_review.json` use one orthographic camera per view, fitted to the union of selected detail levels and times. They measure actual skinned and morphed meshes. Red mask pixels are missing coverage, blue excess, gray shared. This is not a quality score.

Baseline is LOD0, not dense clay. `--reference DENSE.glb` uses its LOD0, aligned in the same units and pose. Posed comparisons require matching joint names, sampled transforms and known scales. Static unskinned comparison needs explicit co-registration, not automatic alignment.

`--levels` selects actual mesh-node indices. Multi-mesh GLBs need native detail-level metadata or sequential generated LOD names; otherwise combine the meshes or use a generated game/dense export. A sole mesh has index 0. `--targets` is known build provenance, never inferred. Vertex entries include splits; missing exported region labels mean unknown. Without a clip, samples are at rest; with a clip, default times are 0, ¼, ½ and ¾ of its duration. `--times` uses seconds.

Limits: eight detail levels, eight times, three views, 128–1200 pixels per axis, and sample and overall pixel-work limits. No rebuild, gate or surface-distance test. It cannot attribute loss to decimation, construction, weights or morphs.
