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

1. Write the clip's expectations JSON from its reference note (see below).
2. Key the rest pose and both extremes of each new joint. Render them from side and oblique views. Check bend direction, range and attachment before filling in the cycle. Mirror only after one side passes.
3. Fill in the cycle, then bake and export.

API (in `globberator`; scene rate is `baker.FPS`, 30):

- **Animator route:** subclass `animator.Animator` and override `track(name)` to return your channel values. For each frame, call `pose()`, then `write_pose(arm, animator)`, and append `baker.snapshot(arm)` to a list. Then `baker.save_clip(arm, CLIP, poses, loop=True)`.
- **Direct route:** add bones in edit mode, parented to the bone that carries the surface. Move the surface's weights from the carrier to the new bones with a smooth falloff. Key `rotation_quaternion` in each bone's local basis (`basis.inverted() @ rotation @ basis`, where `basis` comes from `pose_bone.bone.matrix_local`) into an action. Then `baker.save_clip(arm, CLIP, action=action, loop=True)`.
- `save_clip` sets linear keys (`interpolation="SMOOTH"` or `"KEEP"` to change that), the loop flag and the length (default: the keyed span). It also records root travel when you pass `root_travel=[[x, y, z, yaw_degrees], ...]` at `FPS`, and replaces any existing track with that name. To edit keys on existing clips, use `baker.action_curves(action, arm)`.
- Export with `export.export({"armature": arm, "skin": skin, "parts": parts}, PATH)`. The format comes from the extension (`.glb`, `.blend`).

The example scripts run on a pinned older runtime without `save_clip`, so they call the equivalent private helpers.

## Expectations and evaluation

1. Before authoring, write the clip's expectations JSON ([format](checks.md#expectations)) from its reference note. Use `witnesses` for what must move or stay put, `bend_chains` for the joints the reference shows bending, `impacts` for intended abrupt changes and `loop` or `static` as appropriate.
2. After every bake, and again after any change to the rig, weights or motion, run `pf audit DIR/CREATURE.glb --expect-clip CLIP --expectations clips.json --frame-step .5 --out audit.json`. Inside a bake script, `library_motion.check_baked(arm, durations, options)` runs the same checks before export.
3. Compare the results with the [default tolerances](checks.md#default-tolerances). Loosen a tolerance only when the reference shows the motion needs it, and record the reason in the action's note.
4. Watch each clip at normal speed against its note: phase order, contact order, joint direction, loop seam or end pose.

## Worked examples

| Example | Custom motion | Reference notes |
| --- | --- | --- |
| [Beagle](../examples/land/README.md) | Walk, bounding run, sniff, passive ears | [reference-notes.md](../examples/land/motion/reference-notes.md), [bound-reference.md](../examples/land/motion/bound-reference.md) |
| [Samara moth](../examples/flight/README.md) | Wingbeat with delayed tip flex | [references.md](../examples/flight/references.md) |
| [Vesper ray](../examples/swim/README.md) | Traveling pectoral wave | [README](../examples/swim/README.md) |
