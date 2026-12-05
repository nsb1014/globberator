# Custom motion

Read before authoring or revising any action that is not a native clip or a `ready` library study.

## Source references

Collect references for every custom action before you author it. Use them to set joint direction, range, contact order and timing, at rest, under load and during recovery.

Search in this order. Stop once the sources cover every phase of the action.

1. Footage, animation or pose sheets the user supplied, and local files in `work/references/`.
2. Footage of the target species doing the action.
3. For invented or unfilmed anatomy, an analogue animal with the same joint layout and load path. Record which mechanics carry over and which you inferred.
4. Library studies: run `pf animations list RIG`. A `reference_only` study gives poses. A `ready` study also has a playable binding. Use a study only when its anatomy and mechanics match. An action name match alone is not enough.

Extract what the source supports:

- phase order: contact, load, release, swing and recovery
- contact order and stance fraction for each support
- bend direction and approximate range at each major joint
- timing, only from a source with a known frame rate. Display rates and stills do not establish timing.
- body height and root path, including travel direction and the ground convention

If footage is unreachable or the search finds nothing, record what you tried. Then continue with library studies, stills and stated assumptions. Mark timing as unverified.

Save one note per action with the build (`work/references/motion/ACTION.md` in a workspace, which keeps note edits from making the review stale):

```markdown
# ACTION
Sources: URL or path · library ID · time range · view · fps if known
Phases: one line per visible phase, with its frame or time range
Expectations: contact order, stance fraction, joint directions and ranges, root travel, loop or one-shot
Inferred: what no source showed
Unknowns: what remains unverified
```

[`examples/land/motion/reference-notes.md`](../examples/land/motion/reference-notes.md) is a complete worked example.

Licensing: you may watch and measure any source you are allowed to view. Commit only your own measurements and descriptions. Never commit third-party frames, traced outlines or quoted text.

## Choose a route

| Need | Route | Worked example |
| --- | --- | --- |
| Clip exists natively or as a `ready` study | Not custom. Use `pf build` or `pf animations bake`. | — |
| Change channels the procedural animator already drives (head pitch, gait timing, body roll) | Subclass `Animator`, pose each frame, record and keyframe | Beagle sniff in [`finalize.py`](../examples/land/motion/finalize.py), gaits in [`relaxed_walk.py`](../examples/land/motion/relaxed_walk.py) and [`bounding_run.py`](../examples/land/motion/bounding_run.py) |
| Motion on surfaces the rig doesn't articulate (fin flex, sail tips, ears) | Add control bones and weights, keyframe them directly | Ray in [`swim.py`](../examples/swim/swim.py), moth in [`animate.py`](../examples/flight/animate.py), ears in [`floppy_ears.py`](../examples/land/motion/floppy_ears.py) |
| New sculpt, part or reusable driver code | Private runtime (below), then one of the routes above | Moth wing in [`wing.py`](../examples/flight/wing.py) |

Keep the baseline clips when adding custom ones.

## Set up

1. Accept a review of the recipe, then build the rig: `pf build RECIPE --review REVIEW_DIR/review.json --formats glb,blend --out DIR`. Use `--no-anim` when every clip is custom.
2. Run authoring scripts with the runtime that built the rig: `blender -b --python-exit-code 1 -P SCRIPT.py -- ARGS`. Open the rig with `bpy.ops.wm.open_mainfile`, or rebuild it with `builder.build(recipe)` after `review.require(recipe, record)`.
3. For new sculpts or driver code, create a private runtime outside the checkout and use it for every later step (review, bake, export, audit):

   ```sh
   mkdir -p "$BUILD_RUNTIME"
   git archive HEAD | tar -x -C "$BUILD_RUNTIME"
   git rev-parse HEAD > "$BUILD_RUNTIME/framework-revision.txt"
   ```

   Register a new part ID in the private `globberator/catalog.py` before `BY_ID` is built, and a new socket in the private `globberator/data/sockets.json`. Check it with `pf describe --part ID` from that runtime. In a workspace, `pf project save` archives a modified runtime with the export. For a standalone build, keep the command and the source or patch with the export.

## Author

Work one clip at a time:

1. Write the clip's expectations JSON (below) from its reference note.
2. Key the rest pose and both extremes of each new joint. Render them from side and oblique views. Check bend direction, range and attachment before filling in the cycle. Mirror only after one side passes.
3. Fill in the cycle, then bake and export.

API conventions the examples follow:

- Scene rate is `baker.FPS` (30).
- **Animator route:** subclass `globberator.animator.Animator` and override `track(name)` to return your channel values. Each frame, call `pose()`, then `write_pose(arm, animator)`, and append `baker._snapshot(arm)` to a list. Turn the list into an action with `baker._keyframe(arm, CLIP, poses)`.
- **Direct route:** add bones in edit mode, parented to the bone that carries the surface. Move the surface's weights from the carrier to the new bones with a smooth falloff. Key `rotation_quaternion` in each bone's local basis: `basis.inverted() @ rotation @ basis`, where `basis` comes from `pose_bone.bone.matrix_local`.
- Set key interpolation to `LINEAR`, using `baker._action_curves(action, getattr(arm.animation_data, "action_slot", None))`. That works for both the Blender 4 and Blender 5 action layouts.
- Set `action[file_format.ACTION_LOOP]` (bool) and `action[file_format.ACTION_LENGTH]` (seconds). For in-place travel, also set `action[file_format.ACTION_ROOT_TRAVEL]` (JSON).
- Give each clip its own NLA track named after the clip: `baker._add_track(arm, CLIP, action)`. Clear the active action afterwards.
- Export with `export.export({"armature": arm, "skin": skin, "parts": parts}, PATH)`. The format comes from the extension (`.glb`, `.blend`).

## Expectations

Expectations configure the checks for each clip. Pass them to `pf build --expectations`, `pf audit --expectations`, `pf animations bake --expectations`, or `library_motion.check_baked(arm, durations, options)`. Start from `asset_audit.clip_options(rig, durations)`, which sets `ground: 0` on grounded rigs, and add to it.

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

## Evaluate

Run after every bake. Run again after any change to the rig, weights or motion.

```sh
pf audit DIR/CREATURE.glb --expect-clip CLIP --expectations clips.json --frame-step .5 --out audit.json
```

Repeat `--expect-clip` once for each delivered clip. Inside a bake script, `library_motion.check_baked(arm, durations, options)` runs the same checks before export.

Default tolerances come from the shipped animator's verification ([phase F](../research/phase_f/README.md), [phase E](../research/phase_e/README.md)). Loosen one only when the reference shows the motion needs it, and record the reason in the action's note. *L* is the fitted leg length.

| Check | Default |
| --- | --- |
| Planted surface drift (registered contact point, travel-corrected world space) | ≤ 0.025 *L* |
| Planted surface height above ground | ≤ 0.025 *L* |
| Swing clearance for each foot | ≥ 0.025 *L* |
| Foot splay out or in beyond rest offset | ≤ 0.25 *L* |
| Foot distance to midline; left-right foot gap | ≥ 0.5 × rest |
| Sideways sway of knee, hock or foot (straight gaits) | ≤ 0.12 *L* |
| Skinned leg outline vs rest outline | ≤ 0.03 *L* |
| Edge strain (posed/rest length) | 0.35 to 2 |
| Ground penetration | ≤ 0.001 × mesh diagonal |
| Joint bend | Within the part's `bend_deg` or the limb's `bend_limits`, in the reference's direction |
| Socket tip forward and sole directions | Within 10° of target |
| Limb or wing vs torso intersection | None outside the seated root, at any sample |
| Rigid attachment drift relative to carrier | ≤ 0.005 × body length |
| Continuity | No hits outside declared `impacts` |
| Reimported vs source surface at matched times | ≤ 0.01 mm |

Then open the exact GLB in a clean scene. Confirm the clip names match the expected list, and watch each clip at normal speed against its reference: phase order, contact order, joint direction, and the loop seam or end pose.

## Worked examples

| Example | Custom motion | Reference notes |
| --- | --- | --- |
| [Beagle](../examples/land/README.md) | Walk, bounding run, sniff, passive ears | [reference-notes.md](../examples/land/motion/reference-notes.md), [bound-reference.md](../examples/land/motion/bound-reference.md) |
| [Samara moth](../examples/flight/README.md) | Wingbeat with delayed tip flex | [references.md](../examples/flight/references.md) |
| [Vesper ray](../examples/swim/README.md) | Traveling pectoral wave | [README](../examples/swim/README.md) |
