"""Static fit of the named surface socket and the core's surrounding rim."""
import math

from mathutils import Vector
from mathutils.bvhtree import BVHTree

from globberator import builder, recipe
from globberator.spine import Spine


class SurfaceFixture(builder.Builder):
    def place_region(self, part, piece, slot, vertices, faces, bone):
        self.surfaces.setdefault((part.id, bone), []).append((vertices, faces))


def placed(parts, limbs=()):
    source = recipe.default_recipe()
    source.update(version=3, limbs=list(limbs), parts=parts)
    fixture = SurfaceFixture(source)
    fixture.spine = Spine(fixture.recipe["spine"])
    fixture.resolve_limbs(fixture.spine)
    fixture.make_bones()
    fixture.surfaces = {}
    fixture.place_parts()
    return fixture


def tree(regions):
    vertices, faces = [], []
    for points, polygons in regions:
        offset = len(vertices)
        vertices.extend(points)
        faces.extend(tuple(i + offset for i in face) for face in polygons)
    return BVHTree.FromPolygons(vertices, faces)


def check(t):
    for scale, rotation in ((.8, [0, 0, 0]), (1.25, [15, -22, 8])):
        fixture = placed([
            {"part": "nose_pad", "uid": "pad", "on": "snout"},
            {"part": "muzzle", "uid": "snout", "on": "arm", "theta": 32, "u": .85,
             "scale": scale, "rot": rotation},
        ], [{"family": "arm_grasping", "uid": "arm", "theta": 25, "u": .7}])
        rigs = fixture.parts_rig
        t.check(len(rigs) == 4, "paired surface hosts create two matching nose seats")
        for pad in [r for r in rigs if r["uid"] == "pad"]:
            snout = next(r for r in rigs if r["bone"] == pad["parent"])
            child = tree(fixture.surfaces[(pad["part"], pad["bone"])])
            host = tree(fixture.surfaces[(snout["part"], snout["bone"])])
            t.check(bool(host.overlap(child)) and snout["mirrored"] == pad["mirrored"],
                    f"mounted nasal pad intersects its own host at scale {scale}, mirror {pad['mirrored']}")
    for scale, lobes in ((.8, 8), (1.25, 12)):
        fixture = placed([
            {"part": "bell_radial", "uid": "bell", "scale": scale, "params": {"lobes": lobes}},
            {"part": "tentacle_fringe", "uid": "fringe"},
        ])
        (vertices, faces), = next(iter(fixture.surfaces.values()))
        origin = fixture.core_origin(fixture.spine)
        # Inspect rim contact all the way around the host. The tentacle tips below
        # the bell should stay outside its skin, while the circular root intersects it.
        cup = fixture.core_bvh
        angles = set()
        strand_tips = []
        for point in vertices:
            local = (point - origin) / scale
            if local.y < -.18:
                strand_tips.append(local)
            elif cup.find_nearest(local)[3] < .008 / scale:
                sector = int((math.atan2(local.z, local.x) % math.tau) / math.tau * 24)
                angles.add(sector)
        fringe = BVHTree.FromPolygons([(p - origin) / scale for p in vertices], faces)
        t.check(len(angles) == 24 and bool(cup.overlap(fringe)) and strand_tips
                and all(cup.find_nearest(v)[3] > .1 for v in strand_tips[::16]),
                f"fringe follows all 24 sectors of the {lobes}-lobed rim at scale {scale} with free distal strands")
