# Globberator

Build rigged, neutral-clay creatures in Blender from a reference, and export GLB and `.blend` files.

## Goal

Make the best model and animation you can of the animal in the reference: it should look like that animal and move the way that animal really moves. Judge your work by comparing renders and clips with the reference, not by whether a command passes. Report to the user what still differs, what you inferred, and what you could not do.

## Toolkit

Write your own bpy script and sculpt, rig and animate the creature directly. `globberator/toolkit.py` gives you tested pieces for that; its docstrings document every function.

- Run Blender's Python: `python3 script.py` when `python3 -c "import bpy"` succeeds, otherwise `blender -b --python-exit-code 1 -P script.py --`. Start the script with `sys.path.insert(0, "/path/to/checkout")` and `from globberator import toolkit as tk`. Blender coordinates: metres, +Z up, the creature faces -Y, its left is +X, the ground is z = 0.
- Shape: `tk.loft` (a body through cross-sections), `tk.tube`, `tk.ellipsoid`, `tk.mirror_x`, then `tk.fuse` voxel-remeshes overlapping shapes into one continuous skin. `tk.clay` sets the neutral material.
- Rig: `tk.armature({bone: (head, tail, parent)})`, `tk.bind(skin, arm)` (bone-heat weights, smoothed, limited and normalised; `method="distance"` and `rigid={bone: test}` when heat weights misbehave; `confine={bone: radius}` for limb bones that start inside the body and drag body skin), `tk.bind_rigid` for separate hard pieces such as tusks or claws.
- Motion: `tk.clip(arm, name, seconds, frame_pose)` calls your `frame_pose(t, arm)` for each frame and stores the solved pose as a named clip. Pose with `tk.clear_pose` and `tk.pose` (`"rot"` in bone space, `"offset"`/`"at"` in world space), and plant feet with `tk.ik` targets (`foot=` keeps the sole flat). `tk.step(t, phase)` gives a foot target's offset for a seamless in-place walk or run. Move the creature with deform bones; motion on non-deform bones is not exported.
- Look: `pf look FILE.blend|FILE.glb --ref REFERENCE --out DIR` renders clay views beside the reference; `--clip NAME@SECONDS` poses a clip, and `--clip NAME --frames 8` renders a contact sheet. (`tk.look` does the same inside a script.)
- Ship: `pf ship SCENE.blend --out DIR` writes the GLB and `.blend` with every clip and warns about unbound meshes and lost motion. (`tk.ship` inside a script.)
- Check: `pf audit FILE.glb --out audit.json` reimports the GLB and measures playback, ground penetration and skin strain per clip (every second frame by default; `--frame-step 1` for a final pass); its result line summarises the worst stretched or compressed spots by bone and frame.
- `pf` means `python3 pf.py` (or the `blender -b` form above) run from the checkout; `pf CMD --help` documents every flag. Every command ends with one line `GLOBBERATOR_RESULT {json}`.

## Resources

- `examples/`: complete builds (a real dog from photos, an invented moth and ray). Read them for technique: how they measured references, authored geometry and skin weights, and scripted motion from observations. They were written for an older framework revision, so borrow ideas and code rather than running them.
- `globberator/parts/` and `library/references/`: procedural generators for many anatomical parts (`pf search TERMS`, `pf describe --part ID`). Read or copy a generator's code into your own script when it helps; never edit the library's files.
- `animation_library/`: pose sheets for many body plans and actions (`animation_library/sheets/`, indexed in `manifest.json`). Use them as motion references.
