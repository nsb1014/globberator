# Asset review checkpoints

Keep each run with the build. Save the recipe, local source revision, research notes, settings, measured artifact, report and inspection images together. Use the same neutral clay, lighting and camera bounds when comparing revisions.

| Output or change | Inputs and probe | Evidence to keep |
| --- | --- | --- |
| Static mesh, changed join or profile | Run `pf review RECIPE --reference-view YAW,PITCH --out DIR`. Add `--rear-join` for a rear attachment. Reuse camera bounds with `--framing-from PREVIOUS/review.json`. Inspect the matched and complementary views directly. | Record visible ridges, gaps, spacing and proportions by feature and view. Use registered reference masks or landmarks with `asset_validation.compare_held_out` and measured sections with `measure_evaluated_sections` when available. Keep the images and accepted review record. |
| New or revised action | Before authoring or baking, search supplied and local motion first, then footage of the species and behavior. For invented anatomy, record which mechanics carry over from the chosen analogue. | Save one note per action with source URL or local path, library ID where applicable, time range, view, playback speed, visible phases, expectations and unknowns. Include the ground and root-motion convention. |
| Tip or socket fit | Inspect `tip_fits` in the build report. The socket-frame dimensions are width, height and length. Contact extent spans the lowest 0.2% of limb length in the fitted recipe frame. Set measured installation targets on the recipe limb, e.g. `"tip_fit_ranges": {"length/limb length": [0.12, 0.19]}`. | Keep the installed dimensions, automatic scale, socket diameter ratio, contact span and out-of-range warnings. Choose bounds from the actual target. Part-card metrics requiring anatomical landmarks appear under `unmeasured`. |
| Weights, pinching or detached attachment | Inspect `bind` for unweighted vertices, missing expected chain influences, abrupt neighboring weights and disconnected regions with a common dominant bone. Use `pf audit RIG.blend --rig-checks RIG.json --out bind.json` for part-specific tolerances and isolated joint bends. | Keep mesh-local witnesses, section planes and neutral/bent areas and thicknesses. A rigid seam or paired anatomical part can explain a weight discontinuity. Recheck the same bend in both construction modes when applicable. |
| Animated rig, including build-local actions | Normal builds and library bakes run shared checks. Build-local drivers can call `library_motion.check_baked(arm, durations, options)` on a Globberator rig. For arbitrary NLA rigs call `deformation.inspect_clips(arm, tracks, expectations=options)`. | Retain every selected clip, evaluated frames, tolerances, contact status, ground, continuity, shell and strain findings. Native stance checks measure the procedural target. Use evaluated surface witnesses and a stance window for the delivered support. |
| Delivered GLB | The build reimports the actual file in a fresh process, checks clip names and verifies isolated strip playback. Re-run with `pf audit CREATURE.glb --expect-clip walk --expect-clip idle --frame-step .5 --expectations clips.json --out final.json`. Repeat `--expect-clip` for the complete delivery list. | Keep SHA-256, sample times, playback status, bone and surface comparisons. At flagged edges and distributed control vertices, source/export comparisons use nearest rest positions and report correspondence error. Inspect ambiguous matches around seams. |

## Motion evidence examples

- For a Belgian horse walk, Muybridge's plate 563 covers a lateral walking sequence. The animation displays nine photographs over 1.8 seconds. Use their order to check hoof support, release, forward swing and recovery. The display time alone cannot establish the live animal's cadence. [Plate 563 animated sequence](https://commons.wikimedia.org/wiki/File:Muybridge_horse_walking_animated.gif)
- For an invented four-hoofed pack animal, the same sequence can support the leg phases if its limb joints and load path match. Record the assumed effect of any extra body mass. Run `pf animations list RIG.blend`. The local `hoofed_quadruped.walk` sheet gives eight reference phases over its authored 1.42-second cycle. Check staggered contacts and support stability. A six-legged walk uses a different support sequence and cannot establish this creature's stance schedule. [Hoofed walk sheet](../animation_library/sheets/hoofed_quadruped/walk.png)
- When footage is inaccessible, record the attempted source and use the compatible sheet offline. A `reference_only` result can guide pose authoring. A `ready` result also has a playable binding. A still of a bent trunk supports curl direction and visible segment shape. Leave timing unverified until a timed source is available. Run strain, continuity and ground probes in every case where their inputs apply.

## Build-local inputs

Pass clip expectations to `pf build --expectations clips.json` or `pf audit --expectations clips.json`. Names below illustrate the format. Substitute the asset's mesh and bone names. World coordinates use Blender units and Z up. Witness frame windows use the evaluated strip's timeline. A bone witness follows its tail. A mesh witness uses the vertex nearest the supplied world rest position.

```json
{
  "feeding": {
    "ground": 0,
    "ground_tolerance": 0.002,
    "loop": false,
    "witnesses": [
      {"bone": "trunk_tip", "start": 1, "end": 18, "min_travel": 0.1},
      {"mesh": "hide", "rest_position": [0.2, -0.4, 0.8], "carrier": "head", "max_drift": 0.005},
      {"bone": "foot", "start": 4, "end": 12, "max_drift": 0.01}
    ],
    "impacts": [{"start": 10, "end": 11, "reason": "food contact"}]
  },
  "still_pose": {"static": true, "ground": null}
}
```

For a trunk action, add `"bend_chains": [["trunk_base", "trunk_mid", "trunk_tip"]]` to record angular changes relative to rest, in chain order, and the final joint path. Use separate witnesses for lift, curl and release. Track successive trunk joints through those intervals and inspect the recorded paths against the reference. A carrier-relative witness tests attachment stability through rotation. For a gait with in-place root travel, use the contact manifest and the [exported sole probe](../tests/blender/export_contact.py) to recover world motion. For a terrain clip supply `"terrain": "/path/to/terrain.glb"`. Record intentional crossings under `intentional_crossings`. Ground checks cover the entire surface at every sampled time. Durations span the first and last observed hits.

The optional `self_intersections` boolean enables an experimental triangle-pair probe within each connected shell. It excludes adjacent triangles sharing a vertex and records rest intersections separately. Use `intended_contacts` to describe permitted folds, then inspect candidate pairs at the reported frames.

A rig-check file can specify an expected deform chain, a neighboring weight jump threshold, and one or more diagnostic poses. Section origins, normals and in-plane directions are in world space. The bend axis is local to the bone.

```json
{
  "expected_bones": ["trunk_mid", "trunk_tip"],
  "weight_jump": 0.6,
  "bends": [{
    "bone": "trunk_mid", "axis": [1, 0, 0], "degrees": 25,
    "sections": {"mid": {"origin": [0, -0.6, 0.7], "normal": [0, 1, 0], "direction": [1, 0, 0]}}
  }]
}
```

## Diagnose and repeat

1. Inspect each distinct strain episode and its surrounding frames. Hits are grouped by shared mesh vertices at adjacent sample times, separately for stretch and compression. The peak has a rest position and an optional bone hint. Vertex, edge and triangle IDs apply to the measured artifact.
2. Locate the first stage that reproduces the defect. A ridge at rest leads back to the sculpt. A collapse on an isolated bend leads to joint placement or weights. A failure confined to the authored trajectory leads to motion authoring. A sound source pose that changes on reimport leads to bake or export.
3. Save the before report. After a bounded correction, rerun the affected stage and all dependent stages over every affected mesh and clip. Compare each episode by clip, check, time and rest position across revisions. Record cleared, remaining and new findings, including those away from the edited region. Regenerate neutral evidence after changing private geometry or rig code.
4. For the elephant audit, first match the original file hashes and hide mesh in the [build record](asset-review-plan.md). Run both nine-frame and half-frame passes. Use `--min-ratio .5 --max-ratio 2` for factor-of-two results and match the original minimum edge cutoff. Use `--clip` to restrict sampling to a particular action. Retain sample count, raw crossings, grouped episodes, report size and elapsed time. Inspect gait strain even when stance checks pass.

## Sampling calibration

These runs used the preview quadruped and humanoid from `tests.rigs`, normal GLB export, Blender 4.3.2, 30 fps, world ground Z = 0, and the default edge thresholds. Times include loading, binding and measuring the exported walk on a two-thread Blender process. Other jobs shared the machine. Bytes measure the clip metrics serialized with Python's default `json.dumps`.

| Exported walk | Sampled frames | Seconds | Report bytes | Distinct compressed edges | Minimum posed/rest length |
| --- | ---: | ---: | ---: | ---: | ---: |
| Quadruped, coarse | 9 | 6.56 | 58,414 | 14 | 0.1863 |
| Quadruped, half frame | 53 | 11.29 | 308,070 | 22 | 0.0355 |
| Humanoid, coarse | 9 | 13.26 | 46,389 | 10 | 0.2155 |
| Humanoid, half frame | 55 | 22.43 | 260,806 | 10 | 0.2155 |

The quadruped's dense pass found eight additional compressed edges. Both passes found twelve stretched edges. The humanoid's counts and minimum matched. Review added probes as findings while calibrating thresholds on more creatures.
