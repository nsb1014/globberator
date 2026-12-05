"""Build with pf and exercise the exact reimported hoof rig at rest and bend."""
import json
import math
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import catalog, cli, deformation, finish, metaball, pose_probes
from tests import rigs


def shells(obj):
    edges = np.empty((len(obj.data.edges), 2), dtype=np.int32)
    obj.data.edges.foreach_get("vertices", edges.ravel())
    return list(deformation._shells(obj, obj.data, edges, 0))


def coordinates(obj):
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    return np.array([evaluated.matrix_world @ v.co for v in evaluated.data.vertices])


def surface(shell, points):
    return BVHTree.FromPolygons(points[shell[2]].tolist(), shell[3], all_triangles=True)


def outside(point, tree):
    nearest, normal, _, _ = tree.find_nearest(point)
    return (point - nearest).dot(normal) > 1e-4


def check(directory, mode):
    recipe, _ = rigs._trunk(mode, "leg_digitigrade", mode)
    source = directory / (mode + ".json")
    source.write_text(json.dumps(rigs._build(recipe, rigs._leg_pairs("leg_digitigrade", 2, tip="foot_hoof"))))
    cli.main(["build", str(source), "--out", str(directory), "--no-anim", "--formats", "glb"])
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(directory / (mode + ".glb")))
    arm, = (obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE")
    skin = bpy.data.objects[mode + "_skin"]
    details = bpy.data.objects[mode + "_parts"]
    body = shells(skin)
    assert len(body) == 1, (mode, "body shells", len(body))
    rest = coordinates(details)
    chains = {}
    for shell in shells(details):
        indices = shell[2]
        groups = {details.vertex_groups[g.group].name for i in indices
                  for g in details.data.vertices[int(i)].groups if g.weight > 0}
        owners = {group.rsplit("_", 1)[0] for group in groups}
        assert len(owners) == 1, groups
        chains.setdefault(owners.pop(), []).append(shell)
    assert set(chains) == {"fore", "fore_m", "hind", "hind_m"}
    for owner, pieces in chains.items():
        # Each cloven hoof has two low toe lobes and a cuff above them.
        # In skin mode the taller library leg is also in the details mesh.
        pieces.sort(key=lambda s: rest[s[2], 2].max())
        assert len(pieces) == (4 if mode == "skin" else 3), (owner, len(pieces))
        cuff = pieces[2]
        groups = {details.vertex_groups[g.group].name for i in cuff[2]
                  for g in details.data.vertices[int(i)].groups if g.weight > 0}
        expected = {owner + "_3"}
        if mode == "skin":
            expected.add(owner + "_2")
        assert groups == expected, (owner, groups)
        for i in cuff[2]:
            weights = details.data.vertices[int(i)].groups
            assert abs(sum(g.weight for g in weights) - 1) < .001, owner
        baseline = pose_probes.intersection_pairs([cuff], [rest])
        if mode == "skin":
            assert not baseline, (owner, "folded cuff at rest")
        for degrees in (0, 18, 35):
            for suffix, sign in (("_2", 1), ("_3", -1)):
                bone = arm.pose.bones[owner + suffix]
                bone.rotation_mode = "XYZ"
                bone.rotation_euler.x = sign * math.radians(degrees)
            bpy.context.view_layer.update()
            points = coordinates(details)
            tree = surface(cuff, points)
            host = surface(pieces[3], points) if mode == "skin" else surface(body[0], coordinates(skin))
            assert host.overlap(tree), (owner, degrees, "leg-to-cuff gap")
            toes = [surface(toe, points) for toe in pieces[:2]]
            assert all(tree.overlap(toe) for toe in toes), (owner, degrees, "toe gap")
            exposed = sum(all(outside(Vector(point), other) for other in [host, *toes])
                          for point in points[cuff[2]])
            assert exposed > .05 * len(cuff[2]), (owner, degrees, "buried cuff", exposed)
            assert not pose_probes.intersection_pairs([cuff], [points]) - baseline, (owner, degrees, "cuff fold")
            if degrees:
                travel = np.linalg.norm(points[cuff[2]] - rest[cuff[2]], axis=1).max()
                assert travel > .02, (owner, degrees, travel)
        for suffix in ("_2", "_3"):
            arm.pose.bones[owner + suffix].rotation_euler.x = 0
        bpy.context.view_layer.update()


def check_hoof_sizes():
    part = catalog.get("foot_hoof")
    for size in (.4, 1., 3.):
        _, regions = finish.part_regions(part, {**part.defaults(), "size": size}, seated=True, detail_skin=True)
        vertices, faces = next((v, f) for slot, v, f in regions["self"] if slot == "skin")
        obj = finish.new_object("Cuff", vertices, faces)
        try:
            topology = metaball.inspect_topology(obj.data)
            assert topology == {"components": 1, "handles": 0, "nonmanifold_edges": 0}, (size, topology)
            assert not pose_probes.intersection_pairs(shells(obj), [coordinates(obj)]), size
        finally:
            finish.remove(obj)


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        for construction in ("skin", "metaball"):
            check(Path(directory), construction)
    check_hoof_sizes()
    print("Four hoof cuffs seat on their own hosts at rest and bend in both imported GLBs.")
