"""Generate the Phase D contact fixtures and measurements.

Run from the checkout root:
    blender -b -t 2 -P research/phase_d/wings/fixture.py -- OUTPUT_DIR
"""
import json
from pathlib import Path
import sys

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree
from scipy.spatial.transform import Rotation
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

sys.path.insert(0, str(Path(__file__).resolve().parents[3]))

from globberator import catalog, finish, render
from globberator.cli import reset
from globberator.kit import to_blender


def meshes(part_id, **params):
    """Yield indexed connected shells in each finished piece and material slot."""
    part = catalog.get(part_id)
    _, regions = finish.part_regions(part, {**part.defaults(), **params})
    for piece, slots in regions.items():
        for slot, vertices, faces in slots:
            vertices = np.array(vertices)
            edges = np.array([(a, b) for face in faces
                              for a, b in zip(face, face[1:] + face[:1])])
            graph = coo_matrix((np.ones(len(edges)), edges.T),
                               shape=(len(vertices), len(vertices)))
            count, labels = connected_components(graph, directed=False)
            for index in range(count):
                selected = np.where(labels == index)[0]
                remap = {old: new for new, old in enumerate(selected)}
                polygons = [tuple(remap[i] for i in face) for face in faces if face[0] in remap]
                yield piece, slot, index, vertices[selected], polygons


def inside(point, tree):
    direction = Vector((.317, .851, .419)).normalized()
    origin = Vector(point)
    count = 0
    while True:
        hit = tree.ray_cast(origin, direction)[0]
        if hit is None:
            return count % 2 == 1
        count += 1
        origin = hit + direction * 1e-7


def contact(first, second):
    """Report intersecting polygon pairs and signed nearest-surface vertex samples."""
    hits = 0
    distances = []
    for *_, a_vertices, a_faces in first:
        a_tree = BVHTree.FromPolygons(a_vertices, a_faces)
        for *_, b_vertices, b_faces in second:
            b_tree = BVHTree.FromPolygons(b_vertices, b_faces)
            pair_hits = len(a_tree.overlap(b_tree))
            hits += pair_hits
            for vertices, tree in ((a_vertices, b_tree), (b_vertices, a_tree)):
                for point in vertices:
                    nearest, normal, _, distance = tree.find_nearest(point)
                    embedded = pair_hits and normal.dot(point - nearest) < 0 and inside(point, tree)
                    distances.append(-distance if embedded else distance)
    return {
        "polygon_pairs": hits,
        "sample_gap": 0 if hits else round(min(abs(value) for value in distances), 7),
        "sample_depth": round(max(0, -min(distances)), 7) if hits else 0,
    }


out = Path(sys.argv[sys.argv.index('--') + 1]).resolve()
out.mkdir(parents=True, exist_ok=True)
records = {}
labels = []
reset()
cam = render.setup(size=324)
scene = []


def clear():
    for obj in scene:
        finish.remove(obj)
    scene.clear()
    finish.clear_cache()


def object_from(mesh):
    piece, slot, idx, verts, faces = mesh
    ob = finish.new_object(f'{piece}_{slot}_{idx}', verts, faces)
    ob.data.materials.append(finish.clay_material())
    ob.data.shade_smooth()
    scene.append(ob)
    return ob


def ellipsoid(label, center, radii):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24)
    ob = bpy.context.object
    ob.name = label
    ob.location = to_blender(Vector(center))
    ob.scale = (radii[0], radii[2], radii[1])
    ob.data.shade_smooth()
    ob.data.materials.append(finish.clay_material())
    scene.append(ob)
    return ob


def view(part_id, case, angle, frame=None):
    bpy.context.view_layer.update()
    render.clay_camera(cam, frame or scene, *angle)
    path = f'{part_id}_{len(labels):02d}.png'
    render.render(str(out / path))
    labels.append([part_id, path, case])


def record(part_id, case, **data):
    records.setdefault(part_id, []).append({'pose': case, **data})


def trough_gap(spine, floor, pivot):
    tree = BVHTree.FromPolygons(floor[3], floor[4])
    gaps = []
    for p in spine[3]:
        if np.linalg.norm(p - pivot) <= 0.012:
            continue
        top = tree.ray_cast((p[0], 0.3, p[2]), (0, -1, 0))[0]
        if top:
            gaps.append(p[1] - top.y)
    return round(min(gaps), 6)

def lock_section(primary, locking):
    """Rasterize the two closed contours in the longitudinal x=.00025 section."""
    from PIL import Image
    section = .00025
    z_min, z_max = .004, .028
    y_min, y_max = -.002, .022
    pixels = 290
    inside = []
    for *_, vertices, faces in (primary, locking):
        segments = []
        for face in faces:
            points = []
            for i, j in zip(face, face[1:] + face[:1]):
                a, b = vertices[i], vertices[j]
                if (a[0] < section) != (b[0] < section):
                    points.append(a + (b - a) * (section - a[0]) / (b[0] - a[0]))
            if len(points) == 2:
                segments.append(points)
        mask = np.zeros((pixels, pixels), dtype=bool)
        horizontal = z_min + (np.arange(pixels) + .5) * (z_max - z_min) / pixels
        for row in range(pixels):
            y = y_max - (row + .5) * (y_max - y_min) / pixels
            crossings = sorted(a[2] + (b[2] - a[2]) * (y - a[1]) / (b[1] - a[1])
                               for a, b in segments if (a[1] < y) != (b[1] < y))
            mask[row] = np.searchsorted(crossings, horizontal) % 2
        inside.append(mask)
    colors = np.array([(248, 248, 244), (160, 171, 173), (93, 107, 117), (166, 72, 32)], dtype=np.uint8)
    return Image.fromarray(colors[inside[0].astype(int) + 2 * inside[1]])


for raised, release in ((0, 0), (0, 1), (.125, 1), (.25, 1), (.375, 1), (.5, 1), (.625, 1), (.75, 1), (.875, 1), (1, 0), (1, 1)):
    clear()
    part_id = 'interlocking_dorsal_spines'
    components = list(meshes(part_id, raised=raised, release=release))
    for mesh in components:
        object_from(mesh)
    # The trough itself forms the host patch; side view includes both pivot seats.
    case = f'raise {raised} / release {release}'
    trough, primary_seat, lock_seat, primary, lock = components
    record(part_id, case,
           lock=contact([primary], [lock]),
           spine_to_seat=[contact([primary], [primary_seat]), contact([lock], [lock_seat])],
           minimum_vertical_floor_gap_outside_pivots=[
               trough_gap(primary, trough, (0, -.006, .027)),
               trough_gap(lock, trough, (.009, -.005, .008))])
    if raised == 1:
        lock_section(primary, lock).save(out / f'lock_section_{release}.png')
    if (raised, release) in ((0, 0), (1, 0), (1, 1)):
        view(part_id, case, (67, 18))
        view(part_id, case + ' / dorsal', (20, 63))

for phase in (-1, -0.5, 0, 0.2, 0.5, 1):
    clear()
    part_id = 'stridulating_wing_feather_pair'
    components = list(meshes(part_id, phase=phase))
    for mesh in components:
        object_from(mesh)
    ellipsoid('wing root plate', (-0.009, -0.002, -0.008), (0.022, 0.005, 0.008))
    case = f'phase {phase}'
    record(part_id, case, pick_against_ridges=contact(components[-1:], components[2:10]))
    if phase in (-1, 0.2, 1):
        view(part_id, case + ' / whole', (30, 65))
        # Isolate the interacting surfaces, framing the eight transverse ridges.
        for ob in scene:
            ob.hide_render = not ('ridge' in ob.name or 'pick_rachis' in ob.name)
        view(part_id, case + ' / pick and file', (103, 24), scene[2:10])

for release in (0, 0.1, 0.25, 0.5, 0.75, 1):
    clear()
    part_id = 'latched_ventral_springfork'
    components = list(meshes(part_id, release=release))
    for mesh in components:
        object_from(mesh)
    ellipsoid('abdomen', (0, 0.075, 0.055), (0.092, 0.078, 0.19))
    bpy.ops.mesh.primitive_cube_add(size=1)
    ob = bpy.context.object
    ob.name = 'substrate'
    ob.location = to_blender(Vector((0, -0.315, 0.012)))
    ob.scale = (0.19, 0.58, 0.007)
    ob.data.materials.append(finish.clay_material())
    scene.append(ob)
    case = f'release {release}'
    moving, catch = components[:7], components[7:]
    shoulders = [components[3], components[6]]
    lowest = min(np.min(mesh[3][:, 1]) for mesh in moving)
    record(part_id, case, shoulder_catch=contact(shoulders, catch),
           all_moving_to_catch=contact(moving, catch),
           substrate_gap=round(lowest + .3115, 5))
    if release in (0, 0.5, 1):
        view(part_id, case, (85, -9))
        if release == 0:
            view(part_id, 'stowed catch detail', (65, -45), [scene[3], scene[6], *scene[7:10]])

for sweep in (0, 0.125, 0.25, 0.5, 0.75, 1):
    clear()
    part_id = 'overlapping_acoustic_tegmina'
    components = list(meshes(part_id, sweep=sweep))
    for mesh in components:
        object_from(mesh)
    for side in (-1, 1):
        ellipsoid('thoracic hinge', (side * 0.071, 0.014 if side == 1 else -0.009, 0.014), (0.027, 0.013, 0.024))
    case = f'sweep {sweep}'
    scraper, file_teeth = components[5], components[11:]
    record(part_id, case, file_scraper=contact([scraper], file_teeth),
           cover_to_cover=contact([components[0]], [components[6]]))
    if sweep in (0, 0.25, 1):
        view(part_id, case + ' / underside', (32, -61))
        for ob in scene:
            ob.hide_render = True
        for k in (5, *range(11, 30)):
            scene[k].hide_render = False
        view(part_id, case + ' / file and scraper', (42, -40), [scene[5], *scene[11:15]])

part_id = 'stiff_to_membranous_forewing'
for raised in (0, 1):
    clear()
    components = list(meshes(part_id, **{'raise': raised}))[0]
    object_from(components)
    ellipsoid('thorax', (0, -0.041, 0.005), (0.086, 0.045, 0.071))
    case = f'raise {raised}'
    view(part_id, case + ' / mounted', (48, 30))
    if raised == 0:
        tree = BVHTree.FromPolygons(components[3], components[4])
        thickness = {}
        for name, t in (('base', 0.3), ('tip', 0.8)):
            z = 0.016 - 0.475 * t
            ring = components[3][np.isclose(components[3][:, 2], z, atol=1e-06)]
            x = (min(ring[:, 0]) + max(ring[:, 0])) / 2
            top = tree.ray_cast((x, 0.5, z), (0, -1, 0))[0]
            bottom = tree.ray_cast((x, -0.5, z), (0, 1, 0))[0]
            thickness[name] = round(top.y - bottom.y, 7)
        record(part_id, case, mid_chord_y_thickness=thickness)
    # The paired fit uses a medially turned hinge on each side and a raised overlap margin.
    clear()
    piece, slot, index, vertices, faces = components
    right = Rotation.from_euler('Y', 24, degrees=True).apply(vertices) + (.047, 0, 0)
    left = right * (-1, 1, 1) + (0, .034, 0)
    right_part = piece, slot, index, right, faces
    left_part = piece, slot, index, left, [face[::-1] for face in faces]
    object_from(right_part)
    object_from(left_part)
    for side, height in ((-1, .034), (1, 0)):
        ellipsoid('thoracic hinge', (side * .047, height - .008, 0), (.027, .018, .034))
    ellipsoid('thorax', (0, -.028, .008), (.083, .051, .069))
    ellipsoid('abdomen', (0, -.05, -.20), (.071, .046, .236))
    record(part_id, case + ' / paired', edge_clearance=contact([right_part], [left_part]),
           right_terminal_ring_x=[round(float(right[-48:, 0].min()), 5),
                                  round(float(right[-48:, 0].max()), 5)])
    view(part_id, case + ' / paired dorsal', (8, 78))


for part_id in ('wing_bat', 'bat_flight_wing'):
    clear()
    components = list(meshes(part_id))
    # Same ellipsoid and lateral shoulder location. Surface Y normal maps to X.
    # The articulated family has its native lateral axis and a half-radius root inset.
    part = catalog.get(part_id)
    inset = 0 if part_id == 'wing_bat' else part.root_inset * part.preset(part.defaults())['radii'][0]
    host_center = (-0.18, 0, 0)
    host_radii = (0.18, 0.15, 0.3)
    ellipsoid('thorax', host_center, host_radii)
    local_depths = []
    for piece, slot, k, v, f in components:
        if part_id == 'wing_bat':
            v = np.column_stack((v[:, 1], -v[:, 0], v[:, 2]))
        v = v - np.array([inset, 0, 0])
        local_depths.extend(np.linalg.norm((v - host_center) / host_radii, axis=1).tolist())
        object_from((piece, slot, k, v, f))
    view('wing_bat', part_id + ' / same shoulder', (29, 44))
    record('wing_bat', part_id,
           vertices_inside_host=sum(d < 1 for d in local_depths),
           vertices_outside_host=sum(d > 1 for d in local_depths),
           root_inset=round(inset, 5))

part_id = 'multianchor_glide_membrane'
# Fixed seating points share a fixture across both spreads, in anatomical order.
anchors = [(-0.334, 0.001, 0.071), (0.334, 0.001, 0.071), (-0.315, -0.005, -0.18), (0.315, -0.005, -0.18), (0, -0.009, -0.435)]
for spread in (1, 0.45):
    clear()
    components = list(meshes(part_id, spread=spread))[0]
    object_from(components)
    tree = BVHTree.FromPolygons(components[3], components[4])
    radius = 0.012
    for i, point in enumerate(anchors):
        ellipsoid('seat' + str(i), point, (radius,) * 3)
    for x, y, z in anchors[:4]:
        root = Vector((0.035 if x > 0 else -0.035, -0.027, z * 0.7))
        tip = Vector((x, y, z))
        limb = ellipsoid('limb shaft', (root + tip) * 0.5, (0.013, (tip - root).length * 0.5, 0.013))
        limb.rotation_euler = to_blender(tip - root).to_track_quat('Z', 'Y').to_euler()
    ellipsoid('thorax', (0, -0.024, 0.033), (0.062, 0.041, 0.185))
    ellipsoid('tail', (0, -0.021, -0.282), (0.016, 0.015, 0.16))
    case = f'spread {spread}'
    record(part_id, case, anchor_centers=anchors, seat_radius=radius, center_to_membrane_distance=[round(tree.find_nearest(p)[3], 6) for p in anchors])
    view(part_id, case + ' / dorsal', (0, 90))
    view(part_id, case + ' / oblique', (36, 26))
(out / 'measurements.json').write_text(json.dumps(records, indent=2) + '\n')
(out / 'labels.json').write_text(json.dumps(labels, indent=2) + '\n')
