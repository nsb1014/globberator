---
name: globberator-review-fix
description: Diagnose and verify a visual, attachment, deformation, motion or delivery fault in a Globberator 3D creature or GLB.
---

# Review and repair

The brief defines the desired result. At normal speed and at the furthest bend, each limb still looks attached in the way intended. Stills, matching endpoints and checks are not proof of natural motion or clearance throughout a clip.

| What looks wrong | What can show it |
| --- | --- |
| Shape, joins, palette, missing LOD detail | Reference views, `render`, `lod review` on actual export; shading and masks disclose different changes. Coarse `try` can lose small forms; fine previews cost more and still omit baked color. |
| A limb looks detached or cuts into its host | `mount review` shows the rest seat (separate shell depth/area; fused seam only); `rig pose` probes bends; `motion touch` measures named exported pairs and witnesses; `check --only pieces` measures declared or implied connections. Weld, overlap and clearance have distinct meanings. |
| Suspected part overlap | `inspect` draws witnesses; `motion touch --list` names parts, named pairs sample more deeply, broad scans cost more and can include estimates. Measurements are sampled, not continuous. |
| Feet sink/slide or wrong bend | `motion audit` with recipe, joint/foot views, `rig pose` or `rom` for limits. Audit is not a part clipping test. |
| Skin pinch/tear or flattened joint | `motion deform --diagnose`, weights, pivot and rest geometry; `--like` repeats the measured region. |
| Timing or loose ends | Intermediate poses, normal-speed playback, `try --paths` trajectories and `--clock` for timing comparisons. Paths are bone-carried points, not skin. |
| External GLB | Render/play at real speed, optional `check --glb`; diffuse preview omits some materials. The target viewer can expose different material/deformation issues. |

Rest anatomy, joint placement, clip timing and skin deformation may need different edits. `clear` repairs bounded joint motion, not path planning; soft/pads model compression; mend corrects local skin (form restores flattened form). A lower optimization error can reduce important movement. Intended folds or touch can be right; never declare false intent to hide a fault. A repair should retain the intended silhouette and motion; compare relevant views/measurements and their regressions.

No editing checks by default; named diagnostics answer particular questions (see `guide check`). Uncertain, unmeasured and skipped are not clearance. If the task is to refine an existing asset, preserve the source and unrelated settings: kept `version.json.options` and `delivery.json.options` record original build settings such as voxel, LODs and texture padding. Additional checks on identical saved hash reuse the export; edits produce a new version. `kept RECIPE --deliver DIR` copies the reviewed artifact without rebuilding. The delivered GLB should retain the requested parts, clip names and reviewed playback. Report evidence, unresolved findings, failures and untested items; only the user can override. See `guide review`, `guide keep`, `guide check` and the symptom-specific guides.
