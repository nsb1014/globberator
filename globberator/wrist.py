"""Continuous skin between a mounted grasping forearm and its fitted palm."""
import math
from bisect import bisect_right

import bmesh


def _trim(mesh, part, weights, center, distal, half_width, side, axes):
    points, faces, binding = part
    vertices = [mesh.verts.new(point) for point in points]
    for i, vertex in enumerate(vertices):
        row = binding[i] if isinstance(binding, list) else ((binding, 1.),)
        for group, value in row:
            vertex[weights][group] = value
    polygons = [mesh.faces.new([vertices[i] for i in face]) for face in faces]
    edges = {edge for face in polygons for edge in face.edges}
    cut = bmesh.ops.bisect_plane(
        mesh, geom=[*vertices, *edges, *polygons], dist=half_width * .00002,
        plane_co=center + distal * (side * half_width), plane_no=distal,
        clear_inner=side > 0, clear_outer=side < 0)
    edges = {edge for edge in cut["geom_cut"] if isinstance(edge, bmesh.types.BMEdge) and edge.is_boundary}
    rim = {vertex for edge in edges for vertex in edge.verts}
    x, y = axes
    ring = sorted(((math.atan2((v.co - center).dot(y), (v.co - center).dot(x)), v) for v in rim),
                  key=lambda pair: pair[0])
    # Preserve the original surfaces if the cut misses, splits, or folds back in angle.
    if len(ring) < 3 or len(edges) != len(ring):
        return None
    for i, (angle, vertex) in enumerate(ring):
        last_angle, previous = ring[i - 1]
        if mesh.edges.get((previous, vertex)) not in edges or (angle - last_angle) % math.tau < 1e-8:
            return None
    return ring


def _sample(ring, angle, radial, distal, center, weights):
    j = bisect_right(ring, angle, key=lambda pair: pair[0])
    a, first = ring[j - 1]
    b, second = ring[j % len(ring)]
    t = ((angle - a) % math.tau) / ((b - a) % math.tau)
    reach = (first.co.lerp(second.co, t) - center).dot(radial)
    normal = first.normal.lerp(second.normal, t)
    slope = -normal.dot(distal) / max(.1, normal.dot(radial))
    binding = _blend_weights(first[weights], second[weights], t)
    return reach, max(-1., min(1., slope)), binding


def _blend_weights(a, b, t):
    return {key: (1 - t) * a.get(key, 0.) + t * b.get(key, 0.) for key in set(a.keys()) | set(b.keys())}


def _bridge(mesh, proximal, palm):
    # Cuts through decimated surfaces have uneven edge spacing. Match their
    # angles so the triangles never wind around the wrist.
    i = j = 0
    while i < len(proximal) or j < len(palm):
        a, b = proximal[i - 1][1], palm[j - 1][1]
        if j == len(palm) or (i < len(proximal) and proximal[i][0] <= palm[j][0]):
            mesh.faces.new((a, proximal[i][1], b))
            i += 1
        else:
            mesh.faces.new((a, palm[j][1], b))
            j += 1


def join(forearm, hand, center, distal, radius):
    """Replace both end caps with a closed loft matching each sculpt's tangent."""
    mesh = bmesh.new()
    try:
        weights = mesh.verts.layers.deform.new()
        half_width = .60 * radius
        x = distal.orthogonal().normalized()
        y = distal.cross(x)
        arm_rim = _trim(mesh, forearm, weights, center, distal, half_width, -1, (x, y))
        palm_rim = _trim(mesh, hand, weights, center, distal, half_width, 1, (x, y))
        if not arm_rim or not palm_rim:
            return None
        mesh.normal_update()
        strips = [[] for _ in range(4)]
        for k in range(64):
            angle = -math.pi + math.tau * k / 64
            radial = x * math.cos(angle) + y * math.sin(angle)
            r0, d0, w0 = _sample(arm_rim, angle, radial, distal, center, weights)
            r1, d1, w1 = _sample(palm_rim, angle, radial, distal, center, weights)
            for index, strip in enumerate(strips, 1):
                # Cubic Hermite interpolation for radius and tangent. Linear
                # interpolation here would leave a crease around the palm.
                t = index / (len(strips) + 1)
                blend = t * t * (3 - 2 * t)
                reach = ((1 - blend) * r0 + blend * r1
                         + 2 * half_width * t * (1 - t) * ((1 - t) * d0 - t * d1))
                point = mesh.verts.new(center + radial * reach + distal * ((2 * t - 1) * half_width))
                for group, value in _blend_weights(w0, w1, t).items():
                    point[weights][group] = value
                strip.append((angle, point))
        for a, b in zip([arm_rim, *strips], [*strips, palm_rim]):
            _bridge(mesh, a, b)
        mesh.verts.index_update()
        return ([v.co.copy() for v in mesh.verts],
                [tuple(v.index for v in f.verts) for f in mesh.faces],
                [tuple(v[weights].items()) for v in mesh.verts])
    finally:
        mesh.free()
