---
name: globberator-review-fix
description: Inspect geometry, materials, motion, deformation, contact, file integrity or LODs; compare an asset or edit visually. Use when inspecting visible issues such as legs clipping the body, sinking or sliding feet, distorted joints, or playback or LOD faults.
---

# Review and fix

Selected visual views, measurements and exact artifact identity.

- **Views and time.** `globberator help render` describes stills for a recipe or GLB. Clip, frames and views select ordinary samples; no clip shows rest. `globberator help video` records playback at native clip speed.
- **Overlay views.** The `--show stretch|overlap|floor|pieces` option on `try` and `render` colors the selected measurement. With a clip, absence of time selects the worst sampled moment; explicit time fixes the pose. Measurements are tied to the chosen source and detail level.
- **Selected evidence.** `globberator motion touch FILE.glb --recipe RECIPE --between A,B --clips NAME --out DIR` measures a named pair and can draw a local witness; detail level selects geometry; `globberator motion touch FILE.glb --list` lists available names. `globberator motion audit FILE.glb --recipe RECIPE --clips NAME` reports motion and contact data. `globberator lod review FILE.glb --out DIR` compares exported detail levels. None covers every visible property.
- **Edit preview.** `globberator help apply` defines edit operations; `globberator try RECIPE --clip NAME --views VIEWS` previews a recipe. `globberator keep RECIPE` saves an exact export. `globberator validate --glb FILE.glb` inspects file integrity separately from rendering support.
- **Distinctions.** Shared geometry at rest is connectivity, not bone weighting. A moving overlap can result from shape, joints or motion paths. Unmeasured geometry and sampled moments do not establish continuous clearance. Comparisons of numbers require the same property, units, view and sample scope.
