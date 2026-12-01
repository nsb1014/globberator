"""Render neutral-host Phase C fixtures. Run in Blender with -- OUT_DIR [PART_ID ...]."""
from copy import deepcopy
import json
import math

import bmesh
import bpy
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from globberator import builder, catalog, finish, kit, part_info, render
from globberator.spine import Spine
from globberator.cli import build, objs, reset
from tests import rigs


def fixture(part):
    if part.id in {"arm_grasping", "leg_plantigrade"}:
        recipe = rigs.humanoid()
        recipe["parts"] = []
        # Pelvic rim, waist, ribcage and shoulder girdle in headless rest pose.
        for ring, width in zip(recipe["spine"], (.74, .91, .76, .95, 1.15, .76)):
            ring["w"] *= width
            ring["h"] *= .79
        return recipe
    if part.id == "leg_digitigrade":
        recipe = rigs.pawed_quadruped()
        # Seat the paired roots on the lateral girdles of this narrow trunk.
        return rigs._build(recipe, [{"op": "set_limb", "uid": limb["uid"], "theta": part.hint["theta"]}
                                    for limb in recipe["limbs"]])
    recipe, _ = rigs._trunk(part.id, part.id)
    position = dict(part.hint)
    if part.id.startswith("tail_"):
        position.update(u=.05, theta=90)
    if part.id == "arm_hydrostatic":
        length = rigs.chain_length(part.id)
        recipe["spine"] = rigs._tube(6, length / 4.5, length * .12, base=length)
        position.update(u=.80)  # paired oral bases seat before the crown narrows to its tip
    if part.id == "bat_flight_wing":
        recipe["spine"] = rigs._tube(8, 1.12, .13, base=.9)
        recipe = rigs._build(recipe, [{"op": "add_limb", "uid": "hind", "family": "leg_digitigrade",
                                       "u": .18, "theta": -12, "scale": .45}])
    sample = {"op": "add_limb", "uid": "sample", "family": part.id, **position}
    if part.id == "tail_segmented":
        sample["tip"] = "stinger"
    return rigs._build(recipe, [sample])


def fit(part, recipe, width):
    """Intersect the actual root surface with the torso at two fixture widths."""
    source = deepcopy(recipe)
    for ring in source["spine"]:
        ring["w"] *= width
    b = builder.Builder(source, "preview")
    b.spine = Spine(b.recipe["spine"])
    b.resolve_limbs(b.spine)
    b.body_prim()
    torso = BVHTree.FromPolygons(*b.skin_prims[0])
    # These fixtures use native, unrotated limbs at their default scale.
    # Mirrored twins on the symmetric host share the same intersection.
    limbs = [l for l in b.limbs if l.get("family") == part.id and not l["mirrored"]]
    _, regions = finish.part_regions(part, part.defaults(), assembly=True)
    root_radius = part.preset(part.defaults())["radii"][0]
    hits = {}
    for limb in limbs:
        root = limb["joints"][0]
        count = 0
        for _, vertices, faces in regions["self"]:
            shell = BVHTree.FromPolygons([root + v * limb["scale"] for v in vertices], faces)
            count += sum(any(vertices[i].length <= 2 * root_radius for i in faces[face])
                         for _, face in torso.overlap(shell))
        hits[limb["name"]] = count
    if not hits or not all(hits.values()):
        raise ValueError(f"{part.id} misses the host at width {width}: {hits}")
    return hits


def posed_surfaces(part, result, camera, folder):
    """Pose the family surface using the fixture armature and its skin weights."""
    rig = result["rig"]
    limb = next(l for l in rig["limbs"] if l.get("family") == part.id and not l["mirrored"])
    armature = result["armature"]
    details = result["parts"]
    # The solid fixture keeps its family surfaces in the details mesh. Isolate
    # one side with its tip, retaining the modifier and original weight groups.
    result["skin"].hide_render = True
    root_bone = armature.data.bones[rig["names"][limb["bones"][0]]]
    names = {bone.name for bone in [root_bone, *root_bone.children_recursive]}
    groups = {g.index for g in details.vertex_groups if g.name in names}
    keep = {v.index for v in details.data.vertices if any(w.group in groups for w in v.groups)}
    if not keep:
        raise ValueError(f"Missing weighted surface for {part.id}")
    mesh = bmesh.new()
    mesh.from_mesh(details.data)
    bmesh.ops.delete(mesh, geom=[v for v in mesh.verts if v.index not in keep], context="VERTS")
    mesh.to_mesh(details.data)
    mesh.free()
    motion = part_info.motion(part.id)
    joints = motion["joints"]
    stowed = motion["states"]["stowed"]
    poses = {"minimum": [j["bend_deg"][0] for j in joints],
             "maximum": [j["bend_deg"][1] for j in joints],
             "stowed": stowed["bend"] if isinstance(stowed, dict) else [j["rest_bend_deg"] for j in joints]}
    for name, bends in poses.items():
        for joint, bend in zip(joints, bends):
            bone = armature.pose.bones[rig["names"][limb["bones"][joint["at"]]]]
            axis = kit.to_blender(Vector(joint["bend_axis"] or joint["axis"]))
            local = bone.bone.matrix_local.to_3x3().inverted() @ axis
            bone.matrix_basis = Matrix.Rotation(math.radians(bend - joint["rest_bend_deg"]), 4, local)
        bpy.context.view_layer.update()
        evaluated = details.evaluated_get(bpy.context.evaluated_depsgraph_get())
        render.clay_camera(camera, [evaluated], 38, 16)
        render.render(str(folder / (name + ".png")))


def main():
    directory, *ids = sys.argv[sys.argv.index("--") + 1:]
    for part in catalog.PARTS:
        if part.attach != "limb" or (ids and part.id not in ids):
            continue
        folder = Path(directory).resolve() / part.id
        folder.mkdir(parents=True, exist_ok=True)
        reset()
        recipe = fixture(part)
        checks = {str(width): fit(part, recipe, width) for width in (.8, 1.2)}
        (folder / "fit.json").write_text(json.dumps(checks, indent=2) + "\n")
        result = build(recipe)
        camera = render.setup("workbench", 400)
        for view, angles in {"front": (0, 0), "side": (90, 0), "oblique": (38, 16), "top": (0, 90)}.items():
            render.clay_camera(camera, objs(result), *angles)
            render.render(str(folder / (view + ".png")))
        posed_surfaces(part, result, camera, folder)


if __name__ == "__main__":
    main()
