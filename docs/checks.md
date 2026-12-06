# Checks

Read when choosing a probe for an asset, writing expectations, judging a result against the default tolerances, or diagnosing a failed check.

Keep each report with the build: `scratch/` in a workspace, otherwise the build directory. Use the same clay, lighting and camera bounds (`pf review --framing-from PREVIOUS/review.json`) when comparing revisions.

## Probe by question

| Question | Probe | Inspect |
| --- | --- | --- |
| Does the static shape match the reference? | `pf review RECIPE --checks CHECKS.json --out DIR` ([review checks](#review-checks)). Add `--rear-join` for rear attachments. For registered masks or landmarks, call `asset_validation.compare_held_out(reference, candidate, require_review=False, require_incumbent=False)`, which scores silhouette IoU (≥ .85) and mean landmark error (≤ .05) and returns `passed` or `failed`. For cross-sections, use `asset_validation.measure_evaluated_sections`. | Span ratios, silhouette, ridges, gaps and spacing, by feature and view |
| Does a tip fit its socket? | `tip_fits` in the build report (socket-frame width, height and length; contact extent covers the lowest 0.2% of limb length). Set targets on the limb: `"tip_fit_ranges": {"length/limb length": [0.12, 0.19]}`. | Installed dimensions, automatic scale, out-of-range warnings. Metrics that need landmarks appear under `unmeasured`. |
| Are the weights sound? | `bind` in the build report. `pf audit RIG.blend --rig-checks RIG.json --out bind.json` for expected bones and controlled bends. | Unweighted vertices, missing chain influences, abrupt weight jumps, disconnected regions sharing a dominant bone. A rigid seam can explain a jump. |
| Does the skin hold together in motion? | `pf audit` strain episodes. For a GLB with a custom factor: `blender -b --python-exit-code 1 -P tests/blender/output_surface.py -- CREATURE.glb --clip walk --mesh Body --max-factor 2` | Worst frame and edge. At joins between separate pieces, check paired landmarks or overlap depth through the bend, from both sides. |
| Are supports planted? | `pf build … --contacts`, then `python3 tests/blender/export_contact.py -- DIR/CREATURE.glb` (needs rigid sole vertices). For soft pads or other actions, pass a `stance` manifest in the expectations. | Height, drift and lift for each foot, in travel-corrected world space |
| Do joints bend plausibly? | `bend_chains` in the expectations; `leg_pose` figures in the build report | Bend direction against the reference; body height separately |
| Does a non-locomotion action do its job? | `witnesses` with `min_travel` and `max_drift`; [`tests/blender/application_motion.py`](../tests/blender/application_motion.py) as a pattern | A measurable outcome: tip reaches the target, grip closes, wing unfolds. Then attachment and recovery. |
| Does the export preserve the motion? | `pf audit CREATURE.glb --expect-clip CLIP … --frame-step .5`. For surfaces: [`tests/blender/posture_exports.py`](../tests/blender/posture_exports.py) | Clip names, the `playback` status of each clip, source vs export surfaces at matched times |

Builds and library bakes already run the shared checks, and reimport the GLB in a fresh process to verify clip names and playback. Run `pf audit` yourself for a custom clip, a dense final pass, or after any manual export.

To adapt a fixture script, copy it into the build directory. Replace its mesh, bone and clip names, contact schedule and root-motion convention. Write down the expected range before measuring. Keep the worst frame so a reviewer can reproduce the result.

## Review checks

`pf review` builds the `final` scene, sets the neutral standing pose the renders use, runs these checks on it, renders the views and writes `review.json`, `anchors.json` and the PNGs. Its result line carries `checks`, `failures`, `open`, `answered`, `unmeasured` and sometimes `notice`. It exits 4 when anything blocks acceptance.

Failures block and cannot be answered. Warnings each have a stable `id` and block until you fix them or answer them.

| Check | Kind | Fires when | Default |
| --- | --- | --- | --- |
| `proportions` | failure | A span ratio in the reference view is off the reference image by more than the tolerance | 5% |
| `proportions` | failure | At least half the reference points (and at least two) sit within 2 px of the model's own anchors: they were copied, not measured | — |
| `warning:…` | warning | Any build or normalization warning. The ID is the text without numbers, so small value changes keep it. | — |
| `tip_fit:LIMB:METRIC` | warning | A fitted tip dimension is outside its part's range or the limb's `tip_fit_ranges` | — |
| `detached:SUBJECT` | warning | Islands of that part instance (its root `P_` bone), limb tip or bone are farther than the seating tolerance from the body | 0.005 × body length |
| `hidden:SUBJECT` | warning | Islands entirely inside another closed surface that join no visible piece of their own part, so they never show. A sealed root or base joined to a visible piece (a tooth root, a spine base) is not reported. | — |
| `below_ground:SUBJECT` | warning | Surface of a part instance, limb or bone reaches below the ground plane (z = 0, where the build stands the creature) in the neutral standing pose. The render floor hides it, so a long tusk or claw driven into the ground reads as a stub. | 0.005 × body length |
| `buried:SUBJECT` | warning | Less than 10% of a mounted part instance's or a limb tip's surface is visible, outside the body and other parts. A part with no visible island is reported `hidden` instead, so one part is never both. Limb segments are not measured: a root segment is meant to sit in the body. | 10% |
| `duplicate:UID+UID` | warning | Two instances of the same part or limb family on the same host sit within 0.02 `u`, 5° and 0.02 offset. Usually a repeated `attach`; edit the existing UID instead. | — |

Without a reference, `proportions` is `unmeasured` and raises the warning `no_reference`. Answer it only when no reference image exists; the answer is reported like any other.

`pf review … --accept` is refused while anything blocks:

- a failure or an open warning
- an answer whose ID matches no current warning (stale: remove it)
- a recipe, `work/src/` or checks file changed since the review

After acceptance, builds and bakes refuse the review once the recipe, `work/src/` or the checks file changes. The record stores the checks file's path relative to the review directory.

Accepted reviews keep each answer with its warning. Report every answered warning, with its reason, to the user with the deliverables. Past five answers the result line adds a `notice`: check with the user before delivering.

Write the checks file, in a workspace at `work/references/review-checks.json`:

```json
{
  "reference": {
    "view": "90,0",
    "points": {"snout": [212, 140], "tail_root": [610, 165], "withers": [455, 120], "fore_toe": [470, 402]},
    "anchors": {"snout": "spine_7.tail", "tail_root": "tail_0.head", "withers": "spine_5.head", "fore_toe": "silhouette.bottom"},
    "spans": [{"name": "body", "from": "snout", "to": "tail_root"},
              {"name": "height", "from": "withers", "to": "fore_toe", "axis": "y"}],
    "base": "body"
  },
  "answers": [{"id": "warning:limb-fore-cannot-reach-the-ground-short-by", "reason": "wading pose: forefeet stand in water"},
              {"id": "detached:P_whiskers", "reason": "whiskers float off the muzzle by design"}],
  "tolerances": {"proportion": {"spans": ["height"], "value": 0.08, "reason": "wide-angle photo stretches the legs"}}
}
```

- `points` are pixel positions in the reference image, which must be taken from `view` (a view name or `YAW,PITCH`). The review renders that view as `reference.png`; `--reference-view`, if also given, must match.
- `anchors` maps each point to a model feature: `BONE.head` or `BONE.tail` for any bone (`spine_N` rear to front, `LIMB_N` outward with `LIMB_m_N` for the mirror, `P_PART` for a part), or `silhouette.left`, `.right`, `.top` or `.bottom` for the posed mesh's extreme point in that view. Run a first review without the reference to get `anchors.json`, which lists every anchor's pixel position in each view. Never copy those positions into `points`.
- Each span is the distance between two points, or only its `x` or `y` part with `axis`. Ratios are taken to the `base` span, so image scale cancels. Mark hidden spans as estimates in the reason or leave them out.
- Each answer names warning IDs exactly, `"id": ID` or `"ids": [ID, …]` when one cause explains several (a mirrored pair, say), and gives a reason of at least 12 characters. Answer only what the reason is true for.
- Tolerance overrides need a reason and are capped: proportion 0.15, seating 0.02. A proportion override lists the spans it covers in `spans`; every other span keeps 5%. A listed span that is back within 5% fails the review until you remove it. Overrides are recorded with the review (`loosened`), in the build report and in the result lines; report each one to the user.
- To check the checks themselves, `python3 tests/review_sweep.py OUT_DIR` runs them over the stock rigs and every library part and writes a findings table for triage ([sweep](../research/review_sweep/README.md)).

## Expectations

Expectations configure the per-clip checks for any build, bake or audit. Pass them to `pf build --expectations`, `pf audit --expectations`, `pf animations bake --expectations`, or `library_motion.check_baked(arm, durations, options)`. Start from `asset_audit.clip_options(rig, durations)`, which sets `ground: 0` on grounded rigs, and add to it. `pf audit` applies the same defaults from a `.blend`'s rig; a GLB carries no rig, so it assumes `ground: 0` for every clip except air, swim and terrain clips. The report's `ground_source` says which.

- Coordinates are world space, in Blender units, with Z up.
- Frame windows use the evaluated strip's timeline.
- A bone witness follows the bone's tail. A mesh witness uses the vertex nearest `rest_position`.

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
    "impacts": [{"start": 10, "end": 11, "reason": "food contact"}],
    "bend_chains": [["trunk_base", "trunk_mid", "trunk_tip"]]
  },
  "still_pose": {"static": true, "ground": null}
}
```

| Key | Meaning |
| --- | --- |
| `ground`, `ground_tolerance` | World Z of the ground plane, or `null` for none. Default tolerance is 0.001 × mesh diagonal. The whole mesh is checked at every sample. |
| `terrain` | Path to a ground mesh, replacing the plane |
| `intentional_crossings` | Declared ground crossings |
| `loop` | Check the loop seam for continuity. Defaults to the action's `ACTION_LOOP` property. |
| `static` | Clip must not move. Movement is reported as `unexpected_motion`. |
| `witnesses` | `min_travel` proves a bone or surface moves. `max_drift` proves it stays put, relative to `carrier` if one is given. |
| `impacts` | Frame windows where an abrupt change is intended. Continuity hits inside them are expected. |
| `bend_chains` | Record each joint's angle change from rest, in chain order, plus the end joint's path |
| `stance` | Contact manifest `{frames, legs}`, in the format of the build report's `contact` entry. Measures planted-surface height and drift for a custom gait. |
| `self_intersections`, `intended_contacts` | Experimental same-shell triangle probe, and the folds it should ignore |

Rig checks (`pf audit RIG.blend --rig-checks RIG.json`) list the bones expected to deform, a threshold for weight jumps between neighbors, and diagnostic bends. Section origins, normals and directions are world space. The bend axis is in the bone's local frame.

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

## Default tolerances

These defaults come from the fixtures that verify the shipped animator ([research index](../research/README.md#motion-verification-index)). They apply to every delivered clip. Loosen one only when the reference shows the motion needs it, and record the reason. *L* is the fitted leg length.

Some checks have a looser automatic flag. A clip under that flag reports `pass` even when it misses the default here, so compare the measured numbers, not just the status.

| Check | Default | Automatic flag |
| --- | --- | --- |
| Planted surface drift (registered contact point, travel-corrected world space) | ≤ 0.025 *L* | `review` above 0.05 *L* (`contacts`, `export_contact.py`) |
| Planted surface height above ground | ≤ 0.025 *L* | above 0.05 *L* |
| Swing clearance for each foot | ≥ 0.025 *L* | `export_contact.py` fails at ≤ 0.025 *L* |
| Leg pose figures | Within the [leg pose limits](animation.md#leg-pose-limits) | `leg pose:` build warning |
| Skinned leg outline vs rest outline | ≤ 0.03 *L* | test suite |
| Edge strain (posed/rest length) | 0.35 to 2 | `pf audit` defaults |
| Ground penetration | ≤ 0.001 × mesh diagonal | `pf audit` default |
| Joint bend | Within the part's `bend_deg` or the limb's `bend_limits`, in the reference's direction | — |
| Socket tip forward and sole directions | Within 10° of target | phase E fit fixture |
| Limb or wing vs torso intersection | None outside the seated root, at any sample | — |
| Rigid attachment drift relative to carrier | ≤ 0.005 × body length | `max_drift` witness, if declared |
| Continuity | No hits outside declared `impacts` | `pf audit` |
| Reimported vs source surface at matched times | < 0.05 mm (5e-5 Blender units; reported as `maximum_m` by `posture_exports.py` and `max_pose_gap` by `pf audit`) | `posture_exports.py` |

## Playback

A probe on a clip that doesn't play measures nothing. Before trusting a result, check the clip's `playback` field in the audit:
- `moving`: the clip plays.
- `static bound`: an intentionally static clip is correctly bound.

If you expected motion and evaluation produced none, check the strip binding before reporting any downstream result.

## Diagnose and repeat

1. Inspect each strain episode and the frames around it. Hits are grouped by shared vertices at adjacent sample times, with stretch and compression kept separate. The peak has a rest position and an optional bone hint. Vertex IDs only apply to the measured artifact.
2. Find the first stage that reproduces the defect:

   | Defect | Stage to fix |
   | --- | --- |
   | Ridge visible at rest | Sculpt |
   | Collapse on an isolated bend | Joint placement or weights |
   | Failure only along the authored path | Motion authoring |
   | Sound source pose that changes on reimport | Bake or export |

3. Save the before report. Make one bounded correction, then rerun that stage and every stage after it, across all affected meshes and clips. Compare episodes by clip, check, time and rest position. Record which findings cleared, which remain and which are new, including any away from the edited region.
4. For final verification, run a default pass and a half-frame pass (`--frame-step .5`). Use `--clip` to restrict to one action. Inspect gait strain even when the stance checks pass.

## Regression fixtures

`python3 tests/blender/staged_audit.py` runs the moving, static, invalid-binding and grouped-failure fixtures. The commands that check how the shipped animator was validated are listed in the [research motion index](../research/README.md#motion-verification-index).
