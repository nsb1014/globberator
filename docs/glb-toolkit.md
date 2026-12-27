# Optional Blender toolkit and GLB review

These tools inspect, refine and export existing GLB or Blender scenes,
including imported assets without a Globberator recipe. For a new creature
made with Globberator, use the [Rust authoring guide](../rust/docs/start.md)
for base geometry, rig and motion, then [hand off](local-handoff.md) for
optional Blender detail or animation refinement.

Run these commands from the checkout with Python that has `bpy`. If
using a regular Blender install instead, replace `python3 blender_tools.py`
with `blender -b --python-exit-code 1 -P blender_tools.py --`.

## Inspect a delivered GLB

```sh
python3 blender_tools.py look creature.glb --ref reference.png --out scratch/look
python3 blender_tools.py look creature.glb --clip walk --frames 8 --views side --out scratch/walk
python3 blender_tools.py audit creature.glb --expect-clip idle --expect-clip walk \
  --expect-moving walk --strict --frame-step 1 --out scratch/audit.json
```

`look` also opens `.blend` and `.gltf`; `--clip walk@0.5` shows a single
pose. Use named views or semicolon-separated views that include yaw,pitch pairs
(for example, `'front;60,15'`). The default audit samples every second frame.
`--expect-clip` checks the exact inventory; `--expect-moving` names a clip
that must actually move the skin. `--strict` returns exit 4 for failed
delivery, binding, or playback checks after saving the report. The worst
stretch/compression ratios and suspect bones/frames are diagnostic, not an
automatic quality veto. Inspect those poses and the playback at the intended
viewing distance.

### Locate pinched and stretched surfaces

```sh
python3 blender_tools.py audit creature.glb --clip walk --frame-step 1 --surface-strain --out scratch/surface.json
```

Use `--surface-strain` on a GLB or saved Blender rig with stable vertex
ordering. The audit reuses the sampled poses and the rest triangulation of
each skinned mesh. It measures how much area each triangle retains and its
largest directional stretch, including directions between edges. A patch
can stretch even when its area stays constant.

Read `clips.walk.surface_strain` by mesh name. Each mesh reports measured
and skipped triangle counts (degenerate rest faces are skipped). Under
`peaks`, compression means less than half the rest area and stretch means
more than 1.7 times the rest length in some direction. These thresholds
are independent of the edge-ratio flags. Only patches of at least two
edge-connected triangles covering at least 0.01% of the measured rest
area qualify. Split vertices at seams can separate patches.

For each kind the report keeps the largest affected patch across sampled
frames, preferring a more extreme ratio on ties between frames. Inspect
its `frame` on the imported timeline. The `vertices` and `world_center`
locate the worst triangle inside the patch. The CLI also lists peak frames
in `surface_peaks`. These findings are diagnostic even with `--strict`.

## Export a refined scene

Start a refinement pass from the handed-off scene or an explicitly supplied
existing asset. Additional surface detail and local animation edits can use
ordinary Blender tools. For scripted edits of an existing scene, the Python
toolkit also offers clip baking and inspection helpers; see the module
docstrings for their API. When baking an edited clip, keep the scene’s playback
rate and pass it as `fps` so existing tracks retain their timing.

```sh
python3 blender_tools.py ship scratch/refined.blend --exact --out scratch/export
```

Ship expects one armature and named NLA tracks for clips. It writes only
armature-bound meshes to the GLB and warns about omitted unbound meshes,
untracked active actions, and animated control bones. The editable `.blend`
copy keeps the scene and opens at neutral, with the baked tracks and pose
constraints muted. Output names must not overwrite the source scene.

Add `--exact` for scenes imported from a GLB, for example with [`python3 blender_tools.py glb import`](glb-import.md). Ship then writes each clip's keys at their own times instead of resampling them on whole frames. It also writes custom properties as glTF extras, so an action's properties become its clip's metadata. It needs one strip per clip track, with the action named after the track, and no drivers on the armature. Actions that aren't on a clip track are left out.

## Regression test

`python3 tests/blender/toolkit_glb.py` uses Blender on PATH. It constructs an
original rig and checks two reimported moving clips, neutral Blend startup,
exact clip times, strict audit failure and contact-sheet rendering.
