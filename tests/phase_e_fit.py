"""Check finished limb and tip meshes on rigged solid fixtures.

blender -b -t 2 --python-exit-code 1 -P tests/phase_e_fit.py -- --out /tmp/fit
Use --limb ID or --tip ID for a focused rerun.
"""
import argparse
import json
import math
from pathlib import Path
import sys

import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector
from mathutils.bvhtree import BVHTree
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import builder, catalog, finish, kit, part_info
from globberator import recipe as recipes
from globberator.cli import reset
from globberator.solid import SolidBuilder
from tests import rigs


ROTATION = (11, -17, 8)
POSES = (("rest", 0), ("flex", 1), ("extend", -1))
TO_RECIPE = np.array(((1, 0, 0), (0, 0, -1), (0, 1, 0)))


class Fixture(SolidBuilder):
    """Track owners before the production builder joins their rendered meshes."""
    def limb_prim(self, limb):
        start = len(self.details)
        super().limb_prim(limb)
        self.host_regions.append(self.details[start:])

    def place_tips(self):
        start = len(self.details)
        super().place_tips()
        self.tip_regions = self.details[start:]

    def __init__(self, recipe):
        super().__init__(recipe, "preview")
        self.host_regions = []


def triangles(mesh):
    mesh.calc_loop_triangles()
    indices = np.empty(3 * len(mesh.loop_triangles), dtype=np.int32)
    mesh.loop_triangles.foreach_get("vertices", indices)
    return indices.reshape(-1, 3)


def evaluated_positions(obj):
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    points = np.empty(3 * len(evaluated.data.vertices), dtype=np.float32)
    evaluated.data.vertices.foreach_get("co", points)
    world = np.asarray(evaluated.matrix_world)
    return (points.reshape(-1, 3) @ world[:3, :3].T + world[:3, 3]) @ TO_RECIPE


def tree(vertices, faces):
    return BVHTree.FromPolygons(vertices.tolist(), faces.tolist(), all_triangles=True)


def crossings(a, b):
    """Locations on intersecting triangles, including edges that span the seat."""
    points = []
    for edges, surface in ((a, b), (b, a)):
        origin = surface[:, 0]
        u, v = surface[:, 1] - origin, surface[:, 2] - origin
        normal = np.cross(u, v)
        nn = np.einsum("ij,ij->i", normal, normal)
        for j in range(3):
            start = edges[:, j]
            step = edges[:, (j + 1) % 3] - start
            den = np.einsum("ij,ij->i", step, normal)
            good = (abs(den) > 1e-14) & (nn > 1e-20)
            t = np.zeros_like(den)
            t[good] = np.einsum("ij,ij->i", origin-start, normal)[good] / den[good]
            point = start + step * t[:, None]
            uv = point - origin
            x = np.einsum("ij,ij->i", np.cross(uv, v), normal)
            y = np.einsum("ij,ij->i", np.cross(u, uv), normal)
            hit = good & (t >= -1e-6) & (t <= 1.000001) & (x >= -1e-6*nn) & (y >= -1e-6*nn) & (x+y <= 1.000001*nn)
            points.extend(point[hit])
    return np.asarray(points)


def collar(host, tip, axis):
    """Detect an abrupt circumferential lip around the incoming shaft."""
    axis = Vector(axis).normalized()
    across = axis.orthogonal().normalized()
    transverse = axis.cross(across)
    directions = [across*math.cos(i*math.tau/12) + transverse*math.sin(i*math.tau/12) for i in range(12)]
    profiles = []
    for station in np.linspace(-1.6, -.35, 6):
        values = []
        for direction in directions:
            widths = []
            for surface in (host, tip):
                point, normal, _, distance = surface.ray_cast(axis*station, direction, 3.)
                # A first outward crossing encloses the shaft center at this station.
                if point is not None and normal.dot(direction) > 0:
                    widths.append(distance)
            values.append(max(widths, default=0))
        profiles.append(values)
    profiles = np.array(profiles)
    # Exclude angles that did not strike either surface at both stations.
    jumps = np.where((profiles[:-1] > 0) & (profiles[1:] > 0), np.diff(profiles, axis=0), 0)
    return int((jumps > .50).sum(axis=1).max())


def contact(host, host_faces, tip, tip_faces, axis):
    host_tree, tip_tree = tree(host, host_faces), tree(tip, tip_faces)
    pairs = np.asarray(host_tree.overlap(tip_tree), dtype=int)
    if not len(pairs):
        return None
    points = crossings(host[host_faces[pairs[:, 0]]], tip[tip_faces[pairs[:, 1]]])
    if not len(points):
        return None
    radius = np.linalg.norm(points, axis=1)
    return min(radius), max(radius), np.max(points[:, 2]), collar(host_tree, tip_tree, axis)


def set_pose(result, host, sign):
    """Flex the last internal joint within its range and tilt the terminal bone."""
    arm = result["armature"]
    rotation = Euler(tuple(map(math.radians, ROTATION)), "ZXY").to_matrix()
    joint = part_info.motion(host.id)["joints"][-1]
    for limb in result["rig"]["limbs"]:
        bone_indices = limb["bones"]
        joint_axis = rotation @ Vector(joint.get("bend_axis") or joint["axis"])
        if limb["mirrored"]:
            joint_axis = Vector((joint_axis.x, -joint_axis.y, -joint_axis.z))
        socket_axis = Matrix(limb["socket"]["frame"]).col[0].copy()
        if limb["mirrored"]:
            socket_axis.negate()
        rest = joint["rest_bend_deg"]
        limit = joint["bend_deg"][1 if sign > 0 else 0]
        delta = sign * min(abs(limit-rest)*.5, 18)
        for index, axis, degrees in ((bone_indices[joint["at"]], joint_axis, delta),
                                     (bone_indices[-1], socket_axis, sign*12)):
            bone = arm.pose.bones[result["rig"]["names"][index]]
            local = bone.bone.matrix_local.to_3x3().inverted() @ kit.to_blender(axis)
            bone.matrix_basis = Matrix.Rotation(math.radians(degrees), 4, local)
    bpy.context.view_layer.update()


def ranges(assembly, obj, copies):
    faces = triangles(obj.data)
    lengths = [sum(len(v) for v, _, _ in batch) for batch in assembly.host_regions]
    tip_total = sum(len(v) for v, _, _ in assembly.tip_regions)
    lengths.extend([tip_total//copies]*copies)
    assert sum(lengths) == len(obj.data.vertices)
    groups = []
    start = 0
    for size in lengths:
        end = start + size
        groups.append((slice(start,end), faces[(faces[:,0]>=start)&(faces[:,0]<end)]-start))
        start = end
    return groups[:copies], groups[copies:]


def geometry(part):
    _, regions = finish.part_regions(part, part.defaults(), seated=True)
    return np.asarray([p for piece in regions.values() for _, vertices, _ in piece for p in vertices])


def connected_tip(part):
    """Closed, individually modeled shells must intersect a path to the seat."""
    vertices = []
    triangles = []
    _, regions = finish.part_regions(part, part.defaults(), seated=True)
    for slots in regions.values():
        for _, points, polygons in slots:
            offset = len(vertices)
            vertices.extend(points)
            for polygon in polygons:
                triangles.extend((offset + polygon[0], offset + a, offset + b)
                                 for a, b in zip(polygon[1:], polygon[2:]))
    v, f = np.asarray(vertices), np.asarray(triangles)
    a, b = f.ravel(), f[:, [1, 2, 0]].ravel()
    topology = coo_matrix((np.ones(len(a)), (a, b)), shape=(len(v), len(v)))
    count, labels = connected_components(topology, directed=False)
    if count == 1:
        return 1
    shells = []
    edges = []
    for i in range(count):
        indices = np.flatnonzero(labels == i)
        points = v[indices]
        faces = np.searchsorted(indices, f[labels[f[:, 0]] == i])
        surface = tree(points, faces)
        low, high = points.min(axis=0), points.max(axis=0)
        for j, (other, lo, hi, sample) in enumerate(shells):
            if np.all(low <= hi) and np.all(lo <= high):
                # Entirely buried shells have no boundary intersections.
                overlap = bool(surface.overlap(other))
                for shell, point in ((other, points[0]), (surface, sample)):
                    closest, normal, _, _ = shell.find_nearest(point)
                    overlap |= normal.dot(Vector(point) - closest) < 0
                if overlap:
                    edges.append((i, j))
        shells.append((surface, low, high, points[0]))
    if not edges:
        return int(count)
    edges = np.asarray(edges)
    graph = coo_matrix((np.ones(len(edges)), (edges[:, 0], edges[:, 1])), shape=(count, count))
    return int(connected_components(graph, directed=False, return_labels=False))


def socket_pose(result, limb):
    pb = result["armature"].pose.bones[result["rig"]["names"][limb["bones"][-1]]]
    deform = np.asarray(pb.matrix @ pb.bone.matrix_local.inverted())
    matrix = TO_RECIPE.T @ deform[:3,:3] @ TO_RECIPE
    origin = np.asarray(pb.head) @ TO_RECIPE
    frame = matrix @ np.asarray(limb["socket"]["frame"])
    return origin, frame


def unit_vector(vector):
    vector = np.asarray(vector, dtype=float)
    return vector / np.linalg.norm(vector)


def semantic_axes(host, limb, vertices, faces):
    """Anatomical expectations independent of the socket's two stored directions."""
    rotation = np.asarray(Euler(tuple(map(math.radians, ROTATION)), "ZXY").to_matrix())
    reflection = np.diag((-1., 1., 1.)) if limb["mirrored"] else np.eye(3)
    native = reflection @ rotation
    if host.socket["kind"] == "foot":
        return native[:, 2], -native[:, 1]
    if host.id == "arm_grasping":
        return -native[:, 1], -native[:, 0]

    joints = np.asarray(limb["joints"])
    forward = unit_vector(joints[-1] - joints[-2])
    if host.id == "seahorse_grasping_tail":
        # The last skeletal chord averages four sharply turning armor rings.
        # The area-weighted surface normal at the terminal rim resolves its
        # actual exit direction without consulting the builder's socket tangent.
        triangles = vertices[faces]
        nearby = np.linalg.norm(triangles.mean(axis=1) - joints[-1], axis=1) < limb["socket"]["radius"]
        cap = triangles[nearby]
        forward = unit_vector(np.cross(cap[:, 1]-cap[:, 0], cap[:, 2]-cap[:, 0]).sum(axis=0))
    # Each tail grasps ventrally. The hydrostatic arm is authored along +X.
    transverse = -native[:, 2] if host.id == "arm_hydrostatic" else -native[:, 0]
    normal = np.cross(transverse, forward) * np.linalg.det(native)
    return forward, unit_vector(normal)


def orientation(unit, positions, target):
    centered = unit - unit.mean(axis=0)
    axes = np.linalg.lstsq(centered, positions - positions.mean(axis=0), rcond=None)[0]
    return min(unit_vector(axes[2]) @ target[0], -unit_vector(axes[1]) @ target[1])


def violations(fit, vertex_error, alignment):
    reasons = []
    if not np.isfinite(vertex_error) or vertex_error >= .001:
        reasons.append("detached from terminal bone or incorrect reflection")
    if not np.isfinite(alignment) or alignment < math.cos(math.radians(10)):
        reasons.append("anatomical axes")
    if fit is None:
        return reasons + ["open seat"]
    nearest, reach, forward, directions = fit
    if nearest > 2:
        reasons.append("seat exceeds one socket diameter")
    if reach > 3.5 or forward > 2.5:
        reasons.append("distal surface intersects shaft")
    if directions >= 8:
        reasons.append("circumferential cuff")
    return reasons


def measure(host, tip, mutations=False):
    recipe, _ = rigs._trunk("SocketFit", host.id)
    recipe.update(ground_y=0, limbs=[dict(uid="sample", family=host.id, tip=tip.id, theta=0, rot=ROTATION)])
    assembly = Fixture(recipe)
    result = assembly.build()
    limbs = result["rig"]["limbs"]
    detail = result["parts"]
    hosts, tips = ranges(assembly, detail, len(limbs))
    unit = geometry(tip) / tip.mount["radius"]
    rows = []
    rest_axes = {}
    for pose, sign in POSES:
        set_pose(result, host, sign)
        positions = evaluated_positions(detail)
        local_tips = []
        for limb, (h, hf), (t, tf) in zip(limbs, hosts, tips):
            origin, frame = socket_pose(result, limb)
            radius = limb["socket"]["radius"]
            # Recover the local mesh from the evaluated world positions. This compares
            # the emitted chirality and axes against the original seated sculpt.
            hv, tv = ((positions[s]-origin) @ frame / radius for s in (h,t))
            error = np.linalg.norm(tv-unit,axis=1).max()
            local_tips.append(tv)
            pb = result["armature"].pose.bones[result["rig"]["names"][limb["bones"][-2]]]
            axis = (origin-np.asarray(pb.head)@TO_RECIPE)@frame
            if sign == 0:
                native = semantic_axes(host, limb, positions[h], hf)
                rest_axes[limb["name"]] = [frame.T @ v for v in native]
            expected = [frame @ v for v in rest_axes[limb["name"]]]
            alignment = orientation(unit, positions[t], expected)
            if np.linalg.det(frame) < 0:
                hf, tf = hf[:, ::-1], tf[:, ::-1]
            seat = contact(hv, hf, tv, tf, axis)
            reasons = violations(seat, error, alignment)
            if mutations and not sign and not limb["mirrored"]:
                return negative_controls(hv, hf, tv, tf, axis, unit)
            rows.append((pose, limb["mirrored"], error, seat, alignment, reasons))
        if len(local_tips)==2 and np.max(abs(local_tips[0]-local_tips[1]))>1e-3:
            raise AssertionError("Mirrored evaluated tips disagree")
    return rows


def append_cylinder(vertices, faces, axis, start, end, radius):
    """Add a short closed sleeve for the broken-seat and distal-contact controls."""
    axis = Vector(axis).normalized()
    across = axis.orthogonal().normalized()
    other = axis.cross(across)
    count = 32
    ring = [radius * (across * math.cos(i*math.tau/count) + other * math.sin(i*math.tau/count))
            for i in range(count)]
    extra = [station*axis + direction for station in (start, end) for direction in ring]
    extra.extend([start*axis, end*axis])
    triangles = []
    for i in range(count):
        j = (i+1) % count
        triangles.extend(((i, j, count+j), (i, count+j, count+i),
                          (2*count, j, i), (2*count+1, count+i, count+j)))
    return np.vstack((vertices, extra)), np.vstack((faces, np.array(triangles) + len(vertices)))


def negative_controls(host, hf, tip, tf, axis, unit):
    axis = unit_vector(axis)
    forward, normal = np.eye(3)[2], -np.eye(3)[1]
    def inspect(vertices, faces):
        return contact(host, hf, vertices, faces, axis)
    reference = inspect(tip, tf)
    reversed_tip = tip @ np.diag((-1., 1., -1.))
    reversed_fit = inspect(reversed_tip, tf)
    assert reference is not None and reversed_fit is not None
    assert "anatomical axes" in violations(reversed_fit, 0, orientation(unit, reversed_tip, (forward, normal)))
    assert "open seat" in violations(inspect(tip+40*forward, tf), 0, 1)
    sleeve, sf = append_cylinder(tip, tf, axis, -1.19, -.51, 2.15)
    assert "circumferential cuff" in violations(inspect(sleeve, sf), 0, 1)
    collided, cf = append_cylinder(tip, tf, axis, -5., -4.8, 2.2)
    assert "distal surface intersects shaft" in violations(inspect(collided, cf), 0, 1)
    return ["backward foot with preserved contact", "displaced foot", "projecting ankle sleeve", "secondary shaft collision"]


def mounted_profile_checks():
    host = catalog.get("seahorse_grasping_tail")
    src, _ = rigs._trunk("SocketProfile", host.id)
    src["limbs"] = [dict(uid="tail", family=host.id, tip="")]
    bare, _ = recipes.normalize(src)
    for bad in ("unknown_tip", "foot_plantigrade"):
        src["limbs"][0]["tip"] = bad
        normalized, warnings = recipes.normalize(src)
        assert warnings and normalized["limbs"] == bare["limbs"]
    src["limbs"][0]["tip"] = "stinger"
    mounted, warnings = recipes.normalize(src)
    assert not warnings and mounted["limbs"][0]["segments"] != bare["limbs"][0]["segments"]
    assert recipes.normalize(mounted) == (mounted, [])
    for construction in ("solid", "metaball", None):
        reset()
        if construction:
            src["construction"] = construction
        else:
            src.pop("construction", None)
        result = builder.build(src, "preview")
        limb = result["rig"]["limbs"][0]
        actual = np.asarray(limb["joints"])[-1] - np.asarray(limb["joints"])[0]
        assert np.max(abs(actual - np.sum(mounted["limbs"][0]["segments"], axis=0))) < 1e-5
    return ["empty, incompatible and unknown tip use bare profile", "mounted normalization is idempotent",
            "solid, metaball and fused previews build the mounted profile"]


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--limb", action="append", choices=sorted(p.id for p in catalog.BY_ID.values() if p.socket))
    cli.add_argument("--tip", action="append", choices=sorted(p.id for p in catalog.BY_ID.values() if p.mount))
    cli.add_argument("--out", type=Path, required=True)
    args = cli.parse_args(sys.argv[sys.argv.index("--") + 1:])
    args.out.mkdir(parents=True, exist_ok=True)
    if not args.limb and not args.tip:
        reset()
        controls = measure(catalog.get("leg_plantigrade"), catalog.get("foot_plantigrade"), mutations=True)
        controls.extend(mounted_profile_checks())
        (args.out/"controls.json").write_text(json.dumps(controls,indent=2)+"\n")
    islands = {p.id: connected_tip(p) for p in catalog.BY_ID.values()
               if p.mount and (not args.tip or p.id in args.tip)}
    (args.out / "tip-islands.json").write_text(json.dumps(islands, indent=2) + "\n")
    if any(count != 1 for count in islands.values()):
        raise AssertionError(f"Disconnected mounted tip surfaces: {islands}")
    failed = 0
    tested = 0
    for host in catalog.BY_ID.values():
        if not host.socket or (args.limb and host.id not in args.limb):
            continue
        result = {}
        for tip in catalog.BY_ID.values():
            if not tip.mount or host.socket["kind"] not in tip.mount["kinds"] or (args.tip and tip.id not in args.tip):
                continue
            tested += 1
            reset()
            rows = measure(host, tip)
            seats = [r[3] for r in rows if r[3] is not None]
            summary = {"poses": [pose for pose, _ in POSES], "sides": len(rows) // len(POSES),
                       "max_vertex_error_r": round(max(row[2] for row in rows), 5),
                       "gaps": len(rows) - len(seats)}
            if seats:
                summary.update(max_nearest_seam_r=round(max(s[0] for s in seats), 3),
                               max_seam_r=round(max(s[1] for s in seats), 3),
                               max_forward_collision_r=round(max(s[2] for s in seats), 3),
                               max_cuff_directions=max(s[3] for s in seats))
            summary["min_anatomical_axis_dot"] = round(min(r[4] for r in rows), 5)
            summary["failures"] = sorted({reason for row in rows for reason in row[5]})
            summary["passed"] = not summary["failures"]
            failed += not summary["passed"]
            result[tip.id] = summary
            print(host.id, tip.id, summary, flush=True)
        (args.out / (host.id + ".json")).write_text(json.dumps(result, indent=2) + "\n")
    if not tested:
        cli.error("no declared compatible pairs match the selected limb and tip")
    if failed:
        raise AssertionError(f"{failed} pairing(s) failed")


if __name__ == "__main__":
    main()
