"""Anatomical regression checks for the default limb family builds."""
import math

from mathutils import Vector
from mathutils.bvhtree import BVHTree

from globberator import builder, catalog, finish, sockets
from globberator.spine import Spine
from tests import rigs


def spans(part, **controls):
    preset = part.preset({**part.defaults(), **controls})
    return [Vector(v) for v in preset["segments"]]


def section_radius(regions, center, axis):
    """Equivalent radius from the perimeter of the mesh/plane intersection."""
    perimeter = 0.0
    for _, vertices, faces in regions:
        distance = [(v - center).dot(axis) for v in vertices]
        for face in faces:
            cuts = []
            for a, b in zip(face, (*face[1:], face[0])):
                if (distance[a] < 0) != (distance[b] < 0):
                    fraction = distance[a] / (distance[a] - distance[b])
                    cuts.append(vertices[a].lerp(vertices[b], fraction))
            if len(cuts) == 2:
                perimeter += (cuts[0] - cuts[1]).length
    return perimeter / (2 * math.pi)


def check(t):
    arm = catalog.get("arm_grasping")
    upper, forearm = spans(arm)
    t.check(.74 <= forearm.length / upper.length <= .84 and
            .96 < -upper.normalized().y and forearm.z > 0 and
            abs(upper.cross(forearm).normalized().x) > .96,
            "human arm hangs downward and flexes forward about the transverse axis")

    leg = catalog.get("leg_plantigrade")
    thigh, shank = spans(leg)
    length = thigh.length + shank.length
    t.check(.96 <= shank.length / thigh.length <= 1.12 and
            2 < math.degrees(thigh.angle(shank)) < 10,
            "standing thigh and shank have human span proportions and slight knee flexion")
    for bend in (0, 60):
        for incline in (0, 24):
            for outset in (0, .18):
                bones = spans(leg, knee_bend_deg=bend, incline_deg=incline, ankle_outset=outset)
                t.check(all(abs(a.length - b.length) < 1e-5 for a, b in zip(bones, (thigh, shank))),
                        f"leg spans keep their length at bend {bend}, incline {incline}, outset {outset}")

    _, regions = finish.part_regions(leg, leg.defaults())
    for name, center, axis, low, high in (
        ("proximal thigh", thigh * .20, thigh, .10, .14),
        ("calf belly", thigh + shank * .32, shank, .063, .087),
        ("supramalleolar ankle", thigh + shank * .94, shank, .036, .052),
    ):
        ratio = section_radius(regions["self"], center, axis.normalized()) / length
        t.check(low <= ratio <= high, f"{name} mesh circumference gives radius/leg length {ratio:.3f}")

    foot = catalog.get(leg.socket["default_tip"])
    basis = sockets.basis(leg.socket["normal"], leg.socket["forward"])
    scale = leg.preset(leg.defaults())["radii"][-1] / foot.mount["radius"]
    points = [basis @ v * scale for v in builder.part_points(foot, foot.defaults(), seated=True)]
    heel = min(v.z for v in points)
    foot_length = max(v.z for v in points) - heel
    forefoot = [v for v in points if .57 <= (v.z - heel) / foot_length <= .80]
    breadth = max(v.x for v in forefoot) - min(v.x for v in forefoot)
    t.check(.29 <= foot_length / length <= .35 and .35 <= breadth / foot_length <= .41,
            "mounted bare foot length and forefoot breadth fit the adult landmark bands")

    # Leave room inside the shin for the cuff at full dorsiflexion. Distal
    # foot sizing preserves the mounting radius, including at both limits.
    for size in (.4, 1., 3.):
        fitted = [basis @ v for v in builder.part_points(foot, {"size": size}, seated=True)]
        upper = .8 * max(p.y for p in fitted)
        cuff_radius = max(math.hypot(p.x, p.z) for p in fitted if p.y > upper)
        t.check(cuff_radius < .35 * foot.mount["radius"],
                f"upper ankle cuff tapers inside the shin at foot size {size}")

    # Seat on two pelvis widths and measure the medial skin at the knee.
    knee = [v for _, vertices, _ in regions["self"] for v in vertices
            if abs(v.y - thigh.y) < .03 * length]
    for width in (.8, 1.2):
        recipe = rigs.humanoid()
        for ring in recipe["spine"]:
            ring["w"] *= width
        b = builder.Builder(recipe, "preview")
        b.resolve_limbs(Spine(b.recipe["spine"]))
        left, right = [l for l in b.limbs if l["uid"] == "leg"]
        medial = min(v.x for v in knee)
        gap = left["joints"][0].x - right["joints"][0].x + 2 * medial
        t.check(gap > 0, f"mirrored knee meshes clear at pelvis width scale {width}")

    hook = catalog.get("tarsal_hook")
    for size in (.4, 1., 3.):
        _, pieces = finish.part_regions(hook, {"size": size}, assembly=True)
        _, vertices, faces = pieces["self"][0]
        surface = BVHTree.FromPolygons(vertices, faces)
        nearest, normal, _, _ = surface.find_nearest(Vector())
        t.check(nearest.dot(normal) > .6 * size * hook.mount["radius"],
                f"tarsal hook encloses its pivot in a rounded seat at size {size}")

    dog = catalog.get("leg_digitigrade")
    femur, crus, metatarsus = spans(dog)
    t.check(.84 < crus.length / femur.length < 1.04 and
            131 < math.degrees((-femur).angle(crus)) < 155 and
            120 < math.degrees((-crus).angle(metatarsus)) < 146,
            "dog hindlimb stands within the stifle, hock and crus reference bands")
    low, high = spans(dog, hock_lift=0), spans(dog, hock_lift=1)
    t.check(-high[-1].y > -low[-1].y and abs(high[-1].length - low[-1].length) < 1e-6,
            "hock lift changes standing height at constant metatarsal length")

    for family, targets in (
        ("leg_bird", (1.50, .54)), ("leg_jumping", (1.15, .50)),
        ("leg_sprawling", (1.0,)), ("wing_feathered", (1.21, .61)),
    ):
        bones = spans(catalog.get(family))
        ratios = [b.length / a.length for a, b in zip(bones, bones[1:])]
        t.check(all(abs(value - target) < .10 for value, target in zip(ratios, targets)),
                f"{family} joint-center ratios match the reference spans")

    tail = catalog.get("tail_segmented")
    for arch in (0, 1):
        distal = spans(tail, arch=arch)[-1].normalized()
        frame = sockets.rest_frame(tail.socket, tail.socket["kind"], distal)
        t.check(frame.col[2].dot(distal) > .999 and abs(frame.determinant() - 1) < 1e-6,
                f"telson stays aligned with the terminal metasomal article at arch {arch}")

    # Nearest-segment skinning can assign neighboring vertices across different
    # turns of the coil. A physical armor ring should move as one cross section.
    tail = catalog.get("seahorse_grasping_tail")
    joints = [Vector()]
    for span in spans(tail):
        joints.append(joints[-1] + span)
    _, regions = finish.part_regions(tail, tail.defaults(), assembly=True)
    _, vertices, faces = regions["self"][0]
    weights = builder.ring_weights(vertices, faces, joints, list(range(len(joints))))
    ring_size = len(next(face for face in faces if len(face) > 4))
    t.check(all(len(set(weights[i:i + ring_size])) == 1 for i in range(0, len(weights), ring_size)),
            "all vertices in each seahorse armor ring follow the same adjacent bones")
