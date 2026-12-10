"""Rust -> Blender handoff: rig check, untouched round trip, edit isolation and refusals.

Run from the checkout: python3 tests/blender/rust_handoff.py   (bpy, NumPy)
  or: blender -b --python-exit-code 1 -P tests/blender/rust_handoff.py
Add `-- --delivery DIR` to also hand off a real `pf rust finish` delivery (it
needs the Rust binary recorded in the delivery).

Uses the committed fixture in tests/fixtures/rust/. Run it on the oldest Blender
the add-on supports (4.2) and on the current release.
"""
import json
from pathlib import Path
import sys
import tempfile

import bpy

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "tests/fixtures/rust"
sys.path.insert(0, str(ROOT))

from globberator import glb_compare, rust_handoff, toolkit  # noqa: E402

failures = []


def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""))
    if not ok:
        failures.append(name)


def fcurves(action):
    """F-curves of an action in Blender 4.2 (legacy) and 4.4+ (layered) alike."""
    if hasattr(action, "layers") and len(getattr(action, "layers", ())):
        return [fc for layer in action.layers for strip in layer.strips for bag in strip.channelbags for fc in bag.fcurves]
    return list(action.fcurves)


def refused(fn, words):
    try:
        fn()
    except ValueError as e:
        return words in str(e)
    return False


def main(tmp):
    dense, game = FIXTURE / "beagle_dense.glb", FIXTURE / "beagle_game.glb"
    out = tmp / "handoff"
    report = rust_handoff.handoff(dense, game, out, "beagle")
    check("the dense and game builds share a rig", report["rig_check"]["ok"], report["rig_check"]["differences"])
    check("the untouched round trip is unchanged", report["ok"], report.get("stopped"))
    checks = report["round_trip"]["checks"]
    expected = "float_point" if bpy.app.version >= (5, 0, 0) else "compressed_corner"
    check("normals use the most exact storage this Blender has", report["normals"] == expected, report["normals"])
    if expected == "float_point":
        check("Blender 5 keeps the exact vertex count",
              checks["vertex_splits"]["result_vertices"] == checks["vertex_splits"]["source_vertices"], checks["vertex_splits"])
    check("clip extras survive", checks["clip_extras"]["ok"])
    check("scene extras survive", checks["scene_extras"]["ok"])
    check("clip durations are exact", checks["clip_durations"]["ok"], checks["clip_durations"])
    check("vertex colours are exact", checks["color_0"]["max_difference"] <= 1e-6, checks["color_0"])
    blend = out / "beagle.blend"
    tolerances = rust_handoff.tolerances(report["normals"])

    # The previous export settings lose timing and metadata: keep the reason for exact mode visible.
    bpy.ops.wm.open_mainfile(filepath=str(blend))
    sampled = toolkit.ship(str(tmp / "sampled"), "beagle", formats=("glb",))
    old = glb_compare.compare(dense, sampled["paths"][0], samples=60, **tolerances)
    check("resampled export (the default) changes off-grid clips and drops extras",
          {"clip_durations", "clip_extras", "scene_extras"} <= set(old["differences"]), old["differences"])

    # Edit isolation: change the head rotation in walk and the weights of a few vertices.
    bpy.ops.wm.open_mainfile(filepath=str(blend))
    arm = next(o for o in bpy.context.scene.objects if o.type == "ARMATURE")
    mesh = next(o for o in bpy.context.scene.objects if o.type == "MESH" and o.modifiers)
    edited = 0
    for fc in fcurves(bpy.data.actions["walk"]):
        if fc.data_path == 'pose.bones["head"].rotation_quaternion' and fc.array_index == 1:
            for k in fc.keyframe_points:
                k.co[1] += 0.2
                k.handle_left[1] += 0.2
                k.handle_right[1] += 0.2
            fc.update()
            edited += 1
    check("the walk clip keys the head", edited == 1)
    group = mesh.vertex_groups["ear_L"]
    changed = []
    for v in mesh.data.vertices:
        weights = {mesh.vertex_groups[g.group].name: g.weight for g in v.groups}
        if 0.3 < weights.get("ear_L", 0) < 0.7 and len(changed) < 5:
            group.add([v.index], min(1.0, weights["ear_L"] + 0.2), "REPLACE")
            changed.append(v.index)
    edit = toolkit.ship(str(tmp / "edit"), "beagle", formats=("glb",), exact=True)
    diff = glb_compare.compare(dense, edit["paths"][0], samples=60, **tolerances)
    motion = diff["checks"]["joint_motion"]
    check("only the edited clip and weights differ", set(diff["differences"]) == {"joint_motion", "weights"},
          diff["differences"])
    check("only walk moves differently", motion["mismatched"] == ["walk"], motion["mismatched"])
    check("only the edited vertices change weight",
          0 < diff["checks"]["weights"]["vertices_changed"] <= len(changed), diff["checks"]["weights"])

    # Refusals and stray actions.
    bpy.ops.wm.open_mainfile(filepath=str(blend))
    arm = next(o for o in bpy.context.scene.objects if o.type == "ARMATURE")
    stray = bpy.data.actions["walk"].copy()
    stray.name = "scratch_walk"
    stray.use_fake_user = True
    shipped = toolkit.ship(str(tmp / "stray"), "beagle", formats=("glb",), exact=True)
    clips = sorted(glb_compare.Glb(shipped["paths"][0]).animations())
    check("an action off the NLA tracks is not exported", clips == ["sniff", "trot", "walk"], clips)
    check("the action filter is restored", all(item.keep for item in bpy.data.scenes[0].gltf_action_filter
                                               if item.action != stray) and
          not any(item.action == stray for item in bpy.data.scenes[0].gltf_action_filter))
    track = arm.animation_data.nla_tracks["walk"]
    track.name = "walk_fast"
    check("a track whose action has another name is refused",
          refused(lambda: toolkit.ship(str(tmp / "renamed"), "beagle", formats=("glb",), exact=True), "rename"))
    track.name = "walk"
    fc = arm.pose.bones["ear_R"].driver_add("rotation_quaternion", 1)
    fc.driver.expression = "0.1"
    check("drivers are refused in exact mode",
          refused(lambda: toolkit.ship(str(tmp / "driven"), "beagle", formats=("glb",), exact=True), "drivers"))

    tampered = tmp / "tampered.glb"
    g = glb_compare.Glb(dense)
    doc = json.loads(json.dumps({k: v for k, v in g.json.items()}))
    next(n for n in doc["nodes"] if n.get("name") == "ear_L")["name"] = "ear_left"
    js = json.dumps(doc).encode()
    js += b" " * (-len(js) % 4)
    import struct
    tampered.write_bytes(struct.pack("<4sII", b"glTF", 2, 28 + len(js) + len(g.bin)) + struct.pack("<II", len(js), 0x4E4F534A)
                         + js + struct.pack("<II", len(g.bin), 0x004E4942) + g.bin)
    report = rust_handoff.handoff(tampered, game, tmp / "mismatch", "beagle")
    check("a dense build that does not match the game build is refused before import",
          not report["ok"] and "does not match" in report.get("stopped", "") and not (tmp / "mismatch/beagle.blend").exists())


def delivery(path, tmp):
    from globberator import rust
    result = rust.handoff(path, tmp / "delivery-handoff")
    check("the real delivery hands off with an unchanged round trip", result["round_trip"] == "unchanged", result)


with tempfile.TemporaryDirectory() as d:
    tmp = Path(d)
    main(tmp)
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if "--delivery" in args:
        delivery(Path(args[args.index("--delivery") + 1]), tmp)
print(f"{len(failures)} failed" if failures else "all passed")
sys.exit(1 if failures else 0)
