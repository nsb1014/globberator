# Review and deliver

## When it is finished

[Keep and deliver](keep.md); build validity ≠ quality/brief compliance.

## Look at it

Render --clip --frames: one-shot includes last (one frame=end), loop omits seam; foreign without native loop metadata uses loop sampling. Video unchanged.

## Look at a GLB from another tool

`globberator render --glb MODEL.glb --views side,front,three_quarter --out look`. Foreign scene meshes together (--lod 0); native actual LODs. Named clips render/video. Diffuse preview, not full renderer/import.

PNG/JPEG embedded texture×base/diffuse factor×vertex RGB linear; repeat/mirror/clamp nearest only. JPEG ≤8192/axis, progressive ≤4096² pixels, RGB8/gray8 not CMYK; no remote. TEXCOORD_0 only, no texture transforms; unsupported image sources omitted. Normal/red occlusion maps need base, normal map needs normals+tangents, missing normals flat. Map scale/strength ignored. No metallic/roughness/specular/gloss/emissive/alpha/double-sided; legacy spec/gloss diffuse supported. Triangles, ≤4 weights, morphs, ordinary tracks; nonuniform-scale normals approximate. Required unsupported extension incl Draco/meshopt or missing fallback refused; optional ignored. Selected scene limitations reported, absence ≠ fidelity.

## Record versions

[Keep](keep.md), [reference comparison](reference-compare.md).

## Look closer at one thing

[Inspect](inspect.md) pinch/tear, [rom](rig-pose.md) range, [audit](motion-audit.md) foot/joint, [touch](touch.md) contact, [clear](clear.md) pose repair, [mend](mend.md) skin, motion plan capabilities, [check](check.md) selective diagnostics/[GLB](check-glb.md). `globberator find "feet slide"` searches actions. Failed gates invalid or unmet declared requirement; warnings advisory with guide topic.

## Export

`globberator help build`: game GLB+LODs, --no-anim static; [keep](keep.md) exact output and video; [blender](blender.md) editable rig. Blurry marking on many separate surfaces: --texture 4096 --texture-padding 4 (build/check/keep); more pixels/piece, possible distant seam bleed.

## Before you hand it over

[Delivery fields](keep.md#deliver).

## Compare exported detail levels

`globberator lod review model.glb --clip walk --times 0,0.25,0.5 --views side,front --out posed-look`. lod_review.json/pictures orthographic per-view camera fit union selected LODs/times; actual skin/morphs, mask red missing/blue excess/gray shared, not quality score.

Baseline LOD0 not dense; --reference DENSE.glb its LOD0, aligned same units/pose. Posed matching joint names/transforms, known scale matches; static unskinned explicit coregistration, no auto-alignment. --levels actual mesh-node indices; multi-mesh native LOD metadata or generated sequential LOD names only, otherwise combine or generate game/dense; sole mesh index0. --targets known provenance not inferred. Vertex entries include splits; absent exported region labels unknown. No clip rest; clip defaults fractions 0,¼,½,¾; --times seconds. Limits 8 levels/8 times/3 views/128–1200 px axis, sample/overall pixel work. No rebuild/gate/surface-distance; cannot attribute loss to decimation/construction/weights/morph.
