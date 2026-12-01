"""Fantasy, farm and pet parts.

Part of the active library: these families appear in the palette and search
and are available to the AI loop.
"""
from math import copysign, cos, exp, pi, sin, tau
import math

from scipy.interpolate import PchipInterpolator

from .. import Part
from ...kit import BACK, V, smoothstep
from ..research_aesthetics import _closed_sections
from ..research_locomotion import _FootForm, _closed_rings
from ..research_sensory import nose_pad


# --------------------------------------------------------------------------
# Original fantasy parts using biological references for construction details
# --------------------------------------------------------------------------

_SIZE = (.60, 1.60, 1.)


def unicorn_spiral_horn(g, p):
    """A straight horn shaft with one continuous raised helix."""
    g.setup(finish="direct")
    size, length = p["size"], p["length"]
    rings = []
    for i in range(121):
        t = i / 120
        shaft = .029 * (1. - t)**.92 + .00065 + .004 * (1. - smoothstep(.025, .13, t))
        fade = smoothstep(.03, .12, t) * (1. - smoothstep(.83, .99, t))
        ring = []
        for j in range(36):
            a = tau * j / 36
            ridge = (.5 + .5 * cos(a + tau * 5. * t))**4
            r = shaft * (1. + .39 * p["relief"] * fade * ridge)
            ring.append(V(r * cos(a), -.021 + .272 * t * length,
                          r * sin(a) + .042 * t * t * length) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_TAIL_T = (0., .12, .30, .43, .52, .60, .70, .82, .93, 1.)
_TAIL_PROFILE = PchipInterpolator(
    _TAIL_T, ((.017, .015), (.015, .013), (.012, .010), (.020, .011),
              (.049, .012), (.055, .012), (.044, .010), (.031, .008),
              (.014, .004), (.0013, .0010)),
)


def wyvern_tail_spade(g, p):
    """A thick terminal tail vane with a narrow solid shaft and beveled shoulders."""
    g.setup(finish="direct")
    rings = []
    for i in range(61):
        t = i / 60
        half_width, half_depth = _TAIL_PROFILE(t)
        blade = smoothstep(.34, .58, t)
        width = half_width * (1. + (p["spread"] - 1.) * blade)
        curve = p["curve"] * .024 * sin(3.3 * pi * t) * (1. - smoothstep(.37, .52, t))
        shoulder = smoothstep(.32, .60, t) * (1. - smoothstep(.61, .87, t))
        scale_relief = .0019 * smoothstep(.03, .11, t) * (1. - smoothstep(.34, .52, t))
        ring = []
        for j in range(40):
            a = tau * j / 40
            across = cos(a)
            setback = .063 * shoulder * across**2
            keel = .0055 * blade * (1. - smoothstep(.86, 1., t)) * (1. - abs(across))**3
            # Stagger shallow scale relief across the cylindrical stalk.
            offset = .0060 * cos(7. * a + 9. * pi * t)
            scale = scale_relief * (.5 + .5 * cos(tau * ((t + offset) * 17. + .5 * sin(5. * a))))**5
            ring.append(V(curve + (width + scale) * across, -.019 + .225 * t - setback,
                          (half_depth * (1. - .43 * blade * across**2) + keel + scale) * sin(a))
                        * p["size"])
        rings.append(ring)
    _closed_rings(g, rings)


_FRILL_REACH = PchipInterpolator(
    (0., .15, .28, .45, .62, .81, 1.),
    (.194, .139, .175, .127, .148, .095, .122),
)
_FRILL_RIBS = (0., .28, .62, 1.)


def dragon_cheek_frill(g, p):
    """Sweep a continuous folded web from a narrow cheek mounting edge."""
    g.setup(finish="direct")
    size, spread = p["size"], p["spread"]
    columns, rows = 49, 31
    area = columns * rows
    points, quads = [], []
    for side in (1., -1.):
        for row in range(rows):
            travel = row / (rows - 1)
            opening = 1. + (spread - 1.) * smoothstep(.04, .86, travel)
            for col in range(columns):
                fan = col / (columns - 1)
                root_x = .038 - .068 * fan
                edge_x = .104 - .194 * fan
                x = (root_x + travel * (edge_x - root_x)) * opening
                reach = float(_FRILL_REACH(fan)) * (.75 + .25 * spread)
                y = -.018 + travel * reach
                ribbed = sum((1. - smoothstep(.005, .101, abs(fan - rib))) for rib in _FRILL_RIBS)
                ridge = .007 * ribbed * (1. - smoothstep(.89, 1., travel))
                rim = .21 + .79 * smoothstep(0., .058, min(travel, 1. - travel, fan, 1. - fan))
                thickness = (.0035 + .005 * (1. - smoothstep(0., .22, travel)) + ridge) * rim
                camber = -.040 * y - .16 * x * x
                points.append(V(x, y, camber + side * thickness) * size)
    for row in range(rows - 1):
        for col in range(columns - 1):
            i = row * columns + col
            quad = (i, i + columns, i + columns + 1, i + 1)
            quads.append(quad)
            quads.append(tuple(index + area for index in reversed(quad)))
    perimeter = [
        *range(columns - 1, -1, -1),
        *range(columns, area, columns),
        *range(area - columns + 1, area),
        *range(area - columns - 1, columns - 1, -columns),
    ]
    for i, first in enumerate(perimeter):
        second = perimeter[(i + 1) % len(perimeter)]
        quads.append((second, first, first + area, second + area))
    g.current._add(points, quads)


_PARTS_1 = [
    Part("unicorn_spiral_horn", "aesthetics", "Single tapered forehead horn with one raised spiral.",
         ["unicorn", "alicorn", "helical horn", "fantasy"], {"size": _SIZE, "length": (.68, 1.40, 1.),
                                                             "relief": (.25, 1.20, 1.)},
         unicorn_spiral_horn, symmetry="center", hint={"u": .91, "theta": 90.}),
    Part("wyvern_tail_spade", "aesthetics", "Pointed spade-shaped tail tip with an integrated tapered stalk.",
         ["wyvern", "dragon", "tail tip", "tail vane", "spade"], {"size": _SIZE, "spread": (.65, 1.35, 1.),
                                                                "curve": (-1., 1., .85)},
         wyvern_tail_spade, attach="tip", symmetry="center"),
    Part("dragon_cheek_frill", "aesthetics", "One small swept cheek membrane with radial relief and a single fleshy root.",
         ["dragon", "wyvern", "cheek", "webbed ear", "frill"], {"size": _SIZE, "spread": (.52, 1.25, 1.)},
         dragon_cheek_frill, mirror=True, symmetry="pair", hint={"u": .84, "theta": 30.}),
]
_TRAITS_1 = {
    "unicorn_spiral_horn": {"function": "display", "construction": "rigid"},
    "wyvern_tail_spade": {"function": "display", "construction": "rigid"},
    "dragon_cheek_frill": {"function": "display", "construction": "deformable"},
}


# --------------------------------------------------------------------------
# Farm-animal surface fixtures in metres, with +Y up and +Z toward the muzzle
# --------------------------------------------------------------------------

ANGLES = tuple(math.tau * index / 32 for index in range(32))


def _rounded_stations(stations):
    """Sample the section profile densely before voxel finishing and carving."""
    last = len(stations) - 1
    curve = PchipInterpolator(range(len(stations)), stations, axis=0)
    return curve([i / 4 for i in range(4 * last + 1)])


def suid_rostral_disc(g, p):
    """Low oval rooting surface with two forward-facing blind recesses."""
    size, width, flare = (p[name] for name in ("size", "width", "flare"))
    g.setup(voxel=.0013 * size, detail=2.8, smooth=.68)
    rings = []
    for z, w, h, raised in _rounded_stations(((-.025, .040, .027, -.006), (-.020, .047, .032, -.005),
                                               (-.009, .050, .035, -.003), (.009, .060, .038, -.001),
                                               (.021, .064, .039, 0.), (.028, .060, .036, .001),
                                               (.0305, .051, .029, .001), (.032, .028, .018, .002),
                                               (.0325, .004, .004, .002))):
        ring = []
        for angle in ANGLES:
            across, up = math.cos(angle), math.sin(angle)
            x, y = w * across * (1. + .085 * up), h * up
            lower_midline = .0055 * max(0., -up)**2 * math.exp(-(x / .017)**2)
            lower_midline *= min(1., max(0., (z + .008) / .029))
            ring.append(V(x * width, raised + y + lower_midline, z + .15 * y - .85 * x * x) * size)
        rings.append(ring)
    _closed_rings(g, rings)

    for side in (-1., 1.):
        g.cut_loft([V(side * x * width, y, z) * size for x, y, z in
                    ((.025, .003, .009), (.027, .002, .014), (.029, .002, .024),
                     (.031, .002, .035), (.033, .002, .046))],
                   [(w * flare * size, h * flare * size) for w, h in
                    ((.0017, .002), (.0048, .0062), (.0072, .010), (.0102, .014), (.0107, .014))],
                   sides=24, density=3, up=V(side * .39, 1., 0.))


def bovine_four_quarter_udder(g, p):
    """One suspended body with a shallow median cleft and four seated teats."""
    size, fullness, teat_length = (p[name] for name in ("size", "fullness", "teat_length"))
    g.setup(voxel=.0031 * size, detail=2.9, smooth=.72)
    rings = []
    for y, width, depth, center_z in _rounded_stations((
            (.032, .095, .148, .014), (.016, .131, .184, .019),
            (-.018, .153, .199, .009), (-.059, .157, .184, -.007),
            (-.095, .141, .154, -.016), (-.123, .111, .114, -.018),
            (-.142, .069, .070, -.018), (-.151, .005, .008, -.018))):
        ring = []
        for angle in ANGLES:
            across, fore = math.cos(angle), math.sin(angle)
            x, z = width * across * (1. - .10 * fore), depth * fore
            cleft = math.exp(-(x / .034) ** 2) * min(1., max(0., (-y - .020) / .075))
            # The median groove continues up the rear face between the hind quarters.
            rear_cleft = .019 * math.exp(-(x / .025)**2) * max(0., -fore)**5
            rear_cleft *= min(1., max(0., (.031 - y) / .043))
            ring.append(V(x, (y + .012 * cleft * (1. - 2.5 * z) + .105 * z) * fullness,
                          center_z + z + rear_cleft) * size)
        rings.append(ring)
    _closed_rings(g, rings)

    for side in (-1., 1.):
        for x, y, z, radius, length, rake in ((.082, -.099, .065, .015, .065, .012),
                                               (.068, -.116, -.091, .014, .062, -.007)):
            points = [V(side * (x + .007 * t), y * fullness - length * teat_length * t,
                        z + rake * t) * size for t in (-.13, .12, .42, .78, 1.)]
            g.loft(points, [radius * size * scale for scale in (1.35, 1.05, .88, .76, .55)],
                   sides=18, up=BACK, density=3)


# Each peak has a closely spaced leading shoulder and a raked trailing edge.
# The broad blade after the fifth point overhangs the posterior attachment.
COMB_PROFILE = (
    (.060, -.004, .004, .0023), (.056, -.006, .014, .0036),
    (.049, -.009, .026, .0045), (.044, -.011, .038, .0044),
    (.040, -.012, .022, .0055), (.034, -.014, .025, .0055),
    (.030, -.016, .055, .0052), (.026, -.017, .049, .0057),
    (.021, -.018, .033, .0066), (.016, -.018, .034, .0068),
    (.011, -.019, .064, .0062), (.006, -.019, .058, .0067),
    (.001, -.019, .039, .0075), (-.005, -.019, .041, .0076),
    (-.011, -.019, .067, .0069), (-.016, -.018, .061, .0073),
    (-.021, -.016, .042, .0077), (-.026, -.015, .043, .0078),
    (-.032, -.013, .059, .0074), (-.038, -.010, .052, .0075),
    (-.045, -.004, .038, .0078), (-.054, .007, .035, .0070),
    (-.062, .014, .030, .0058), (-.070, .017, .023, .0039),
    (-.075, .018, .020, .0018),
)


def chicken_single_comb(g, p):
    """Fleshy midline sheet, with five points and one broad trailing blade."""
    size, height, cant = (p[name] for name in ("size", "height", "cant"))
    g.setup(finish="subsurf_low")
    rings = []
    for z, root, edge, thickness in COMB_PROFILE:
        ring = []
        for angle in ANGLES[::2]:
            side, level = math.cos(angle), (1. + math.sin(angle)) * .5
            y = root + level * (edge - root)
            if y > 0.:
                y *= height
            x = side * thickness * (1.10 - .58 * level) + cant * .014 * level * level
            ring.append(V(x, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def chicken_paired_wattles(g, p):
    """Two hanging lateral skin lobes with a persistent medial cleft."""
    size, drop, splay = (p[name] for name in ("size", "drop", "splay"))
    g.setup(finish="subsurf_low")
    for side in (-1., 1.):
        rings = []
        for y, x, z, thickness, length in ((.014, .013, .007, .0034, .011),
                                             (.004, .014, .009, .0046, .020),
                                             (-.012, .016, .012, .0051, .025),
                                             (-.032, .018, .016, .0050, .026),
                                             (-.050, .019, .020, .0047, .023),
                                             (-.064, .018, .024, .0040, .017),
                                             (-.074, .017, .026, .0031, .010),
                                             (-.079, .016, .025, .0016, .0034)):
            drift = splay * .010 * (max(0., -y) / .079) ** 1.6
            ring = []
            for angle in ANGLES[::2]:
                across, fore = math.cos(angle), math.sin(angle)
                ring.append(V(side * (x + drift + thickness * across + .18 * length * fore),
                              min(y, 0.) * drop + max(y, 0.), z + length * fore) * size)
            rings.append(ring)
        _closed_rings(g, rings)


SIZE = (.60, 1.65, 1.)
_PARTS_2 = [
    Part("suid_rostral_disc", "sensory", "Terminal rooting pad with a turned oval rim and two recessed nostrils.",
         ["pig", "boar", "suid", "rooting disc", "nose", "nostrils"],
         {"size": SIZE, "width": (.82, 1.22, 1.), "flare": (.68, 1.20, 1.)},
         suid_rostral_disc, orient="native", symmetry="center", hint={"u": .98, "theta": -90.}),
    Part("bovine_four_quarter_udder", "feeding", "Ventral bovine udder with a median cleft and four continuous teat roots.",
         ["cattle", "cow", "udder", "mammary", "teats"],
         {"size": SIZE, "fullness": (.85, 1.22, 1.), "teat_length": (.72, 1.28, 1.)},
         bovine_four_quarter_udder, orient="native", symmetry="center", hint={"u": .23, "theta": -90.}),
    Part("chicken_single_comb", "aesthetics", "Five-point single comb on a fleshy midline blade with a free posterior end.",
         ["chicken", "rooster", "cockscomb", "single comb", "fleshy crest"],
         {"size": SIZE, "height": (.65, 1.28, 1.), "cant": (-.8, .8, .12)},
         chicken_single_comb, orient="native", symmetry="center", hint={"u": .94, "theta": 90.}),
    Part("chicken_paired_wattles", "aesthetics", "Two pendant cutaneous lobes with independent jaw-side seats and a medial cleft.",
         ["chicken", "rooster", "wattles", "throat", "cutaneous lobes"],
         {"size": SIZE, "drop": (.68, 1.28, 1.), "splay": (-.40, 1., 0.)},
         chicken_paired_wattles, orient="native", symmetry="center", hint={"u": .94, "theta": -90.}),
]
_TRAITS_2 = {
    "suid_rostral_disc": {"function": "sense", "construction": "deformable"},
    "bovine_four_quarter_udder": {"function": "feed", "construction": "deformable"},
    "chicken_single_comb": {"function": "display", "construction": "deformable"},
    "chicken_paired_wattles": {"function": "display", "construction": "deformable"},
}


# --------------------------------------------------------------------------
# External pet anatomy fixtures in the native +Y up, +Z forward frame
# --------------------------------------------------------------------------

SIZE_2 = (.65, 1.65, 1.)
FRONT = {"u": .85, "theta": -90.}


def square_stop_canine_muzzle(g, p):
    """Moderately stepped foreface, straight bridge and a closed lip seam."""
    size, reach, stop = p["size"], p["reach"], p["stop"]
    positions = (-.091, -.076, -.048, -.020, .008, .027, .047, .069,
                 .106, .151, .192, .217, .233, .244, .248)
    # Half width, dorsal height and ventral height from the forehead seat
    # to the squared-off tip. More width is preserved at the end than in a fox.
    profile = PchipInterpolator(positions, (
        (.022, .055, -.027), (.052, .092, -.059), (.083, .108, -.085),
        (.091, .105, -.094), (.091, .090, -.092), (.089, .068, -.085),
        (.084, .049, -.079), (.080, .041, -.073), (.075, .039, -.068),
        (.070, .037, -.063), (.067, .034, -.058), (.064, .030, -.055),
        (.057, .025, -.051), (.038, .013, -.041), (.014, -.001, -.027),
    ))
    g.setup(finish="direct", slot_finish={"rhinarium": "subsurf"})
    g.slot("skin")
    rings = []
    for z in [*(positions[0] + (.229 - positions[0]) * k / 46 for k in range(47)),
              .233, .237, .241, .244, .246, .248]:
        width, top, bottom = profile(z)
        top += (stop - 1) * .038 * (1 - smoothstep(.002, .072, z))
        collar = smoothstep(-.030, .027, z)
        center, height = (top + bottom) / 2, (top - bottom) / 2
        outline = []
        for j in range(68):
            a = pi / 2 - 2 * pi * j / 68
            x = width * copysign(abs(cos(a)) ** .71, cos(a))
            y = center + height * copysign(abs(sin(a)) ** .72, sin(a))
            lip_line = -.029 - .021 * exp(-((z - .011) / .067) ** 2)
            slit = exp(-((y - lip_line) / .007) ** 2)
            side = smoothstep(.34, .87, abs(x) / width)
            corner = 1 - smoothstep(.205, .243, z)
            x *= 1 - .16 * collar * slit * side * corner
            depth = z * (reach if z > 0 else 1)
            outline.append((x, y, depth))
        rings.append(outline)
    _closed_sections(g, rings, (0, .013, -.095), (0, -.013, .249 * reach), size)

    # Shape the separate, seated rhinarium with the catalog's rimmed nares.
    start = len(g.prims)
    nose_pad(g, {"size": .55 * size, "projection": .32})
    g.setup(finish="direct")
    for primitive in g.prims[start:]:
        primitive.slot = "rhinarium"
        for vertex in primitive.v:
            vertex.y = .70 * vertex.y + .014 * size
            vertex.z = .77 * vertex.z + .227 * reach * size


def pendulous_folded_pinna(g, p):
    """One +X ear rolls over its root into a draped cartilage sheet."""
    size, fall, inturn = p["size"], p["fall"], p["inturn"]
    # X, Y and Z of the midsurface, half width along Z, shell half thickness.
    stations = (
        (-.031, -.001, -.002, .014, .010), (-.018, .006, -.003, .028, .014),
        (.002, .014, -.003, .039, .014), (.024, .013, -.004, .044, .012),
        (.045, .001, -.007, .050, .009), (.054, -.028, -.009, .055, .007),
        (.054, -.064, -.010, .060, .006), (.051, -.104, -.010, .063, .005),
        (.047, -.147, -.008, .059, .004), (.044, -.183, -.003, .051, .0037),
        (.041, -.208, .001, .035, .0034), (.039, -.221, .003, .024, .0028),
        (.037, -.227, .004, .011, .0021), (.037, -.229, .004, .003, .0011),
    )
    centerline = PchipInterpolator(range(len(stations)), stations)
    limit = len(stations) - 1
    rings = []
    for step in range(50):
        t = limit * step / 49
        x, y, z, w, thickness = centerline(t)
        dx, dy, _, _, _ = centerline(min(limit, t + .04)) - centerline(max(0., t - .04))
        nx, ny = dy / (dx * dx + dy * dy) ** .5, -dx / (dx * dx + dy * dy) ** .5
        drape = smoothstep(3, 7, t) * min(1., (w / .052) ** 2)
        cup = sin(pi * t / limit)
        ring = []
        for j in range(36):
            a = -2 * pi * j / 36
            across = cos(a)
            roll = .018 * inturn * drape * max(0., across) ** 2
            bend = .013 * drape * across ** 2 + roll
            ring.append((x - bend + nx * thickness * sin(a),
                         y * (1 + (fall - 1) * smoothstep(3, limit, t)) + ny * thickness * sin(a),
                         z + w * across + .003 * cup * sin(a)))
        rings.append(ring)
    g.setup(finish="direct")
    _closed_sections(g, rings, (-.035, -.002, -.002),
                     (.037, -.230 * fall, .004), size)


def bilateral_mystacial_pads(g, p):
    """Paired mystacial lobe fields and their recessed vibrissal seats."""
    size, fullness, relief = p["size"], p["fullness"], p["relief"]
    seats = ((.035, -.001), (.051, .004), (.068, .010), (.084, .018),
             (.041, -.016), (.060, -.012), (.078, -.005), (.089, .004),
             (.036, -.030), (.054, -.029), (.071, -.022), (.084, -.013),
             (.045, -.041), (.063, -.036), (.079, -.027))

    def front(x, y, radius):
        lateral = abs(x)
        lobe = exp(-(((lateral - .044) / .043) ** 2 + ((y + .014 - .12 * lateral) / .038) ** 2))
        cleft = exp(-((x / .011) ** 2 + ((y + .022) / .041) ** 2))
        follicles = sum(exp(-(((lateral - sx) / .0039) ** 2 + ((y - sy) / .0034) ** 2))
                        for sx, sy in seats)
        return .004 + max(0, 1 - radius ** 3) ** .53 * (
            .012 + .035 * fullness * lobe - .008 * cleft - .0047 * relief * follicles
        )

    # Rear mounting plane and free anterior surface share the same border.
    rings = []
    angles = [pi / 2 - 2 * pi * i / 152 for i in range(152)]
    for radius, depth in ((.38, -.040), (.74, -.034), (.93, -.022), (.99, -.012), (1.003, -.004)):
        rings.append([(.111 * radius * cos(a), .064 * radius * sin(a) - .008, depth)
                      for a in angles])
    for step in range(48, 0, -1):
        radius = step / 48
        ring = []
        for a in angles:
            x = .111 * radius * cos(a)
            y = .064 * radius * sin(a) - .008
            ring.append((x, y, front(x, y, radius)))
        rings.append(ring)
    g.setup(finish="direct")
    g.slot("skin")
    _closed_sections(g, rings, (0, -.008, -.043), (0, -.008, front(0, -.008, 0)), size)


def elongate_lagomorph_hindfoot(g, p):
    """Four low toes sit at the end of a long fur-covered metatarsus."""
    size, length, spread = p["size"], p["length"], p["spread"]
    sections = (
        (-.070, .011, .011, -.036, -.065, .003, 0., 0.),
        (-.061, .024, .026, -.020, -.076, .003, 0., 0.),
        (-.046, .036, .039, -.007, -.083, .003, 0., 0.),
        (-.024, .040, .043, .001, -.086, .002, 0., 0.),
        (.006, .043, .045, -.004, -.088, 0., 0., 0.),
        (.035, .040, .043, -.010, -.089, 0., 0., 0.),
        (.067, .040, .044, -.020, -.090, .001, 0., 0.),
        (.102, .043, .046, -.026, -.091, .002, 0., 0.),
        (.145, .047, .050, -.032, -.092, .004, 0., .001),
        (.183, .054, .055, -.041, -.093, -.008, 0., .003),
        (.235, .058, .055, -.048, -.091, -.014, 0., .004),
    )
    form = _FootForm(sections, 4, ankle=(2, 5))
    if g.seated:
        form.cuff(-.004, .020, .021, .021, .001)
    else:
        form.cuff(-.011, .034, .035, .025, .002)
    # Native +X limb has medial digit II toward -X, with open spacing at tips.
    for i, (x, z) in enumerate(zip((-.048, -.016, .017, .046), (.276, .295, .290, .263))):
        root = form.toe(i)
        start = form.center(root)
        end = V(x * spread, -.075, z)
        blocks = ((.18, .0140, .0190), (.42, .0141, .0183), (.64, .0131, .0162),
                  (.83, .0110, .0133), (.95, .0080, .0095), (1., .0033, .0048))
        form.digit(root, [(start.lerp(end, t), width, height) for t, width, height in blocks])
    for vertex in form.vertices:
        vertex.z += (length - 1) * max(0, vertex.z - .040)
    g.setup(finish="sculpt")
    g.slot("skin")
    form.emit(g, size)


_PARTS_3 = [
    Part("square_stop_canine_muzzle", "feeding",
         "Straight canine bridge with a defined stop, closed lip commissure and square nose.",
         ["dog", "beagle", "canine", "snout", "stop", "lips"],
         {"size": SIZE_2, "reach": (.79, 1.25, 1.), "stop": (.76, 1.28, 1.)},
         square_stop_canine_muzzle, orient="native", hint=FRONT, symmetry="center"),
    Part("pendulous_folded_pinna", "sensory",
         "A low ear root rolls outward into a close-hanging, rounded cartilage flap.",
         ["beagle", "hound", "dog", "drooping", "floppy", "ear"],
         {"size": SIZE_2, "fall": (.80, 1.25, 1.), "inturn": (.60, 1.4, 1.)},
         pendulous_folded_pinna, orient="native", mirror=True, hint={"u": .87, "theta": 0.},
         symmetry="pair"),
    Part("bilateral_mystacial_pads", "sensory",
         "Paired cat whisker beds with a shallow midline furrow and staggered follicle seats.",
         ["cat", "feline", "whisker", "vibrissae", "upper lip"],
         {"size": SIZE_2, "fullness": (.74, 1.24, 1.), "relief": (.40, 1.22, 1.)},
         bilateral_mystacial_pads, orient="native", hint=FRONT, symmetry="center"),
    Part("elongate_lagomorph_hindfoot", "locomotion",
         "Elongated low hind foot with a continuous plantar surface and four distal toes.",
         ["rabbit", "lagomorph", "hind paw", "metatarsal", "toe"],
         {"size": SIZE_2, "length": (.85, 1.23, 1.), "spread": (.92, 1.15, 1.)},
         elongate_lagomorph_hindfoot, attach="tip", orient="native", cap="foot", symmetry="pair"),
]

_TRAITS_3 = {
    "square_stop_canine_muzzle": {
        "shape": "straight blunt canine rostrum with stop, lip commissure and paired nares",
        "construction": "deformable",
    },
    "pendulous_folded_pinna": {
        "shape": "rolled ear root and thin rounded hanging pinna",
        "construction": "deformable",
    },
    "bilateral_mystacial_pads": {
        "shape": "continuous shallow cheek seat with paired lobes and staggered ostia",
        "construction": "deformable",
    },
    "elongate_lagomorph_hindfoot": {
        "shape": "long low fur-covered metatarsal body and four terminal toes",
        "construction": "deformable",
        "function": "support",
    },
}


PARTS = [
    *_PARTS_1,
    *_PARTS_2,
    *_PARTS_3,
]
TRAITS = {
    **_TRAITS_1,
    **_TRAITS_2,
    **_TRAITS_3,
}
