"""Run from checkout root with blender -b -t 2 -P research/phase_d/sensory/fixtures.py.

The isolated library finish, including subdivision and per-material slots, is shared
with pf.py library. Distances are in native recipe units (+Y up, +Z forward).
"""

import json
import math
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

import bmesh
import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
from globberator import catalog, finish, kit, render
from globberator.cli import reset

OUT = Path(__file__).resolve().parent
rows = {}
pictures = []


def build(pid, **controls):
    part = catalog.get(pid)
    _, pieces = finish.part_regions(part, dict(part.defaults(), **controls))
    return {slot: make(slot, verts, faces) for slots in pieces.values() for slot, verts, faces in slots}


def make(name, verts, faces):
    ob = finish.new_object(name, verts, faces)
    ob.data.materials.append(finish.clay_material())
    ob.data.shade_smooth()
    return ob


def oval(name, xyz, radii):
    bpy.ops.mesh.primitive_uv_sphere_add(
        segments=48, ring_count=32, location=kit.to_blender(Vector(xyz))
    )
    ob = bpy.context.object
    ob.name = name
    ob.scale = (radii[0], radii[2], radii[1])
    ob.data.materials.append(finish.clay_material())
    ob.data.shade_smooth()
    return ob


def tree(ob):
    return BVHTree.FromPolygons(*finish.read_mesh(ob))


def ray(mesh, origin, direction):
    return mesh.ray_cast(Vector(origin), Vector(direction))[0]


def start():
    reset()
    finish.clear_cache()


def photo(pid, state, yaw, pitch, focus=None):
    camera = render.setup("workbench", 480)
    if pid == "radial_acoustic_face_disc":
        bpy.context.scene.display.shading.show_shadows = False
    objects = focus or [ob for ob in bpy.context.scene.objects if ob.type == "MESH"]
    bpy.context.view_layer.update()
    render.clay_camera(camera, objects, yaw, pitch)
    path = RAW / f"{pid}-{len(pictures)}.png"
    render.render(str(path))
    pictures.append([pid, state, str(path)])


def closeup(pid, label, center, radii, yaw, pitch):
    frame = oval("camera frame", center, radii)
    frame.hide_render = True
    photo(pid, label, yaw, pitch, [frame])
    finish.remove(frame)


def section(objects):
    for ob in objects:
        bm = bmesh.new()
        bm.from_mesh(ob.data)
        bmesh.ops.bisect_plane(
            bm,
            geom=list(bm.verts) + list(bm.edges) + list(bm.faces),
            plane_co=(0, 0, 0),
            plane_no=(1, 0, 0),
            clear_outer=True,
            dist=1e-8,
        )
        bm.to_mesh(ob.data)
        bm.free()


def hood():
    pid = "nautilus_protective_hood"
    normal = Vector((0, math.sin(0.47), math.cos(0.47)))
    vertical = Vector((0, normal.z, -normal.y))
    for deploy in (0, 1):
        start()
        shell = build("nautilus_coiled_shell")["base"]
        cover = build(pid, deployment=deploy)["base"]
        mesh = tree(cover)
        # First inside cross section of the turned lip after 141 exterior and two lip rings.
        rim = finish.read_mesh(shell)[0][143 * 48 : 144 * 48]
        coords = [(p.x, p.dot(vertical)) for p in rim]

        def inside(x, y):
            return (
                sum(
                    (v > y) != (w > y) and x < a + (b - a) * (y - v) / (w - v)
                    for (a, v), (b, w) in zip(coords, coords[1:] + coords[:1])
                )
                % 2
            )

        step = 0.001
        tested = uncovered = 0
        for i in range(-60, 61):
            for j in range(-85, 86):
                x, y = i * step, j * step
                if inside(x, y):
                    tested += 1
                    point = Vector((x, 0, 0)) + vertical * y + normal * 0.2
                    uncovered += ray(mesh, point, -normal) is None
        # Sample the crease normal to its local face through the mesh center.
        axis = Vector((0, 1, 0)) if deploy else normal
        vs = finish.read_mesh(cover)[0]
        center = sum(vs, Vector()) / len(vs)
        peaks = [
            ray(mesh, center + Vector((x, 0, 0)) + axis * 0.15, -axis).dot(axis)
            for x in (-0.015, 0, 0.015)
        ]
        rows.setdefault(pid, {})[deploy] = dict(
            aperture_samples=tested,
            uncovered_samples=uncovered,
            uncovered_projected_area=uncovered * step**2,
            crease_below_flanks=(peaks[0] + peaks[2]) / 2 - peaks[1],
        )
        photo(pid, f"Deployment {deploy} / aperture", 25, 20)


def coronet():
    pid = "seahorse_coronet"
    for height in (1, 0.75, 1.30):
        start()
        crown = build(pid, height=height)["base"]
        oval("skull roof", (0, -0.08, 0.10), (0.11, 0.09, 0.255))
        verts = finish.read_mesh(crown)[0]
        # Roof at the mount (x=z=0) on the ellipsoid.
        seat_y = -0.08 + 0.09 * math.sqrt(1 - (0.10 / 0.255) ** 2)
        skin = tree(crown)
        seat_front = ray(skin, (0, seat_y, 0.4), (0, 0, -1)).z
        seat_back = ray(skin, (0, seat_y, -0.4), (0, 0, 1)).z
        rows.setdefault(pid, {})[height] = dict(
            head_length=0.51,
            roof_y=seat_y,
            crown_height_over_head=(max(v.y for v in verts) - seat_y) / 0.51,
            seat_chord_over_head=(seat_front - seat_back) / 0.51,
        )
        photo(pid, f"Height {height} / side", 90, 0)
        if height == 1:
            closeup(
                pid, "Crown rim / dorsal oblique", (0, 0.059, -0.022), (0.065, 0.054, 0.070), 46, 36
            )


def foil():
    pid = "lateral_headfoil_sensor_seats"
    for spread in (0.82, 1.0):
        start()
        parts = build(pid, spread=spread)
        oval("rostral head", (0, -0.005, -0.083), (0.076, 0.038, 0.085))
        verts = finish.read_mesh(parts["eyes"])[0]
        eyes = [v for v in verts if v.x > 0]
        center = sum(eyes, Vector()) / len(eyes)
        mesh = tree(parts["base"])
        margin = ray(mesh, (center.x, center.y, 0.3), (0, 0, -1))
        for side in (-1, 1):
            x = side * 0.204 * spread
            p = ray(mesh, (x, 0, 0.3), (0, 0, -1))
            nostril = next(iter(build("nostril_slit").values()))
            # Tangent of the leading edge, estimated from the actual seat mesh.
            left = ray(mesh, (x - 0.001, 0, 0.3), (0, 0, -1))
            right = ray(mesh, (x + 0.001, 0, 0.3), (0, 0, -1))
            nostril.rotation_euler.z = -math.atan2(right.z - left.z, 0.002)
            nostril.scale = (0.095 * side, 0.095, 0.095)
            nostril.location = kit.to_blender(p)
        rows.setdefault(pid, {})[spread] = dict(
            eye_center_spacing=2 * center.x,
            eye_center_behind_front_margin=margin.z - center.z,
            nare_spacing=0.408 * spread,
            eye_exposure_beyond_end=max(v.x for v in eyes)
            - max(v.x for v in finish.read_mesh(parts["base"])[0]),
        )
        photo(pid, f"Spread {spread} / leading margin", 18, 47)
        if spread == 1:
            closeup(
                pid, "Eye and fitted slit / +X end", (0.239, 0, 0.05), (0.057, 0.027, 0.055), 36, 13
            )


def disc():
    pid = "radial_acoustic_face_disc"
    start()
    parts = build(pid)
    skin = parts["base"]
    mesh = tree(skin)
    oval("cheek", (0, 0, -0.043), (0.115, 0.10, 0.040))
    for side in (-1, 1):
        oval("orbit", (side * 0.052, 0.032, 0.006), (0.022, 0.023, 0.021))

    def front(x, y):
        return ray(mesh, (x, y, 0.2), (0, 0, -1)).z

    verts = finish.read_mesh(skin)[0]
    rows[pid] = dict(
        rim_width=max(v.x for v in verts) - min(v.x for v in verts),
        outside_eye_span=0.148,
        shell_depth=max(v.z for v in verts) - min(v.z for v in verts),
        left_right_recess_front_z=[front(s * 0.094, s * 0.015) for s in (-1, 1)],
        left_right_lateral_rim_front_z=[front(s * 0.128, s * 0.015) for s in (-1, 1)],
    )
    photo(pid, "Orbits / front", 0, 0)
    photo(pid, "Rim relief / oblique", 49, 12)
    closeup(pid, "Lateral depression and hem", (0.104, 0.017, 0.012), (0.054, 0.07, 0.018), 23, 10)


def stalk():
    pid = "rigid_eyestalk_antenna_crown"
    for size in (0.5, 1):
        start()
        parts = build(pid, size=size)
        root = 0.042
        for side in (-1, 1):
            for source in parts.values():
                ob = source.copy()
                bpy.context.scene.collection.objects.link(ob)
                ob.scale.x = side
                ob.location.x = side * root
            oval(
                "antenna stub",
                (side * (root + 0.382 * size), 0.115 * size, 0.053 * size),
                (0.003 * size, 0.003 * size, 0.013 * size),
            )
        verts = [v for ob in parts.values() for v in finish.read_mesh(ob)[0]]
        for ob in parts.values():
            bpy.data.objects.remove(ob, do_unlink=True)
        oval("capsule", (0, 0, 0), (0.052, 0.041, 0.052))
        rows.setdefault(pid, {})[size] = dict(
            eye_outer_span=2 * (root + max(v.x for v in verts)),
            root_x_overlap=0.052 - (root + min(v.x for v in verts)),
            free_stalk_midspan=2 * (root + 0.20 * size),
            antenna_center_spacing=2 * (root + 0.382 * size),
        )
        photo(pid, f"Size {size} / overhead", 0, 75)
        if size == 1:
            closeup(
                pid,
                "Distal collar / anterior",
                (root + 0.415, 0.122, 0.022),
                (0.060, 0.045, 0.045),
                24,
                28,
            )


def pit():
    pid = "suspended_thermal_pit"
    for depth in (0.7, 1.0, 1.3):
        start()
        parts = build(pid, depth=depth)
        wall, film = tree(parts["base"]), tree(parts["membrane"])
        front = ray(film, (0, 0, 0.1), (0, 0, -1)).z
        back = ray(film, (0, 0, -0.02 * depth), (0, 0, 1)).z
        floor = ray(wall, (0, 0, back - 1e-5), (0, 0, -1)).z
        z = (front + back) / 2
        gaps = []
        for axis in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0)]:
            wall_p = ray(wall, (0, 0, z), axis)
            film_p = ray(film, (0, 0, z), axis)
            gaps.append((wall_p - film_p).dot(Vector(axis)))
        rows.setdefault(pid, {})[depth] = dict(
            membrane_front_z=front,
            rear_chamber_gap=back - floor,
            peripheral_clearance_xplus_xminus_yplus_yminus=gaps,
        )
        if depth == 1:
            photo(pid, "Aperture / front", 0, 0)
            section(parts.values())
            photo(pid, "Center section / rear chamber", 79, 7)


def pouch():
    pid = "ventral_pouch_opening"
    for opening in (0, 0.70, 1):
        start()
        skin = build(pid, opening=opening)["skin"]
        mesh = tree(skin)
        # Polygon of first inner-wall hits around the throat, in the XZ plane.
        ring = []
        for index in range(180):
            angle = math.tau * index / 180
            hit = ray(mesh, (0, -0.028, 0.005), (math.cos(angle), 0, math.sin(angle)))
            ring.append((hit.x, hit.z))
        area = 0.5 * abs(sum(x * w - y * v for (x, y), (v, w) in zip(ring, ring[1:] + ring[:1])))
        floor = ray(mesh, (0, -0.14, 0.005), (0, 1, 0))
        rows.setdefault(pid, {})[opening] = dict(
            throat_probe_plane_y=-0.028, sampled_passage_area=area, center_blind_wall_y=floor.y
        )
        panel = oval("abdominal panel", (0, 0.055, 0.005), (0.112, 0.054, 0.14))
        probe = oval("passage probe", (0, -0.021, 0.005), (0.019, 0.008, 0.024))
        verts, faces = finish.read_mesh(probe)

        def intersects(y):
            proxy = BVHTree.FromPolygons(
                [Vector((0.019 * v.x, y + 0.008 * v.y, 0.005 + 0.024 * v.z)) for v in verts], faces
            )
            return bool(proxy.overlap(mesh))

        rows[pid][opening]["probe_collision_steps_of_24"] = sum(
            intersects(-0.09 + i * 0.003) for i in range(24)
        )
        if opening:
            probe.hide_render = True
            photo(pid, f"Opening {opening} / underside", 20, -63, [skin])
            section([skin, panel])
            probe.hide_render = False
            photo(pid, f"Opening {opening} / section + probe", 68, -12, [skin])


def drape():
    pid = "ventral_brooding_drape"
    for cover in (0, 1):
        start()
        fold = build(pid, cover=cover)["skin"]
        oval("abdomen", (0, 0.055, -0.06), (0.12, 0.08, 0.047))
        for s in (-1, 1):
            oval("foot platform", (s * 0.038, -0.117, 0.074), (0.05, 0.014, 0.079))
        # Width, height and length of the horizontal egg are chosen against
        # the minimum transfer opening. Seat it on the two curved feet.
        rx, ry, rz = 0.021, 0.016, 0.029
        egg_z = 0.067
        egg_y = max(
            -0.117
            + 0.014
            * math.sqrt(max(0.0, 1 - ((abs(x) - 0.038) / 0.05) ** 2 - ((z - 0.074) / 0.079) ** 2))
            + ry * math.sqrt(max(0.0, 1 - (x / rx) ** 2 - ((z - egg_z) / rz) ** 2))
            for x in (i * 0.0005 for i in range(-42, 43))
            for z in (egg_z + j * 0.0005 for j in range(-58, 59))
            if (x / rx) ** 2 + ((z - egg_z) / rz) ** 2 <= 1
        )
        egg = oval("egg", (0, egg_y, egg_z), (rx, ry, rz))
        mesh = tree(fold)
        grid = [
            (i * 0.001, j * 0.001 + egg_z)
            for i in range(-21, 22)
            for j in range(-29, 30)
            if (i * 0.001 / rx) ** 2 + (j * 0.001 / rz) ** 2 <= 1
        ]
        over = sum(ray(mesh, (x, 0.15, z), (0, -1, 0)) is not None for x, z in grid)
        margin = []
        for x in (-0.055, 0.055):
            hits = [ray(mesh, (x, -0.2, j * 0.0005), (0, 1, 0)) for j in range(350)]
            low = min((h for h in hits if h is not None), key=lambda v: v.y)
            # Actual foot top at the projected rim position (ellipsoidal proxy).
            top = -0.117 + 0.014 * math.sqrt(
                max(0, 1 - ((abs(low.x) - 0.038) / 0.05) ** 2 - ((low.z - 0.074) / 0.079) ** 2)
            )
            margin.append(low.y - top)
        # Horizontal ray from the egg's anterior pole to the inside of the free lip.
        pole = ray(mesh, (0, egg_y, egg_z + rz), (0, 0, 1))
        ev, ef = finish.read_mesh(egg)

        def collision_count(forward):
            egg_tree = BVHTree.FromPolygons(
                [Vector((v.x * rx, v.y * ry + egg_y, v.z * rz + egg_z + forward)) for v in ev], ef
            )
            return len(mesh.overlap(egg_tree))

        rows.setdefault(pid, {})[cover] = dict(
            egg_plan_coverage=over / len(grid),
            egg_center_y=egg_y,
            egg_triangle_pairs_intersecting=collision_count(0),
            transfer_collisions_at_5mm_increments=sum(
                collision_count(i * 0.005) > 0 for i in range(25)
            ),
            egg_forward_gap=(pole.z - egg_z - rz if pole is not None else None),
            left_right_floor_gap_at_x_0055=margin,
            lowest_free_edge=min(v.y for v in finish.read_mesh(fold)[0]),
        )
        photo(pid, f"Cover {cover} / feet and egg", 53, -8)
        if cover:
            photo(pid, "Closed margins / frontal", 0, -9)
        section([fold])
        photo(pid, f"Cover {cover} / cutaway", 69, 1)


def save_sheets():
    for pid in rows:
        views = [(label, path) for key, label, path in pictures if key == pid]
        cols = min(len(views), 3)
        height = (len(views) + cols - 1) // cols
        sheet = Image.new("RGB", (cols * 400, height * 425), "#202429")
        draw = ImageDraw.Draw(sheet)
        for index, (label, path) in enumerate(views):
            x, y = (index % cols) * 400, (index // cols) * 425
            with Image.open(path) as im:
                sheet.paste(im.convert("RGB").resize((400, 400), Image.Resampling.LANCZOS), (x, y))
            draw.text((x + 12, y + 405), label, fill="#e4e5e6")
        sheet.save(OUT / f"{pid}.jpg", quality=89)


if __name__ == "__main__":
    with TemporaryDirectory(prefix="sensory-fixtures-") as temp:
        RAW = Path(temp)
        for run in (hood, coronet, foil, disc, stalk, pit, pouch, drape):
            run()
        crown = rows["seahorse_coronet"][1]
        # Design bands come from the projected specimen landmarks in README.md.
        assert abs(crown["crown_height_over_head"] - 0.17) <= 0.04, crown
        assert abs(crown["seat_chord_over_head"] - 0.24) <= 0.05, crown
        save_sheets()
        (OUT / "measurements.json").write_text(json.dumps(rows, indent=2) + "\n")
