"""Mammal and bird parts.

Part of the active library: these families appear in the palette and search
and are available to the AI loop.
"""
import math

from .. import Part
from ...kit import UP, V, lerp, rot
from ..research_locomotion import _closed_rings, _feather


# --------------------------------------------------------------------------
# Isolated vertebrate locomotor parts in metres, +Y up and +Z anterior
# --------------------------------------------------------------------------

def _sole_loft(g, sections, size, exponent=.65):
    """Close forward stations with separate dorsal and flattened plantar curves."""
    rings = []
    for z, x, width, bottom, top in sections:
        ring = []
        for i in range(24):
            angle = math.tau * i / 24
            horizontal, vertical = math.cos(angle), math.sin(angle)
            cross = math.copysign(abs(horizontal) ** exponent, horizontal)
            height = math.copysign(abs(vertical) ** (.47 if vertical < 0 else .83), vertical)
            ring.append(V(x + width * cross, lerp(bottom, top, .5 + .5 * height), z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def burrowing_forefoot(g, p):
    """Right mole manus with a widened medial support and five free digging claws."""
    size = p["size"]
    g.setup(voxel=.00040 * size, smooth=.30, detail=3.2)
    g.slot("skin")
    # Roll the palm about its socket-forward axis.
    palm_frame = rot((0, 0, 1), math.radians(p["roll"]))

    def in_palm(point):
        return (palm_frame @ V(*point)) * size

    g.loft([in_palm(v) for v in ((0, .005, -.011), (0, .002, -.005), (0, 0, .002),
                                (-.001, 0, .010), (-.001, .002, .014))],
           [(w * size, h * size) for w, h in ((.0045, .0042), (.0072, .0048),
             (.011, .0048), (.013, .004), (.010, .0028))],
           sides=20, up=palm_frame @ UP, exponent=.68, density=4)
    g.loft([in_palm(v) for v in ((-.004, -.001, -.003), (-.009, -.002, .002),
                                (-.013, -.002, .009), (-.013, 0, .012))],
           [r * size for r in (.0035, .0043, .0033, .0015)],
           sides=14, up=palm_frame @ UP)
    digits = ((-.0108, -.0140, .023), (-.0060, -.0070, .029), (0, 0, .033),
              (.0055, .0075, .031), (.0101, .0130, .026))
    for root, tip, end in digits:
        g.loft([in_palm(v) for v in ((root, .001, .010), (lerp(root, tip, .5), .001, .015),
                                    (tip, .0005, end - .006))],
               [r * size for r in (.0026, .0024, .0016)], sides=12, density=3, up=palm_frame @ UP)
    g.slot("keratin")
    g.setup(slot_finish={"keratin": "subsurf_low"})
    for root, tip, end in digits:
        g.loft([in_palm(v) for v in ((lerp(root, tip, .8), .0005, end - .008),
                                    (tip, .0005, end - .004), (tip, -.0027, end))],
               [(w * size, h * size) for w, h in ((.0019, .0013), (.0015, .0011), (.00035, .00035))],
               sides=10, up=palm_frame @ UP, density=3)


# The root resides in the pelvis. The nearly horizontal distal span is the contact region.
_BRACED_TAIL = (
    (.04, .037, .077, .076), (0, .000, .085, .086), (-.10, -.051, .082, .085),
    (-.22, -.124, .073, .076), (-.33, -.204, .063, .069), (-.43, -.302, .057, .063),
    (-.52, -.371, .050, .051), (-.61, -.410, .044, .041), (-.72, -.423, .037, .030),
    (-.86, -.429, .028, .024), (-.98, -.435, .019, .018), (-1.09, -.435, .011, .010),
    (-1.15, -.423, .003, .004),
)


def ground_braced_tail(g, p):
    """A loaded tail envelope with a broad proximal arch and flattened ground span."""
    rings = []
    size, brace = p["size"], p["brace"]
    for z, y, half_width, depth in _BRACED_TAIL:
        t = max(0., -z / 1.15)
        recovery = .04 - .12 * t - .065 * math.sin(t * math.pi)
        center = lerp(recovery, y, brace)
        grounded = brace * min(1., max(0., (t - .42) / .14))
        ring = []
        for i in range(24):
            angle = math.tau * i / 24
            x, q = math.cos(angle), math.sin(angle)
            vertical = math.copysign(abs(q) ** (1. - .65 * grounded if q < 0 else 1.), q)
            ring.append(V(x * half_width, center + vertical * depth, z) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)


def nail_rim_cushion_foot(g, p):
    """African elephant right hindfoot silhouette with a single broad sole and three seats."""
    size, pad = p["size"], p["spread"]
    levels = (
        (.030, .077, .068, -.014), (.002, .088, .080, -.018),
        (-.053, .095, .087, -.022), (-.114, .112, .107, -.023),
        (-.172, .132, .133, -.019), (-.208, .139, .145, -.012),
        (-.228, .134, .139, -.012), (-.239, .117, .123, -.014),
        (-.243, .088, .098, -.018), (-.243, .041, .055, -.022),
    )
    rings = []
    for y, width, length, z in levels:
        expansion = lerp(1., pad, min(1., max(0., -y / .20)))
        ring = []
        for i in range(32):
            angle = math.tau * i / 32
            x, q = math.cos(angle), math.sin(angle)
            # A flatter toe rim, rounded heel and slightly protruding lateral quarter.
            forward = math.copysign(abs(q) ** (.60 if q >= 0 else .82), q)
            lateral = math.copysign(abs(x) ** .85, x) * (1. + .060 * x - .095 * q)
            ring.append(V(width * expansion * lateral, y, z + length * expansion * forward) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)
    g.slot("keratin")
    for x, yaw, width in ((-.066, -.39, .032), (.006, .04, .039), (.079, .52, .033)):
        z = (-.012 + .141 * math.sqrt(1. - (x / .155) ** 2)) * pad
        seat = rot((0, 1, 0), yaw)
        points = [
            V(x * pad, -.184, z - .007),
            V(x * pad, -.201, z + .001),
            V(x * pad, -.224, z + .004),
            V(x * pad, -.237, z + .003),
        ]
        # Follow the rim ellipse so the outer nail does not face directly anterior.
        center = points[1]
        g.loft([(center + seat @ (point - center)) * size for point in points],
               [(width * k * size, depth * size) for k, depth in
                ((.70, .010), (1., .012), (.94, .013), (.74, .009))],
               sides=14, up=V(math.sin(yaw), 0, math.cos(yaw)), density=3)


def splayed_two_toe_sole(g, p):
    """Camel forefoot with two fleshy distal lobes joined across the loaded heel."""
    size, spread = p["size"], p["splay"]
    g.setup(voxel=.00165 * size, detail=3.6, smooth=.24)
    g.slot("skin")
    _sole_loft(g, ((-.082, 0, .015, -.102, -.071), (-.058, 0, .065, -.127, -.046),
                   (-.033, 0, .074, -.129, -.014), (-.005, 0, .071, -.127, .021),
                   (.024, 0, .060, -.122, -.020), (.058, 0, .041, -.114, -.051)),
               size)
    g.oval(V(0, -.031, -.012) * size, V(.049, .056, .042) * size, segs=20, rings=12)
    for side in (-1, 1):
        center = side * (.039 + .014 * spread)
        reach = .010 if side == -1 else 0.
        _sole_loft(g, ((-.053, .031 * side, .027, -.109, -.063),
                       (-.024, .038 * side, .041, -.128, -.037),
                       (.020, .90 * center, .044, -.129, -.028),
                       (.072, center, .042, -.129, -.045),
                       (.112 + reach, 1.04 * center, .032, -.123, -.055),
                       (.141 + reach, 1.07 * center, .018, -.115, -.077),
                       (.151 + reach, 1.07 * center, .006, -.103, -.085)), size)
    g.slot("keratin")
    g.setup(slot_finish={"keratin": "subsurf_low"})
    for side in (-1, 1):
        x = side * (.039 + .014 * spread) * 1.07
        z = .137 + (.010 if side == -1 else 0.)
        _sole_loft(g, ((z - .016, .97 * x, .012, -.092, -.078),
                       (z, x, .017, -.108, -.077),
                       (z + .014, x, .015, -.115, -.086),
                       (z + .025, x, .006, -.113, -.103)), size)


def offset_two_toe_running_foot(g, p):
    """Right ostrich pes with a longer medial digit III and shorter un-clawed digit IV."""
    size, spread = p["size"], p["splay"]
    g.setup(voxel=.0014 * size, detail=3.4, smooth=.27)
    g.slot("skin")
    _sole_loft(g, ((-.058, 0, .010, -.045, -.024), (-.037, 0, .028, -.057, .009),
                   (-.005, 0, .035, -.063, .029), (.028, 0, .038, -.076, .006),
                   (.068, .002, .035, -.110, -.042), (.088, .003, .021, -.115, -.077)), size)
    _sole_loft(g, ((-.010, -.006, .021, -.068, -.021), (.040, -.010, .029, -.087, -.032),
                   (.089, -.017, .030, -.133, -.063), (.127, -.021, .022, -.139, -.074),
                   (.174, -.024, .023, -.138, -.082), (.209, -.026, .020, -.131, -.090),
                   (.236, -.027, .012, -.123, -.099)), size)
    lateral = .053 + .024 * spread
    _sole_loft(g, ((.024, .018, .017, -.085, -.052), (.057, .52 * lateral, .021, -.111, -.070),
                   (.091, .79 * lateral, .017, -.132, -.093), (.123, lateral, .017, -.136, -.100),
                   (.152, 1.11 * lateral, .011, -.133, -.110),
                   (.168, 1.16 * lateral, .005, -.128, -.116)), size)
    g.slot("keratin")
    g.setup(slot_finish={"keratin": "subsurf_low"})
    _sole_loft(g, ((.218, -.027, .011, -.118, -.096), (.237, -.027, .013, -.123, -.096),
                   (.254, -.027, .010, -.129, -.105), (.272, -.027, .004, -.131, -.119),
                   (.281, -.027, .001, -.130, -.126)), size)


def leading_edge_alula_hinge(g, p):
    """One native right leading-edge digit and its overlapping feather cluster."""
    size = p["size"]
    hinge = rot((.24, 0, .97), math.radians(p["lift"]))
    g.setup(finish="subsurf_low")
    g.slot("digit")
    g.loft([(hinge @ V(*point)) * size for point in ((-.010, -.005, -.009),
             (.003, 0, .000), (.017, 0, .017), (.032, .000, .025))],
           [(w * size, d * size) for w, d in ((.007, .004), (.008, .005),
            (.007, .004), (.003, .002))], sides=14, density=3)
    g.slot("feather")
    for start, end, width in (
        ((.017, 0, .018), (.098, -.007, .011), .013),
        ((.013, .002, .014), (.112, -.004, -.001), .014),
        ((.010, .004, .008), (.102, .000, -.011), .015),
        ((.006, .005, .000), (.080, .003, -.020), .013),
    ):
        _feather(g, hinge @ V(*start), hinge @ V(*end), width, .0035, size, rounded=True)


_PARTS_1 = [
    Part("burrowing_forefoot", "locomotion", "Outward-facing digging manus with a widened medial edge.",
         ["mole", "digging", "fossorial", "manus"], {"size": (.4, 2., 1.), "roll": (-50., -25., -38.)},
         burrowing_forefoot, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("ground_braced_tail", "locomotion", "Thick-rooted tail with a long grounded distal support span.",
         ["kangaroo", "pentapedal", "tail", "ground contact"], {"size": (.45, 2., 1.), "brace": (0., 1., 1.)},
         ground_braced_tail, orient="native", symmetry="center", hint={"u": .06, "theta": 90.}),
    Part("nail_rim_cushion_foot", "locomotion", "Columnar hindfoot with plantar cushion and perimeter nails.",
         ["elephant", "pes", "sole", "nail"], {"size": (.45, 2., 1.), "spread": (.9, 1.13, 1.)},
         nail_rim_cushion_foot, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("splayed_two_toe_sole", "locomotion", "Soft didactyl pad with separate dorsal nails and toe lobes.",
         ["camel", "pes", "splay", "digital cushion"], {"size": (.45, 2., 1.), "splay": (.18, 1., .65)},
         splayed_two_toe_sole, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("offset_two_toe_running_foot", "locomotion", "Elevated-joint running foot with asymmetric toe support.",
         ["ostrich", "ratite", "didactyl", "toe"], {"size": (.45, 2., 1.), "splay": (.15, 1., .55)},
         offset_two_toe_running_foot, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("leading_edge_alula_hinge", "locomotion", "Independently protracting digit and leading-edge feather cluster.",
         ["bird", "alula", "leading-edge", "wing"], {"size": (.45, 2., 1.), "lift": (0., 45., 23.)},
         leading_edge_alula_hinge, orient="native", host="limb", symmetry="pair"),
]


# --------------------------------------------------------------------------
# Additional isolated vertebrate morphology parts in the native part frame
# --------------------------------------------------------------------------

def _lobed_digit(g, base, yaw, roll, length, width, size, deploy):
    frame = rot((0, 1, 0), yaw) @ rot((0, 0, 1), roll)

    def placed(point):
        x, y, z = point
        return (base + frame @ V(x * width, y * width, z * length)) * size

    g.slot("skin")
    centers = ((0., .001, -.015), (0., .000, .006), (.002, -.001, .034),
               (.003, -.003, .065), (.002, -.006, .091), (.000, -.007, .108))
    g.loft([placed(c) for c in centers],
           [(w * width * size, h * width * size) for w, h in ((.005, .005), (.006, .006),
             (.0055, .0047), (.0045, .0040), (.0034, .0032), (.0021, .0024))],
           sides=14, density=3, up=frame @ UP)
    for side in (-1, 1):
        for start, middle, end, span in ((.005, .021, .035, .016),
                                          (.035, .050, .066, .015),
                                          (.066, .080, .092, .012),
                                          (.092, .100, .108, .008)):
            flap = V(.003 + side * .0020, -.002 - middle * .040, middle)
            across = V(side * span * lerp(.47, 1., deploy),
                       -span * .63 * (1. - deploy), -.002)
            outline = (
                flap + V(0., 0., start - middle),
                flap + across * .73 + V(0., 0., (start - middle) * .61),
                flap + across,
                flap + across * .69 + V(0., 0., (end - middle) * .57),
                flap + V(0., 0., end - middle),
                flap - V(side * .004, 0., 0.),
            )
            g.slab([placed(v) for v in outline], frame @ UP, .0042 * width * size)
    g.slot("keratin")
    g.loft([placed((0., y, z)) for y, z in ((-.007, .105), (-.006, .112), (-.009, .120))],
           [r * width * size for r in (.0027, .0022, .00055)],
           sides=12, density=3, up=frame @ UP)


def individually_lobate_swim_toes(g, p):
    """One common-coot foot with three lobate anterior toes and a separate hallux."""
    size, deploy = p["size"], p["deploy"]
    g.setup(voxel=.00060 * size, smooth=.28, detail=4.8, slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    g.oval(V(0., .004, -.007) * size, V(.022, .014, .021) * size)
    g.loft([V(0., y, z) * size for y, z in ((.001, -.012), (.018, -.015), (.031, -.019))],
           [r * size for r in (.011, .013, .012)], sides=16, density=3, up=V(0, 0, 1))
    for x, yaw, roll, length, width in ((-.014, -.73, -.59, .81, .83),
                                          (0., .02, .35, 1., 1.),
                                          (.014, .75, .72, .87, .88)):
        origin = V(x, -.001, .009)
        _lobed_digit(g, origin, yaw * lerp(.80, 1., deploy), roll * (1. - deploy),
                     length, width, size, deploy)
    g.slot("skin")
    g.loft([V(*v) * size for v in ((-.009, .000, -.014), (-.018, -.002, -.028),
                                   (-.023, -.006, -.040))],
           [r * size for r in (.0044, .0040, .0023)], sides=13, density=3)
    g.slot("keratin")
    g.loft([V(*v) * size for v in ((-.022, -.005, -.037), (-.024, -.006, -.043),
                                   (-.024, -.009, -.048))],
           [r * size for r in (.0023, .0017, .00044)], sides=12, density=3)


def totipalmate_hallux_swim_web(g, p):
    """Cormorant foot with membrane crossing all three adjacent digit pairs."""
    size, splay = p["size"], p["splay"]
    g.setup(voxel=.00073 * size, smooth=.27, detail=4.6,
            slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    ankle = V(0, .006, -.011)
    g.oval(ankle * size, V(.021, .019, .027) * size)
    g.loft([ankle * size, V(0, .020, -.013) * size, V(.001, .035, -.018) * size],
           [r * size for r in (.014, .015, .013)], sides=16, density=3, up=V(0, 0, 1))
    digits = []
    for x, z, y in ((-.092, .023, -.016), (-.061, .105, -.020),
                    (.010, .150, -.022), (.089, .107, -.019)):
        root = V(-.008 if x < -.08 else x * .14, -.002, -.003 if x < -.08 else .005)
        end = V(x * lerp(.72, 1., splay), y, z)
        mid = root.lerp(end, .53) + V(0, -.002, .001)
        g.loft([v * size for v in (root, mid, end)],
               [r * size for r in (.0082, .0071, .0044)], sides=14, density=3)
        digits.append((root, end))
    for (left_base, left_end), (right_base, right_end) in zip(digits, digits[1:]):
        left_edge = left_base.lerp(left_end, .90)
        right_edge = right_base.lerp(right_end, .90)
        middle_base = left_base.lerp(right_base, .50)
        middle_edge = left_edge.lerp(right_edge, .50)
        scallop = (middle_base - middle_edge) * .16
        outline = (left_base, left_edge, left_edge.lerp(right_edge, .25) + scallop * .71,
                   middle_edge + scallop, left_edge.lerp(right_edge, .75) + scallop * .71,
                   right_edge, right_base, middle_base + V(0, .003, -.018))
        g.slab([v * size for v in outline], UP, .0072 * size, bulge=.37)
    g.slot("keratin")
    for root, end in digits:
        direction = (end - root).normalized()
        g.loft([v * size for v in (end - direction * .005, end + direction * .003,
                                    end + direction * .009 + V(0, -.003, 0))],
               [r * size for r in (.0048, .0038, .0007)], sides=12, density=3)


# Z stations pass the neck, wrist, midside edge, ankle and tail-tip anchors.
_COLUGO_MARGIN = (
    (.228, .061, .013), (.200, .110, .014), (.161, .189, .012),
    (.122, .264, .006), (.088, .324, .003), (.071, .339, .001),
    (.046, .328, .001), (.009, .295, .005), (-.031, .279, .006),
    (-.070, .273, .005), (-.114, .286, .002), (-.152, .307, -.002),
    (-.180, .318, -.005), (-.202, .308, -.008), (-.229, .250, -.014),
    (-.259, .183, -.017), (-.296, .118, -.020), (-.342, .063, -.019),
    (-.382, .032, -.016), (-.427, .011, -.010), (-.438, .002, -.008),
)


def multianchor_glide_membrane(g, p):
    """Continuous neck, flank and interfemoral panels for a five-anchor fixture."""
    rings = []
    size, spread = p["size"], p["spread"]
    for station, width, height in _COLUGO_MARGIN:
        # Gather the unsupported margin between the fixed wrist, ankle and tail seats.
        seat_distance = min(abs(station - seat) for seat in (.071, -.180, -.427))
        free_margin = min(1., max(0., (seat_distance - .020) / .070))
        free_margin *= free_margin * (3. - 2. * free_margin)
        slack = (1. - spread) * free_margin
        lateral_reach = 1. - .48 * slack
        ring = []
        for i in range(36):
            angle = math.tau * i / 36
            q = math.cos(angle)
            edge = abs(q)
            camber = .054 * math.sin(math.pi * edge) * min(1, width / .24)
            fold = .13 * slack * edge ** 1.4 * min(1, width / .25)
            half_depth = min(.0040, width * .18)
            ring.append(V(q * width * lateral_reach,
                          height + camber - fold + half_depth * math.sin(angle),
                          station) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)


def _train_covert(g, root, tip, width, size, normal):
    """Train vane with an exposed rachis and an expanded terminal eyespot region."""
    direction = tip - root
    across = normal.cross(direction).normalized()
    dorsal = direction.cross(across).normalized()
    rings = []
    for t, vane in ((0., .06), (.22, .10), (.52, .27), (.71, .45),
                    (.81, .79), (.90, 1.), (.96, .73), (1., .12)):
        center = root + direction * t + dorsal * (.029 * math.sin(math.pi * t))
        rings.append([
            (center + across * (width * vane * math.cos(i * math.tau / 12))
             + dorsal * (.0023 * lerp(.7, 1., vane) * math.sin(i * math.tau / 12))) * size
            for i in range(12)
        ])
    _closed_rings(g, rings)


def covert_train_elevation(g, p):
    """Support the upper covert fan on its own underlying rectrix tier."""
    size = p["size"]
    elevation = rot((1, 0, 0), math.radians(p["elevation"]))
    g.setup(finish="subsurf_low")
    g.slot("rectrices")
    for i in range(-5, 6):
        q = i / 5.
        angle = q * .68
        root = V(.009 * i, -.025, .015)
        travel = .40 - .075 * abs(q)
        tip = root + travel * V(math.sin(angle), 0, -math.cos(angle))
        _feather(g, elevation @ root, elevation @ tip, .026, .0045, size, rounded=True)
    g.slot("coverts")
    tiers = ((9, .56, .045, .052, 58, .0), (13, .86, .046, .075, 65, .45),
             (17, 1.06, .047, .090, 70, -.18), (18, 1.26, .040, .104, 73, .4))
    for count, radius, width, depth, arc, phase in tiers:
        for i in range(-count, count + 1):
            q = (i + phase) / (count + abs(phase))
            angle = q * math.radians(arc)
            root = V(.0048 * i, depth, -.02 - .007 * abs(q))
            reach = radius * (1. - .17 * abs(q) ** 1.8)
            tip = root + reach * V(math.sin(angle), .011 + .025 * q * q, -math.cos(angle))
            _train_covert(g, elevation @ root, elevation @ tip,
                          width * (1. - .3 * abs(q)), size, elevation @ UP)


def deployable_water_carrying_feather(g, p):
    """An enlarged sandgrouse vane slice with inner coiled and outer fringe regions."""
    size, wet = p["size"], p["wet"]
    g.setup(finish="direct")
    g.slot("shaft")
    g.loft([V(0, 0, z) * size for z in (-.002, .005, .014, .018)],
           [r * size for r in (.0011, .0011, .0008, .00045)], sides=12, density=3)
    for side in (-1, 1):
        for i in range(5):
            start = V(0, .0002, .0023 + i * .0028)
            end = start + V(side * (.0127 - .00032 * i), .0011, .0034)
            mid = start.lerp(end, .56) + V(0, .0004, 0)
            g.slot("barbs")
            g.loft([v * size for v in (start, mid, end)],
                   [r * size for r in (.00042, .00033, .00019)], sides=9, density=2)
            g.slot("barbules")
            for j in range(6):
                fraction = (j + 1) / 7.
                base = start.lerp(end, fraction) + V(0, .00035, 0)
                rise = .0012 + .0018 * wet
                curl_radius = .00043
                if j < 3:
                    path = [base]
                    for k in range(1, 13):
                        t = k / 12
                        coil = math.tau * 1.35 * t
                        bend = V(side * curl_radius * math.sin(coil),
                                 curl_radius * (1. - math.cos(coil)), .0019 * t)
                        unfolded = V(side * .00038 * t, rise * .62 * t, .00041 * t)
                        path.append(base + bend.lerp(unfolded, wet))
                    terminal = V(side * .00020, .00014, .0016).lerp(
                        V(side * .00025, rise * .59, .00058), wet)
                    path.append(path[-1] + terminal)
                else:
                    # Flattened outer fringe flexes toward the cage in the wet pose.
                    path = [base, base + V(side * .0004, wet * .0005, .0012),
                            base + V(side * lerp(.0007, .0001, wet), wet * .0012, .0027),
                            base + V(side * lerp(.0008, -.0011, wet), wet * .0019, .0032)]
                radii = [lerp(.00020, .00011, k / (len(path) - 1)) * size for k in range(len(path))]
                g.loft([point * size for point in path], radii, sides=8, density=1)


_PARTS_2 = [
    Part("individually_lobate_swim_toes", "locomotion", "Foot with independently lobate digits and narrow joint breaks.",
         ["coot", "toe", "swim", "lobate paddle"], {"size": (.45, 2., 1.), "deploy": (0., 1., .87)},
         individually_lobate_swim_toes, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("totipalmate_hallux_swim_web", "locomotion", "Four-toe foot with webbing joining all four toes, including the inner first toe.",
         ["cormorant", "totipalmate", "webbed", "swim"], {"size": (.45, 2., 1.), "splay": (.15, 1., .94)},
         totipalmate_hallux_swim_web, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("multianchor_glide_membrane", "locomotion", "Continuous neck, flank and tail gliding panels.",
         ["colugo", "glide", "patagium", "membrane"], {"size": (.45, 2., 1.), "spread": (.45, 1., 1.)},
         multianchor_glide_membrane, orient="native", host="body", symmetry="center"),
    Part("covert_train_elevation", "aesthetics", "Upper covert train with a separate rectrix support tier.",
         ["peafowl", "train", "display", "coverts", "tail"], {"size": (.45, 2., 1.), "elevation": (0., 83., 76.)},
         covert_train_elevation, orient="native", host="body", symmetry="center", hint={"u": .08, "theta": 90.}),
    Part("deployable_water_carrying_feather", "aesthetics", "Enlarged water-holding feather section built as an open lattice of barbs, with dry and wet arrangements.",
         ["sandgrouse", "barbule", "feather", "water carrying"], {"size": (.45, 2., 1.), "wet": (0., 1., .72)},
         deployable_water_carrying_feather, orient="native", host="body", symmetry="center"),
]


# --------------------------------------------------------------------------
# Equine hoof, segmented xenarthran armor, and suspensory sloth manus parts
# --------------------------------------------------------------------------

def hoof_frog_heel_assembly(g, p):
    """Sole cup with a bearing rim, paired heel buttresses and a central frog."""
    size, cup = p["size"], p["cup"]
    rings = []
    levels = ((.025, .038, .037, -.025), (.003, .051, .055, -.015),
              (-.033, .058, .069, -.008), (-.074, .065, .080, -.002),
              (-.103, .070, .086, .003), (-.114, .068, .084, .004),
              (-.114, .062, .077, .004), (-.105, .054, .068, .004),
              (-.102, .039, .055, .005), (-.100, .021, .032, .010),
              (-.100, .008, .014, .010))
    for n, (y, width, length, z_center) in enumerate(levels):
        ring = []
        for j in range(36):
            angle = math.tau * j / 36
            x, z = math.cos(angle), math.sin(angle)
            heel = max(0., -z) ** 8
            toe_width = 1. + .085 * z
            sole_recess = max(0, n - 6) / 4. * cup * .016
            y_local = y + heel * .013 * min(1., n / 4.) + sole_recess
            ring.append(V(width * x * toe_width, y_local, length * z + z_center) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("keratin")
    _closed_rings(g, rings)
    g.slot("frog")
    g.loft([V(0., y, z) * size for y, z in ((-.090, -.070), (-.100, -.061),
             (-.103, -.040), (-.105, -.018), (-.107, .020), (-.105, .041))],
           [(w * size, d * size) for w, d in ((.016, .009), (.023, .012),
            (.017, .013), (.012, .010), (.006, .007), (.0015, .003))],
           sides=16, density=3, exponent=.70)
    for side in (-1, 1):
        g.loft([V(side * x, y, z) * size for x, y, z in ((.036, -.094, -.068),
                 (.040, -.105, -.061), (.046, -.104, -.043))],
               [(w * size, d * size) for w, d in ((.014, .008), (.014, .010), (.009, .006))],
               sides=14, density=3)


def _armored_panel(g, stations, width, depth, closure, size):
    """Close a hollow cross section along an independent, pre-curved shell plate."""
    rings = []
    curve = .10 + closure * 4.6
    for z, breadth, arch, band_step in stations:
        flex = z * curve
        center_z = math.sin(flex) / curve
        center_y = (math.cos(flex) - 1.) / curve
        ring = []
        for side in (1, -1):
            samples = range(25) if side == 1 else reversed(range(25))
            for i in samples:
                angle = math.pi * (i / 24 - .5) * .94
                x = math.sin(angle) * width * breadth
                y = math.cos(angle) * depth * arch + band_step + side * .0032
                ring.append(V(x, center_y + y * math.cos(flex),
                              center_z + y * math.sin(flex)) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def rolling_trunk_band_armor(g, p):
    """Thoracic and pelvic shields framing three overlapping transverse bands."""
    size, curl = p["size"], p["curl"]
    g.setup(finish="subsurf_low")
    g.slot("shields")
    thoracic = ((.077, 1., 1., -.004), (.095, 1.03, 1., .002), (.123, 1.05, .95, .002),
                (.174, .93, .83, 0.), (.223, .76, .66, 0.), (.252, .52, .50, -.002))
    pelvic = ((-.261, .56, .49, -.002), (-.230, .80, .66, 0.), (-.179, .97, .89, 0.),
              (-.126, 1.05, 1., .003), (-.102, 1.01, 1.01, .007), (-.084, .99, 1., .004))
    for section in (thoracic, pelvic):
        _armored_panel(g, section, .151, .128, curl, size)
    g.slot("belt")
    for offset in (-.060, -.004, .052):
        stations = tuple((offset + z, width, depth, step)
                         for z, width, depth, step in ((-.038, .969, 1.01, .001),
                             (-.031, .999, 1.03, .010), (-.010, 1.02, 1.04, .013),
                             (.017, 1.013, 1.01, .007), (.030, .993, .978, .000),
                             (.038, .972, .965, -.003)))
        _armored_panel(g, stations, .151, .128, curl, size)


def suspensory_hook_manus(g, p):
    """Three long hook tips carried by a narrow climbing manus."""
    size, curl = p["size"], p["curl"]
    g.setup(voxel=.00071 * size, smooth=.26, detail=3.9, slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    g.loft([V(0., y, z) * size for y, z in ((.029, -.015), (.008, -.009),
             (-.014, .001), (-.027, .020), (-.028, .045), (-.028, .058))],
           [(w * size, d * size) for w, d in ((.014, .012), (.018, .015),
            (.020, .015), (.022, .014), (.022, .012), (.018, .010))],
           sides=20, density=3, exponent=.72)
    for i, (x, end_z, radius) in enumerate(((-.016, .067, .027), (0., .072, .030), (.016, .065, .027))):
        shift = .001 * i
        g.slot("skin")
        g.loft([V(x * q, -.026 + shift + y, z) * size for q, y, z in
                ((.81, 0., .039), (.96, 0., .052), (1., .001, .061), (1., .003, end_z))],
               [(w * size, h * size) for w, h in ((.008, .009), (.008, .008),
                (.0068, .006), (.0055, .005))], sides=14, density=3)
        g.slot("keratin")
        points = []
        radii = []
        for j in range(13):
            t = j / 12.
            angle = math.radians(136. + 29. * curl) * t
            y = -.023 + shift + radius * (1. - math.cos(angle))
            z = end_z - .005 + radius * math.sin(angle)
            points.append(V(x + x * .17 * t, y, z) * size)
            radii.append((lerp(.0062, .00064, t ** .80) * size,
                          lerp(.0071, .00068, t ** .84) * size))
        g.loft(points, radii, sides=12, density=2)


_PARTS_3 = [
    Part("hoof_frog_heel_assembly", "locomotion", "Hoof with one concave sole, heel buttresses and central frog.",
         ["horse", "hoof", "frog", "heel", "sole"], {"size": (.45, 2., 1.), "cup": (.25, 1., .67)},
         hoof_frog_heel_assembly, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("rolling_trunk_band_armor", "aesthetics", "Two fixed trunk shields with three overlapping waist bands.",
         ["armadillo", "shield", "shell", "band", "roll"], {"size": (.45, 2., 1.), "curl": (0., 1., .35)},
         rolling_trunk_band_armor, orient="native", host="body", symmetry="center"),
    Part("suspensory_hook_manus", "locomotion", "Suspensory manus with three parallel branch hooks.",
         ["sloth", "manus", "hook", "claw", "hang"], {"size": (.45, 2., 1.), "curl": (.10, 1., .60)},
         suspensory_hook_manus, attach="tip", orient="native", cap="foot", symmetry="pair"),
]


# --------------------------------------------------------------------------
# Additional isolated limb and external contact parts in the native frame
# --------------------------------------------------------------------------

def syndactyl_grooming_toes(g, p):
    """Marsupial digits II and III with one sheath and two free grooming claws."""
    size, flex = p["size"], p["flex"]
    g.setup(voxel=.00037 * size, smooth=.28, detail=3.75,
            slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    g.loft([V(*point) * size for point in ((0., .004, -.010), (0., .001, .002),
             (0., -.002, .014), (0., -.003, .029), (0., -.004, .039))],
           [(w * size, h * size) for w, h in ((.0054, .0045), (.0069, .005),
             (.0071, .0042), (.0069, .0035), (.0058, .0028))],
           sides=18, density=3, exponent=.66)
    for side, offset in ((-1, .003), (1, 0.)):
        x = side * .0040
        bend = .003 + .004 * flex
        g.slot("skin")
        g.loft([V(*point) * size for point in ((x * .54, -.003, .028),
                 (x * .83, -.004, .037 + offset), (x, -.005, .044 + offset),
                 (x, -.003 - bend, .048 + offset))],
               [r * size for r in (.0035, .0035, .0028, .0018)], sides=12, density=3)
        g.slot("keratin")
        g.loft([V(*point) * size for point in ((x, -.004, .042 + offset),
                 (x * 1.04, -.003, .049 + offset), (x * 1.08, -.007, .055 + offset),
                 (x * 1.12, -.009 - bend, .057 + offset))],
               [(w * size, h * size) for w, h in ((.0028, .0021), (.0025, .0018),
                 (.0016, .0014), (.0004, .0005))],
               sides=12, density=3)


def partially_fused_perching_foot(g, p):
    """Kingfisher foot with a joined digit III–IV sleeve and free curled tips."""
    size, curl = p["size"], p["curl"]
    g.setup(voxel=.00042 * size, smooth=.24, detail=4.0, slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    g.oval(V(0., -.003, 0.) * size, V(.0115, .0097, .0140) * size)
    g.loft([V(0, y, z) * size for y, z in ((.003, -.004), (.014, -.007), (.024, -.009))],
           [r * size for r in (.0079, .0084, .0077)], up=V(0, 0, 1), sides=16, density=3)
    for base, mid, tip, radius in (
        ((-.006, -.005, .005), (-.014, -.006, .027), (-.018, -.009, .041), .0036),
        ((.000, -.004, .005), (.002, -.005, .032), (.001, -.007, .055), .0041),
        ((.006, -.004, .005), (.009, -.005, .028), (.016, -.008, .045), .0037),
        ((-.003, -.003, -.005), (-.007, -.004, -.017), (-.009, -.008, -.029), .0035),
    ):
        first, middle, terminal = V(*base), V(*mid), V(*tip)
        terminal.y -= curl * (.009 if terminal.z > 0 else .006)
        reach = (terminal - middle).normalized()
        g.slot("skin")
        g.loft([v * size for v in (first, middle, terminal)],
               [r * radius * size for r in (1.1, 1., .57)], sides=14, density=4)
        g.slot("keratin")
        claw = terminal + reach * .007 + V(0., -.0038, 0.)
        g.loft([v * size for v in (terminal - reach * .003, terminal + reach * .003, claw)],
               [r * radius * size for r in (.75, .60, .14)], sides=11, density=3)
    g.slot("skin")
    g.loft([V(*point) * size for point in ((.003, -.004, .003), (.004, -.005, .014),
             (.005, -.005, .025), (.006, -.005, .032))],
           [(w * size, h * size) for w, h in ((.007, .0047), (.0076, .0039),
             (.0070, .0038), (.0049, .0034))], sides=16, density=3, exponent=.65)


def bark_bracing_rectrix_pair(g, p):
    """Two enlarged load-bearing rectrices with visible tapering shaft ribs."""
    size, brace = p["size"], p["brace"]
    g.setup(finish="subsurf_low")
    g.slot("vane")
    for side in (-1, 1):
        for index, reach in enumerate((.221, .187, .153, .120)):
            root = V(side * (.008 + .008 * index), .012 + .004 * index, .016)
            end = V(side * (.017 + index * .025), -.083 - .094 * brace + .024 * index,
                    -reach * (1. - .10 * brace))
            _feather(g, root, end, .018 - index * .0025, .0047 - index * .0007, size)
        g.slot("shaft")
        root = V(side * .010, .016, .017)
        middle = V(side * .015, -.024 - .064 * brace, -.108)
        tip = V(side * .017, -.083 - .094 * brace, -.221 * (1. - .10 * brace))
        g.loft([v * size for v in (root, middle, tip)],
               [(w * size, h * size) for w, h in ((.0053, .0057), (.0037, .0044), (.0007, .0011))],
               sides=12, density=3)
        g.slot("vane")


def free_climbing_wing_digits(g, p):
    """Hoatzin nestling wrist, shortened pinfeather edge and two free clawed rays."""
    size, grip = p["size"], p["grip"]
    g.setup(voxel=.00062 * size, smooth=.27, detail=4.8,
            slot_finish={"keratin": "subsurf_low", "pinfeathers": "subsurf_low"})
    g.slot("skin")
    g.loft([V(*point) * size for point in ((-.052, .002, -.029), (-.024, -.001, -.018),
             (0., 0., 0.), (.041, -.003, .008), (.060, -.006, -.004))],
           [(w * size, h * size) for w, h in ((.0150, .013), (.019, .013),
             (.024, .014), (.019, .010), (.009, .008))],
           sides=20, density=3, exponent=.76)
    for start, middle, head, size_weight in (
        ((-.004, .001, .005), (.007, .006, .032), (.024, .004, .042), 1.),
        ((.029, -.001, .005), (.056, .001, .019), (.073, -.004, .022), .79),
    ):
        root, mid, end = V(*start), V(*middle), V(*head)
        end.y -= grip * .010
        g.slot("skin")
        g.loft([v * size for v in (root, mid, end)],
               [r * size_weight * size for r in (.0065, .0059, .0042)], sides=14, density=3)
        axis = (end - mid).normalized()
        g.slot("keratin")
        points = (end - axis * .005, end + axis * .006,
                  end + axis * .010 + V(0., -.005, 0.),
                  end + axis * .008 + V(0., -.010 - .006 * grip, 0.))
        g.loft([v * size for v in points],
               [r * size_weight * size for r in (.0047, .0040, .0029, .00065)],
               sides=12, density=3)
    g.slot("pinfeathers")
    for i in range(5):
        root = V(-.039 + .017 * i, .001, -.020 + .002 * i)
        end = root + V(.009 + .003 * i, -.004, -.026 - .003 * i)
        _feather(g, root, end, .0054, .0028, size)


def ventral_brooding_drape(g, p):
    """Abdominal skin fold with a scalloped free rim over the foot platform."""
    size, cover = p["size"], p["cover"]
    g.setup(finish="subsurf_low")
    g.slot("skin")
    rings = []
    for station in (-1., -.88, -.68, -.45, -.21, 0., .21, .45, .68, .88, 1.):
        x = .139 * station
        center = max(0., 1. - station * station) ** .70
        stations = [
            (lerp(.034, .073, center), -.037, .011),
            (.022 + .030 * center, -.010, .019),
            (-.009 - .005 * center, .038 + .054 * center, .018),
            (-.037 - (.014 + .039 * cover) * center, .059 + .063 * center, .010),
            (-.049 - (.018 + .049 * cover) * center, .058 + .057 * center, .006),
        ]
        spread = max(.12, center)
        skin = [V(x, y, z + direction * thick * spread) * size
                for direction, points in ((1, stations), (-1, reversed(stations)))
                for y, z, thick in points]
        rings.append(skin)
    _closed_rings(g, rings)


_PARTS_4 = [
    Part("syndactyl_grooming_toes", "locomotion", "Marsupial grooming toe pair within a shared sheath.",
         ["wallaby", "toes", "grooming", "syndactyl"], {"size": (.45, 2., 1.), "flex": (0., 1., .37)},
         syndactyl_grooming_toes, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("partially_fused_perching_foot", "locomotion", "Perching foot with a partially joined forward toe pair.",
         ["kingfisher", "foot", "perch", "syndactyl"], {"size": (.45, 2., 1.), "curl": (0., 1., .43)},
         partially_fused_perching_foot, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("bark_bracing_rectrix_pair", "locomotion", "Structural tail with two long bark-contact rectrices.",
         ["woodpecker", "rectrix", "tail", "bark", "prop"], {"size": (.45, 2., 1.), "brace": (0., 1., .72)},
         bark_bracing_rectrix_pair, orient="native", host="body", symmetry="center", hint={"u": .08, "theta": 90.}),
    Part("free_climbing_wing_digits", "locomotion", "Nestling wing hand with two free climbing digits.",
         ["hoatzin", "wing", "nestling", "claw"], {"size": (.45, 2., 1.), "grip": (0., 1., .56)},
         free_climbing_wing_digits, orient="native", host="limb", symmetry="pair"),
    Part("ventral_brooding_drape", "aesthetics", "Ventral abdominal fold forming a cover over the feet.",
         ["penguin", "incubation", "brood", "drape"], {"size": (.45, 2., 1.), "cover": (0., 1., .75)},
         ventral_brooding_drape, orient="native", host="body", symmetry="center", hint={"u": .37, "theta": -90.}),
]


# --------------------------------------------------------------------------
# Isolated marsupial, rhinoceros and emu external morphology parts
# --------------------------------------------------------------------------

def ventral_pouch_opening(g, p):
    """Continuous abdominal surface, tract lip and recessed pouch wall."""
    size, opening = p["size"], p["opening"]
    aperture = .019 + .024 * opening
    stations = (
        (.015, .019, .026, 0.), (.015, .065, .092, 0.), (.007, .080, .107, 0.),
        (-.006, .079, .105, 0.), (-.015, .068, .090, .002),
        (-.027, aperture + .020, .068, .002),
        (-.044, aperture + .006, .059, .004),
        (-.046, aperture, .057, .004),
        (-.040, aperture - .004, .054, .005),
        (-.029, aperture + .001, .057, .006),
        (-.017, aperture + .011, .065, .010),
        (-.009, aperture + .004, .058, .010),
        (-.005, aperture * .71, .039, .008), (-.004, .011, .015, .008),
    )
    rings = []
    for index, (y, width, length, shift) in enumerate(stations):
        ring = []
        rim = max(0., 1. - abs(index - 7) * .23)
        for j in range(36):
            angle = math.tau * j / 36
            x, z = math.cos(angle), math.sin(angle)
            lip_roll = rim * (.006 * abs(x) - .003 * z)
            x_lateral = width * x * (1 - .18 * z * z)
            ring.append(V(x_lateral, y + lip_roll, shift + length * z) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)


def ventral_tail_contact_strip(g, p):
    """Tapered tail with a continuous flattened contact arc along the distal underside."""
    size, coil = p["size"], p["coil"]
    rings = []
    center = V(0., 0., .014)
    count = 40
    step = .346 / count
    for index in range(count + 1):
        t = index / count
        angle = .09 + .19 * t + 5.12 * coil * t ** 2.21
        inward = V(0., -math.cos(angle), math.sin(angle))
        radius = lerp(.0153, .0021, t ** .87)
        reveal = min(1., max(0., (t - .46) / .16))
        ring = []
        for j in range(36):
            theta = math.tau * j / 36
            x, q = math.cos(theta), math.sin(theta)
            # The contact arc flattens to a continuous strip inside the coil.
            pad = max(0., (q - .70) / .30)
            contact = q - .13 * reveal * pad * pad
            shoulder = .06 * reveal * math.exp(-((q - .78) / .070) ** 2)
            offset = V(x * radius * (1. + shoulder), 0., 0.)
            ring.append((center + offset + inward * (contact * radius)) * size)
        rings.append(ring)
        midpoint = t + .5 / count
        turn = .09 + .19 * midpoint + 5.12 * coil * midpoint ** 2.21
        center += step * V(0., -math.sin(turn), -math.cos(turn))
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)


def limb_girdle_skin_fold(g, p):
    """One local shoulder skin patch with an overhanging lip and deep adjacent crease."""
    size, stride = p["size"], p["stride"]
    rings = []
    profile = (
        (-.155, -.022), (-.139, -.007), (-.080, .012), (-.047, .030),
        (-.025, .058), (.003, .082), (.022, .082), (.031, .061),
        (.034, .031), (.013, .016), (.010, .005), (.032, -.004),
        (.057, .007), (.089, .013), (.140, .003), (.164, -.016),
        (.159, -.031), (.075, -.040), (-.026, -.040), (-.128, -.037),
    )
    for y, width, strength, curve in ((-.330, .45, .23, .040), (-.280, .66, .52, .022),
                                   (-.203, .89, .77, .001), (-.10, .99, 1., -.021),
                                   (.015, 1., 1.04, -.013), (.125, .94, .91, .013),
                                   (.240, .80, .70, .053), (.337, .55, .46, .091),
                                   (.391, .35, .22, .095)):
        excursion = stride * .13 * max(0., -y + .05)
        ring = [V(x * strength + .031 * math.cos(y * 3.6) + max(0., .03 - z) * excursion,
                  y, z * width + curve + excursion) * size for z, x in profile]
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)


def _emu_axis(t, side, height, split):
    return V(side * (split * t + .006 * t * t),
             (.0045 if side < 0 else .010) * math.sin(math.pi * t) + .003 * t,
             .008 + height * t)


def paired_shaft_contour_feather(g, p):
    """Emu contour feather, with two vane-bearing shafts from the same calamus."""
    size, split = p["size"], p["separation"] * .019
    g.setup(finish="subsurf_low")
    g.slot("calamus")
    g.loft([V(0., y, z) * size for y, z in ((-.002, -.013), (0., -.004), (0., .007), (0., .012))],
           [r * size for r in (.00145, .00212, .00200, .00166)], sides=11, density=2)
    for side, height in ((-1, .091), (1, .104)):
        g.slot("rachis")
        axis = [_emu_axis(i / 10, side, height, split) * size for i in range(11)]
        g.loft(axis, [lerp(.00155, .00027, i / 10) * size for i in range(11)],
               sides=10, density=1)
        g.slot("barbs")
        for j in range(18):
            t = .13 + .81 * j / 17
            start = _emu_axis(t, side, height, split)
            envelope = math.sin(math.pi * (t - .03)) ** .72
            for sign in (-1, 1):
                reach = .016 * envelope * (1 + .12 * sign * side)
                sweep = .0070 + .0036 * (1 - t)
                mid = start + V(sign * reach * .57, .0008 * sign, sweep * .36)
                tip = start + V(sign * reach, .0006 - .0016 * t, sweep)
                g.loft([v * size for v in (start, mid, tip)],
                       [r * size for r in (.00049, .00035, .00011)], sides=8, density=1)


_PARTS_5 = [
    Part("ventral_pouch_opening", "aesthetics", "Abdominal pouch lip and recessed cavity.",
         ["marsupial", "pouch", "marsupium", "abdomen"], {"size": (.45, 2., 1.), "opening": (0., 1., .70)},
         ventral_pouch_opening, orient="native", host="body", symmetry="center", hint={"u": .34, "theta": -90.}),
    Part("ventral_tail_contact_strip", "locomotion", "Tapered prehensile tail with a continuous ventral contact band.",
         ["possum", "tail", "climb", "grip", "prehensile"], {"size": (.45, 2., 1.), "coil": (0., 1., .84)},
         ventral_tail_contact_strip, orient="native", host="body", symmetry="center", hint={"u": .08, "theta": 90.}),
    Part("limb_girdle_skin_fold", "aesthetics", "Shoulder skin patch with a sculpted overhang and flex crease.",
         ["rhinoceros", "skin", "fold", "girdle", "shoulder"], {"size": (.45, 2., 1.), "stride": (-1., 1., .0)},
         limb_girdle_skin_fold, orient="native", host="body", symmetry="pair", hint={"u": .70, "theta": 0.}),
    Part("paired_shaft_contour_feather", "aesthetics", "Double-shaft feather with loose individual vane barbs.",
         ["emu", "feather", "aftershaft", "rachis", "contour"], {"size": (.45, 2., 1.), "separation": (.3, 1., .80)},
         paired_shaft_contour_feather, orient="native", host="body", symmetry="center"),
]


# --------------------------------------------------------------------------
# Isolated climbing, walking and feather contact anatomy parts
# --------------------------------------------------------------------------

def inward_claw_bearing_forefoot(g, p):
    """Anteater forefoot with three inward-curled digits and dorsal stance pads."""
    size, flex = p["size"], p["flex"]
    g.setup(voxel=.0011 * size, smooth=.26, detail=3.9, slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    # Tuck the upper wrist under the shank on a mounted specimen.
    cuff = (0., .021, -.004) if g.seated else (0., .043, -.022)
    wrist = (0., .010, -.004) if g.seated else (0., .013, -.009)
    upper_sections = ((.016, .015), (.031, .024)) if g.seated else ((.025, .023), (.033, .026))
    g.loft([V(*point) * size for point in (cuff, wrist,
             (0., -.023, .007), (0., -.040, .032), (0., -.049, .050))],
           [(w * size, h * size) for w, h in (*upper_sections,
             (.046, .029), (.053, .026), (.038, .021))],
           sides=20, density=3, exponent=.75)
    for x, length, width in ((-.032, .044, .014), (0., .075, .020), (.033, .060, .017)):
        toe = V(x, -.057, .061)
        bend = toe + V(x * .13, -.024, .008)
        root = toe + V(x * .12, -.020 + .010 * flex, -.018)
        g.slot("skin")
        g.loft([v * size for v in (toe - V(0., -.004, .021), toe, bend, root)],
               [r * width * size for r in (1.02, 1.0, .91, .62)], sides=14, density=3)
        tip = root + V(-.36 * length - x * .10, .024 + .017 * flex, -.69 * length)
        mid = root.lerp(tip, .55) + V(0., -.009 - .003 * flex, .002)
        g.slot("keratin")
        g.loft([v * size for v in (bend.lerp(root, .68), root, mid, tip)],
               [(w * width * size, h * width * size) for w, h in
                ((.39, .51), (.51, .58), (.38, .39), (.056, .068))],
               sides=12, density=3)
    g.slot("skin")
    # The lateral fatty pad spans the fourth and reduced, unclawed fifth digit.
    g.loft([V(*point) * size for point in ((.026, -.057, .010),
             (.043, -.065, .035), (.049, -.068, .055))],
           [(w * size, h * size) for w, h in ((.019, .013), (.023, .016), (.017, .013))],
           sides=16, density=3)


def split_axis_bark_grip_foot(g, p):
    """Woodpecker foot with anterior digits II–III and a rotating digit IV."""
    size, bark = p["size"], p["bark"]
    g.setup(voxel=.00056 * size, smooth=.24, detail=4.2, slot_finish={"keratin": "subsurf_low"})
    g.slot("skin")
    ankle = V(0., -.004, -.002)
    g.oval(ankle * size, V(.014, .011, .015) * size)
    g.loft([v * size for v in (ankle, V(0., .019, -.009), V(0., .031, -.013))],
           [r * size for r in (.011, .0115, .010)], sides=16, up=V(0, 0, 1), density=3)
    for x, z, azimuth, length, radius in (
        (-.007, .003, -.28, .049, .0048),
        (.003, .005, .19, .057, .0054),
        (-.006, -.005, -2.83 - .35 * bark, .025, .0037),
        (.007, -.003, 2.63 - .99 * bark, .046, .0048),
    ):
        root = V(x, -.005, z)
        axis = V(math.sin(azimuth), 0., math.cos(azimuth))
        joint = root + axis * length * .55 + V(0., -.004, 0.)
        tip = root + axis * length + V(0., -.011 - .005 * bark, 0.)
        g.slot("skin")
        g.loft([v * size for v in (root, joint, tip)],
               [r * radius * size for r in (1.03, .94, .60)], sides=14, density=3)
        g.slot("keratin")
        g.loft([v * size for v in (tip - axis * .004, tip + axis * .0045,
               tip + axis * .009 + V(0., -.005, 0.), tip + axis * .007 + V(0., -.010, 0.))],
               [r * radius * size for r in (.76, .65, .44, .10)], sides=11, density=3)


def stridulating_wing_feather_pair(g, p):
    """Neighboring male manakin secondaries with one pick and one ridged file."""
    size, phase = p["size"], p["phase"]
    g.setup(finish="subsurf_low")
    g.slot("file_vane")
    file_root = V(0., 0., -.007)
    file_tip = V(.010, .003, .071)
    _feather(g, file_root, file_tip, .010, .0015, size, rounded=True)
    g.slot("file_rachis")
    g.loft([V(*pt) * size for pt in ((0., .000, -.007), (.003, .001, .017),
             (.006, .001, .034), (.009, .003, .056), (.011, .003, .071))],
           [(w * size, h * size) for w, h in ((.0012, .0012), (.0029, .0021),
             (.0042, .0031), (.0040, .0032), (.0015, .0014))], sides=20, density=4)
    g.slot("ridge")
    for i in range(8):
        z = .030 + i * .0035
        x = .006 + i * .00042
        y = .0034 + i * .0001
        points = (V(x - .0034, y - .0023, z), V(x - .002, y + .0004, z),
                  V(x, y + .0016, z), V(x + .0021, y + .0004, z),
                  V(x + .0035, y - .0022, z))
        g.loft([point * size for point in points],
               [r * size for r in (.0004, .0007, .0008, .0007, .0004)],
               sides=9, density=2)
    g.slot("pick_vane")
    pick_root = V(-.018, -.004, -.007)
    pick_end = V(-.011, .002, .059)
    _feather(g, pick_root, pick_end, .009, .0013, size, rounded=True)
    g.slot("pick_rachis")
    strike_z = .039 + .010 * phase
    points = (pick_root, V(-.018, -.002, .017), V(-.016, .001, .036),
              V(-.011, .004, .057), V(-.002, .006, .056), V(.0072 + .0012 * phase, .0046 + .003 * phase**2, strike_z))
    g.loft([v * size for v in points], [r * size for r in (.001, .0015, .0020,
            .0014, .0010, .00050)], sides=12, density=3)


def serrated_primary_leading_edge(g, p):
    """A vane coupon and individually curved, upward tips of leading-edge barbs."""
    size, incline = p["size"], p["incline"]
    g.setup(finish="subsurf_low")
    g.slot("vane")
    rings = []
    for x in (-.020, -.016, -.011, -.005, .002, .008, .014, .020):
        ring = []
        for j in range(26):
            angle = math.tau * j / 26
            chord = (math.cos(angle) + 1.) * .5
            z = -.019 + .023 * chord + .034 * x
            y = .0018 * math.sin(chord * math.pi) + .00067 * math.sin(angle)
            ring.append(V(x, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)
    g.slot("barb_tips")
    for j in range(16):
        x = -.0166 + j * .00214
        reach = .0038 + .0018 * math.sin((j + 1) * math.pi / 17)
        root = V(x, .0011, .003 + .034 * x)
        points = (root - V(0., 0., .0016), root + V(.0006, .00042, reach * .35),
                  root + V(.0015, .0010 * incline, reach * .77),
                  root + V(.0028, .0030 * incline, reach * .92),
                  root + V(.0033, .0040 * incline, reach * .87))
        g.loft([v * size for v in points],
               [(w * size, h * size) for w, h in ((.00047, .00022), (.00037, .00022),
                 (.00031, .00020), (.00021, .00014), (.000075, .000075))],
               sides=9, density=2)


def interlocking_feather_vane_patch(g, p):
    """Enlarged vane patch with distal barb hooks crossing raised proximal rails."""
    size, opening = p["size"], p["opening"]
    gap = .005 + .003 * opening
    g.setup(finish="subsurf_low")
    for side in (-1, 1):
        g.slot("barbs")
        root_x = side * gap
        g.loft([V(root_x, y, z) * size for y, z in ((0., -.021), (0., -.010),
                 (.0002, .006), (0., .019))],
               [(w * size, h * size) for w, h in ((.0012, .0009), (.00112, .0009),
                (.0010, .0008), (.0007, .00065))],
               sides=13, density=3)
        g.slot("proximal_rails" if side > 0 else "distal_hooks")
        for i in range(9):
            z = -.016 + i * .0035
            base = V(root_x - side * .00065, 0., z)
            if side < 0:
                points = (base, base + V(.0032, .0008, .0010),
                          base + V(.0073, .0015, .0023),
                          base + V(.0090, .0012, .0027),
                          base + V(.0093, -.00055, .0026),
                          base + V(.0086, -.00086, .0024))
            else:
                points = (base, base + V(-.0023, -.00038, -.0018),
                          base + V(-.0058, -.00032, -.0041),
                          base + V(-.0070, .00012, -.0051))
            radii = [lerp(.00032, .00012, j / (len(points) - 1)) * size for j in range(len(points))]
            g.loft([v * size for v in points], radii, sides=9, density=2, up=UP)


_PARTS_6 = [
    Part("inward_claw_bearing_forefoot", "locomotion", "Knuckle-bearing forefoot with claws folded inward.",
         ["anteater", "manus", "claw", "knuckle", "stance"], {"size": (.45, 2., 1.), "flex": (0., 1., .65)},
         inward_claw_bearing_forefoot, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("split_axis_bark_grip_foot", "locomotion", "Woodpecker foot with two toes in front and a reversible outer toe.",
         ["woodpecker", "foot", "climb", "zygodactyl", "bark"], {"size": (.45, 2., 1.), "bark": (0., 1., .73)},
         split_axis_bark_grip_foot, attach="tip", orient="native", cap="foot", symmetry="pair"),
    Part("stridulating_wing_feather_pair", "aesthetics", "Bent pick and ridged shaft on two neighboring secondaries.",
         ["manakin", "stridulation", "feather", "wing"], {"size": (.45, 2., 1.), "phase": (-1., 1., .2)},
         stridulating_wing_feather_pair, orient="native", host="limb", symmetry="pair"),
    Part("serrated_primary_leading_edge", "aesthetics", "Owl flight vane with a comb of upturned barb tips.",
         ["owl", "primary", "feather", "serration", "leading"], {"size": (.45, 2., 1.), "incline": (.40, 1.25, 1.)},
         serrated_primary_leading_edge, orient="native", host="limb", symmetry="pair"),
    Part("interlocking_feather_vane_patch", "aesthetics", "Vane patch with complementary hooks and rails between adjacent barbs.",
         ["pigeon", "feather", "barbule", "vane", "hook"], {"size": (.45, 2., 1.), "opening": (0., 1., .1)},
         interlocking_feather_vane_patch, orient="native", host="limb", symmetry="pair"),
]


# --------------------------------------------------------------------------
# Localized defensive, caudal and tarsal external morphology parts
# --------------------------------------------------------------------------

def contractile_defense_skirt(g, p):
    """Rounded dorsal shell envelope turning inward into a continuous ventral rim."""
    size, close = p["size"], p["close"]
    stations = ((.064, .29, .28), (.062, .54, .57), (.048, .80, .80),
                (.025, .96, .96), (-.001, 1., 1.), (-.030, .966, .973),
                (-.053, .858, .941), (-.068, .740, .884),
                (-.074, .680, .831), (-.069, .610, .762),
                (-.056, .550, .703), (-.025, .412, .511), (-.006, .220, .241))
    rings = []
    for index, (y, width, length) in enumerate(stations):
        taper = min(1., max(0., (index - 4) / 4.)) * close
        ring = []
        for j in range(44):
            angle = math.tau * j / 44
            x, z = math.cos(angle), math.sin(angle)
            draw = .11 * taper * (1. - abs(z) * .57)
            ring.append(V(.115 * width * x * (1. - .37 * taper),
                          y + taper * (draw * .24 + .011 * z * z),
                          .152 * length * z * (1. - .26 * taper)) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)
    g.slot("spines")
    for row, (y, width, length, count) in enumerate(((.046, .078, .107, 22),
                                                    (.022, .106, .133, 28),
                                                    (-.004, .116, .151, 30),
                                                    (-.027, .108, .143, 26))):
        for i in range(count):
            angle = (i + row * .29) * math.tau / count
            x, z = math.cos(angle), math.sin(angle)
            point = V(width * x, y, length * z)
            outward = V(x * (.66 + .15 * row), (1.0 - .21 * row), z * .70).normalized()
            sweep = V(.004 * z, .003, -.005)
            reach = .016 + .0032 * math.sin(i * 2.62 + row)
            g.loft([v * size for v in (point - outward * .006, point + outward * (.49 * reach),
                                       point + outward * reach + sweep)],
                   [r * size for r in (.0023, .0017, .00039)], sides=8, density=2)


def posterior_burrow_plug(g, p):
    """Broad caudal pelvis patch with a single uninterrupted rear contact envelope."""
    size, tuck = p["size"], p["tuck"]
    stations = (
        (.100, .108, -.106, .105), (.076, .133, -.126, .135),
        (.034, .155, -.144, .153), (-.013, .169, -.147, .160),
        (-.058, .168, -.141, .151), (-.087, .156, -.120, .134),
        (-.104, .127, -.092, .113), (-.115, .084, -.051, .087),
        (-.120, .034, -.009, .049),
    )
    rings = []
    for z, width, bottom, top in stations:
        ring = []
        lower = tuck * (.022 + .010 * max(0., -z / .12))
        for i in range(38):
            angle = math.tau * i / 38
            x, v = math.cos(angle), math.sin(angle)
            spread = math.copysign(abs(x) ** .73, x)
            edge = math.copysign(abs(v) ** .82, v)
            y = lerp(bottom, top, .5 + .5 * edge)
            y += lower * max(0., -v) ** 1.2 * (abs(x) + .65)
            ring.append(V(width * spread * (1. - .08 * v), y,
                          z + .020 * (1. + v) * abs(x) ** 2.8) * size)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    g.slot("skin")
    _closed_rings(g, rings)


def hollow_quill_rattle(g, p):
    """A distal tail patch with bell-ended quills on slender individual peduncles."""
    size, spread = p["size"], p["spread"]
    g.setup(finish="subsurf_low")
    g.slot("skin")
    g.loft([V(*v) * size for v in ((0., .002, .022), (0., 0., .006),
                                 (0., -.002, -.011), (0., -.004, -.018))],
           [(w * size, h * size) for w, h in ((.015, .013), (.019, .016),
             (.016, .010), (.009, .005))], sides=18, density=3)
    g.slot("quills")
    for i in range(8):
        angle = i * math.tau / 8
        skew = spread * (.19 + .11 * (i % 3))
        root = V(.0085 * math.cos(angle), -.003 + .0062 * math.sin(angle), -.010)
        direction = V(skew * math.cos(angle), skew * math.sin(angle), -1.).normalized()
        across = UP.cross(direction).normalized()
        upright = direction.cross(across).normalized()
        length = .030 + .0033 * (i % 3)
        width = .0039 + .00048 * (i % 3)
        stations = ((-.10, .16), (.03, .18), (.25, .24), (.43, .42),
                    (.58, .76), (.78, 1.), (.98, .89), (1., .82),
                    (.97, .66), (.78, .79), (.62, .55), (.51, .29), (.49, .12))
        rings = []
        for t, radius in stations:
            point = root + direction * (length * t) + upright * (.0035 * t * t)
            rings.append([
                (point + width * radius * (math.cos(j * math.tau / 16) * across
                          + math.sin(j * math.tau / 16) * upright * .87)) * size
                for j in range(16)
            ])
        _closed_rings(g, rings)


def _annular_sheath(g, rings):
    """Join the last inner ring to the outer near-side lip, leaving a real bore."""
    sides = len(rings[0])
    verts = [v for ring in rings for v in ring]
    faces = []
    for i in range(len(rings)):
        next_ring = (i + 1) % len(rings)
        for j in range(sides):
            k = (j + 1) % sides
            faces.append((i * sides + j, i * sides + k, next_ring * sides + k,
                          next_ring * sides + j))
    volume = sum(verts[a].dot(verts[b].cross(verts[c])) + verts[a].dot(verts[c].cross(verts[d]))
                 for a, b, c, d in faces)
    if volume < 0:
        faces = [tuple(reversed(face)) for face in faces]
    g.current._add(verts, faces)


def tarsal_spur_socket(g, p):
    """Caudomedial tarsal socket, bony core and surrounding keratin sheath."""
    size, length = p["size"], p["length"]
    g.setup(finish="subsurf_low")
    g.slot("skin")
    g.loft([V(*pt) * size for pt in ((0., -.041, .005), (0., -.020, .003),
             (.002, .004, .001), (.004, .027, -.001), (.005, .042, -.002))],
           [(w * size, h * size) for w, h in ((.009, .010), (.011, .011),
            (.012, .011), (.011, .010), (.010, .009))],
           sides=16, density=3, up=V(0, 0, 1))
    g.slot("spur_core")
    root = V(-.004, -.011, -.004)
    direction = V(-.78, .10, -.61).normalized()
    across = UP.cross(direction).normalized()
    upright = direction.cross(across).normalized()
    for end, width, height in ((.15, .0067, .0092), (.72, .0038, .0048)):
        start = root + direction * (-.003 if end < .2 else .002)
        tip = root + direction * (.032 * length * end) + upright * (.004 * end)
        g.loft([v * size for v in (start, start.lerp(tip, .6), tip)],
               [(width * k * size, height * k * size) for k in (.80, 1., .27)],
               sides=14, density=3, up=upright)
    g.slot("sheath")
    rings = []
    stations = ((.06, .95), (.15, 1.), (.32, .87), (.58, .71),
                (.81, .47), (1., .17), (1.03, .09), (.96, .045),
                (.57, .43), (.34, .66), (.10, .74), (.062, .72))
    for t, width in stations:
        point = root + direction * (.033 * length * t) + upright * (.008 * t * t)
        rings.append([
            (point + .0072 * width * (math.cos(i * math.tau / 16) * across
                + math.sin(i * math.tau / 16) * upright * 1.06)) * size for i in range(16)
        ])
    _annular_sheath(g, rings)


_PARTS_7 = [
    Part("contractile_defense_skirt", "aesthetics", "Spiny dorsal skirt with a contracting ventral lip.",
         ["hedgehog", "skirt", "spines", "roll"], {"size": (.45, 2., 1.), "close": (0., 1., .74)},
         contractile_defense_skirt, orient="native", host="body", symmetry="center"),
    Part("posterior_burrow_plug", "aesthetics", "Rounded wombat rump shield with a tucked underside.",
         ["wombat", "rump", "caudal", "shield", "burrow"], {"size": (.45, 2., 1.), "tuck": (0., 1., .48)},
         posterior_burrow_plug, orient="native", host="body", symmetry="center", hint={"u": .08, "theta": 90.}),
    Part("hollow_quill_rattle", "aesthetics", "Tail patch with hollow quill bells on independent stalks.",
         ["porcupine", "quill", "rattle", "tail"], {"size": (.45, 2., 1.), "spread": (.15, 1., .68)},
         hollow_quill_rattle, orient="native", host="body", symmetry="center", hint={"u": .06, "theta": 90.}),
    Part("tarsal_spur_socket", "aesthetics", "Tarsal segment with caudomedial spur core and sheath.",
         ["chicken", "fowl", "tarsal", "spur", "sheath"], {"size": (.45, 2., 1.), "length": (.70, 1.25, 1.)},
         tarsal_spur_socket, orient="native", host="limb", symmetry="pair"),
]


def kneecap(g, p):
    """Rounded cap over the front of a knee or elbow, mounted on a limb segment.

    Part frame: +Y points out of the limb, +Z runs down the limb. The broad upper
    end sits over the joint and the cap narrows to a blunt point below it; the
    underside is buried in the limb so the joint stays covered as it bends.
    """
    size, width, projection = p["size"], p["width"], p["projection"]
    g.setup(finish="subsurf_low")
    # Station along the limb: (z, half-width, outward bulge, buried depth).
    stations = ((-.070, .012, .010, .012), (-.064, .036, .022, .018), (-.050, .052, .031, .022),
                (-.030, .060, .035, .024), (-.008, .058, .034, .024), (.014, .048, .030, .022),
                (.034, .034, .023, .019), (.050, .019, .014, .015), (.058, .006, .006, .010))
    rings = []
    for z, half, bulge, depth in stations:
        ring = []
        for i in range(28):
            a = 2 * math.pi * i / 28
            c, s = math.cos(a), math.sin(a)
            # Sink the cap so the limb surface (y = 0) meets it partway up its dome.
            y = (bulge * projection * s if s > 0 else depth * s) - .02
            ring.append(V(half * width * c, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_PARTS_8 = [
    Part("kneecap", "aesthetics", "Rounded kneecap that covers the front of a knee or elbow; mount it on the limb just below the joint.",
         ["kneecap", "patella", "knee", "elbow", "joint", "cap"],
         {"size": (.4, 3., 1.), "width": (.6, 1.5, 1.), "projection": (.3, 1.8, 1.)},
         kneecap, orient="surface", host="limb", symmetry="pair", hint={"u": .56, "theta": 90.}),
]


PARTS = [
    *_PARTS_1,
    *_PARTS_2,
    *_PARTS_3,
    *_PARTS_4,
    *_PARTS_5,
    *_PARTS_6,
    *_PARTS_7,
    *_PARTS_8,
]
TRAITS = {}
