"""Fin, fluke and other aquatic parts.

Part of the active library: these families appear in the palette and search
and are available to the AI loop.
"""
from math import atan2, cos, exp, pi, radians, sin, sqrt, tan, tau

from mathutils import Matrix
from scipy.interpolate import PchipInterpolator

from .. import Part
from ...kit import RIGHT, UP, V, lerp, smoothstep
from ..pilots import _foil_ring
from ..research_locomotion import _closed_rings


# --------------------------------------------------------------------------
# Aquatic anatomy studies in metres, with +Y dorsal and +Z rostral
# --------------------------------------------------------------------------

# The three nautilus parts share the aperture at the origin. The numerical
# cross sections belong to the shell; the moving parts use them for clearance.
_NAUTILUS_WHORL = (
    (0., .019, .0014, .004), (.065, .031, .0013, .009),
    (.16, .045, .0011, .017), (.25, .066, .001, .026),
    (.38, .064, .0008, .030), (.52, .075, .0008, .034),
    (.65, .089, .0009, .039), (.75, .106, .0011, .044),
    (.86, .120, .0015, .048), (1., .127, .0038, .054),
)
_NAUTILUS_PROFILE = PchipInterpolator([t for t, *_ in _NAUTILUS_WHORL],
                                      [values for _, *values in _NAUTILUS_WHORL])
_NAUTILUS_APERTURE_ANGLE = .47
_NAUTILUS_APERTURE_HINT = {"u": 1., "theta": 90.}
_NAUTILUS_DEPLOYMENT = (0., 1., .85)
_NAUTILUS_CENTER_RADIUS = (_NAUTILUS_WHORL[-1][1] + _NAUTILUS_WHORL[-1][2]) / 2
_NAUTILUS_OUT = V(0, sin(_NAUTILUS_APERTURE_ANGLE), cos(_NAUTILUS_APERTURE_ANGLE))


def _nautilus_chamber_point(t, lateral, outward, hollow):
    """Sample a chamber cross section in its curved aperture frame."""
    outer, inner, width = _NAUTILUS_PROFILE(t)
    angle = _NAUTILUS_APERTURE_ANGLE - (1 - t) * tau
    radius = (outer + inner) / 2
    depth = (outer - inner) / 2 - hollow
    center_y = _NAUTILUS_CENTER_RADIUS * cos(_NAUTILUS_APERTURE_ANGLE)
    center_z = -_NAUTILUS_CENTER_RADIUS * sin(_NAUTILUS_APERTURE_ANGLE)
    flare = smoothstep(.86, 1., t)
    radial = radius + depth * outward
    # The peristome advances along the lateral cheeks. The older whorl
    # overhangs the middle of the dorsal margin.
    lifted = .036 * flare * max(0., -outward)**.6 * abs(lateral)**.85
    advanced = .025 * flare * lateral**2
    return V((width - hollow) * lateral, center_y - radial * cos(angle) + lifted,
             center_z + radial * sin(angle) + advanced)


def nautilus_coiled_shell(g, p):
    """An expanding whorl with a turned aperture lip and a blind living chamber."""
    size = p["size"]
    g.setup(finish="direct")

    def ring(t, hollow=0.):
        return [_nautilus_chamber_point(t, sin(a), cos(a), hollow) * size
                for a in (tau * j / 48 for j in range(48))]

    # Coarse side envelope from PRI 70573. Interior cross sections are inferred.
    exterior = [ring(i / 140) for i in range(141)]
    # Reverse the inner skin so the aperture is a true opening. Finish in a
    # rounded blind end, leaving the older internal chamber walls unmodeled.
    rim = [ring(1, .001), ring(1, .003)]
    cavity = [ring(t, .0042) for t in (1 - i * .004 for i in range(1, 61))]
    end = cavity[-1]
    center = sum(end, V(0, 0, 0)) / len(end)
    end = [center.lerp(vertex, .36) + V(0, 0, -.003) * size for vertex in end]
    _closed_rings(g, exterior + rim + cavity + [end])


def nautilus_protective_hood(g, p):
    """Sculpt the muscular cover from a seated margin to a draped forward flap."""
    size, deploy = p["size"], p["deployment"]
    g.setup(finish="subsurf_low")
    reference_normal = _NAUTILUS_OUT.lerp(UP, smoothstep(0., 1., deploy)).normalized()
    outline = []
    for j in range(48):
        a = tau * j / 48
        lateral, outward = sin(a), cos(a)
        closed = _nautilus_chamber_point(1., lateral, outward, .0007) + _NAUTILUS_OUT * .0012
        # A broad two-sided free margin, which sags beyond the dorsal root.
        width = .044 - .006 * outward
        y = .041 - .030 * outward - .004 * lateral**2
        z = .024 + .045 * outward + .006 * lateral**2
        emerged = V(width * lateral, y, z)
        outline.append(closed.lerp(emerged, deploy))

    center = sum(outline, V(0, 0, 0)) / len(outline)
    rings = []
    for fraction, surface_offset in ((.12, -.007), (.57, -.006), (.88, -.004), (.983, -.0019),
                                     (1., .0005), (.982, .0025), (.88, .005),
                                     (.59, .008), (.31, .008), (.10, .008)):
        ring = []
        for vertex in outline:
            point = center.lerp(vertex, fraction)
            crease = .003 * exp(-(point.x / .008)**2) * (1 - fraction**2)
            dorsal_face = smoothstep(-.003, .005, surface_offset)
            crease *= dorsal_face
            # In the emerged pose, the posterior hood forms a muscular
            # saddle continuous with the soft head beneath its free flap.
            root_fullness = deploy * exp(-((point.z - .011) / .029)**2 - (point.x / .031)**2)
            thickness = root_fullness * lerp(-.008, .003, dorsal_face) * (1 - fraction**3)
            ring.append((point + reference_normal * (surface_offset + thickness - crease)) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def nautilus_digital_tentacles(g, p):
    """Route each annular sheath within the chamber until its cirrus is clear."""
    size, deploy = p["size"], p["deployment"]
    advance = deploy**1.65
    g.setup(finish="direct")
    for side in (-1, 1):
        for i in range(18):
            a = lerp(-1.15, 1.40, i / 17)
            lateral = side * (.18 + .39 * cos(a))
            outward = .30 + .36 * sin(a)

            def center(t):
                return _nautilus_chamber_point(t, lateral, outward, .0042)

            root = center(lerp(.908, .950, advance))
            neck = center(lerp(.934, .982, advance))
            throat = center(lerp(.953, 1., advance))
            throat += (_NAUTILUS_OUT * .025 - UP * .008) * advance
            g.loft([point * size for point in (root, neck, throat)],
                   [size * r for r in (.0025, .0019, .0012)], sides=10, density=2)

            reach = (.019 + .031 * (.5 + .5 * sin(i * 3.11 + side))) * advance
            forward = _NAUTILUS_OUT.lerp(V(0, -.20, 1), deploy).normalized()
            splay = V(side * (.18 + .24 * cos(a)), -.10 - .18 * sin(a), 0)
            anchor = throat.lerp(neck, .16)
            middle = throat + forward * (reach * .48 - .0013) + splay * (reach * .30)
            tip = throat + forward * (reach - .0005) + splay * reach
            tip.y += .12 * reach * cos(i * 2.13)
            g.loft([point * size for point in (anchor, middle, tip)],
                   [size * r for r in (.0010, .0007, .00032)], sides=10, density=4)


def ray_cephalic_lobes(g, p):
    """One head-rooted ribbon that rolls along its longitudinal axis."""
    roll = p["roll"]
    length = p["length"]
    g.setup(finish="subsurf_low")
    rings = []
    for z, width, drop, spread in (
        (-.025, .077, 0., 0.), (.015, .085, -.012, 0.),
        (.095, .100, -.045, .012), (.22, .108, -.100, .028),
        (.36, .102, -.146, .033), (.49, .082, -.178, .020),
        (.565, .050, -.180, -.004), (.592, .014, -.176, -.010),
    ):
        reach = max(0., z / .592)
        bend = roll * lerp(.32, 5.45, min(1., reach * 1.9))
        ring = []
        for j in range(36):
            a = tau * j / 36
            u = cos(a)
            if bend < .0001:
                x, y = width * u, 0.
            else:
                x = 2 * width / bend * sin(bend * u / 2)
                y = 2 * width / bend * (cos(bend * u / 2) - 1)
            # Two skins stay joined along the soft longitudinal edges.
            y += .020 * sin(a) * (1 - .78 * reach)
            ring.append(V(x + spread * (1 - roll), y + drop * (1 - .68 * roll), z * length))
        rings.append(ring)
    _closed_rings(g, rings)


def ray_continuous_pectoral_disc(g, p):
    """One muscular core with a full-length pectoral transition and swept tips."""
    g.slot("skin")
    g.setup(finish="subsurf_low")
    span, sweep = p["span"], p["tip_lift"]
    stations = (
        (0., 0., .215, -.292, .080), (.075, 0., .215, -.282, .079),
        (.155, 0., .225, -.259, .070), (.235, -.005, .198, -.221, .056),
        (.330, -.014, .133, -.186, .045), (.445, -.021, .092, -.170, .033),
        (.590, -.026, .035, -.161, .022), (.728, -.019, -.035, -.161, .014),
        (.856, -.005, -.098, -.173, .009), (.950, .006, -.149, -.184, .006),
        (1., .016, -.187, -.194, .002),
    )
    half = [_foil_ring(x * span / 2, (y + sweep * x**2.6) * span, front * span, rear * span, h * span)
            for x, y, front, rear, h in stations]
    _closed_rings(g, [[V(-v.x, v.y, v.z) for v in ring] for ring in reversed(half[1:])] + half)


def paired_branchial_plumes(g, p):
    """One branchial bank with three unequal rami and trailing gill filaments."""
    s, flare = p["size"], p["flare"]
    g.setup(finish="direct")
    for root, end, count, width in (
        ((-.007, .007, .012), (.038, .045, -.018), 18, .0060),
        ((-.008, .000, .000), (.047, .021, -.033), 21, .0068),
        ((-.007, -.009, -.010), (.036, -.007, -.045), 17, .0051),
    ):
        base, tip = V(root), V(end)
        tip.x *= flare
        bend = base.lerp(tip, .43) + V(.006, -.004, .004)
        g.loft([v * s for v in (base, bend, tip)],
               [s * r for r in (width * .66, width * .43, .001)], sides=12, density=8)
        along = (tip - base).normalized()
        trailing = along.cross(V(.15, 1., 0.)).normalized()
        if trailing.z > 0:
            trailing = -trailing
        for i in range(count):
            u = lerp(.23, .98, i / (count - 1))
            at = base.lerp(bend, u / .43) if u < .43 else bend.lerp(tip, (u - .43) / .57)
            for bank in (-1, 1):
                spread = trailing + UP * (.29 * bank - .16)
                length = width * (.70 + 1.55 * sin(pi * (u - .11))) * (1. if bank > 0 else .79)
                start = at + UP * (.0011 * bank)
                end = start + spread * length + along * (.004 + .19 * length)
                mid = start.lerp(end, .57) - along * .002
                g.loft([v * s for v in (start, mid, end)],
                       [s * r for r in (.00076, .00052, .00020)], sides=8, density=3)


def salamander_axial_fin(g, p):
    """Continuous upper and lower fin margins around a laterally thin tail core."""
    s, flex = p["size"], p["bend"]
    g.setup(finish="subsurf_low")
    stations = (
        (.016, .022, .018, -.014), (0., .021, .024, -.016),
        (-.029, .019, .036, -.022), (-.053, .018, .046, -.028),
        (-.083, .015, .045, -.028), (-.112, .012, .039, -.026),
        (-.142, .010, .030, -.021), (-.167, .006, .020, -.015),
        (-.187, .004, .011, -.009), (-.199, .002, .004, -.003),
        (-.202, .0009, .001, -.001),
    )
    _axial_fin_envelope(g, stations, s, flex, .202)


def _axial_fin_envelope(g, stations, size, bend, bend_length, *, relief=None, sides=32):
    """Loft one shared axial core and edge, with optional surface ray relief."""
    rings = []
    for z, width, upper, lower in stations:
        bend_x = bend * max(0., -z) ** 2 / bend_length
        ring = []
        for j in range(sides):
            angle = tau * j / sides
            y = cos(angle)
            taper = .12 + .88 * (1 - abs(y))**2.7
            ray = relief(z, y) if relief is not None else 0.
            ring.append(V(bend_x + width * sin(angle) * taper + ray * sin(angle),
                          y * (upper if y > 0 else -lower), z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def goby_pelvic_disc(g, p):
    """Continuous ventral contact rim with a recessed adhesion face."""
    size, cup = p["size"], p["cup"]
    g.setup(finish="subsurf_low")
    rings = []
    for r, y in ((.06, .008), (.38, .008), (.62, .006), (.82, .001),
                 (.94, -.004), (1., -.007), (.99, -.010), (.94, -.012),
                 (.88, -.012), (.78, -.007 - .003 * (1 - cup)),
                 (.56, -.002 - .007 * (1 - cup)), (.18, 0. - .009 * (1 - cup)),
                 (.06, 0. - .009 * (1 - cup))):
        ring = []
        for j in range(48):
            a = tau * j / 48
            # Slightly flattened anterior rim and fine bilateral ray corrugation.
            width = .023 * (1. - .09 * cos(a))
            z = .025 * cos(a) - .005 * cos(a)**4
            relief = .0009 * sin(a * 16)**2 * sin(pi * r)**2
            ring.append(V(width * sin(a) * r, y - relief, z * r) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def ctenophore_comb_tracks(g, p):
    """Eight meridional rows of individual ctenes with two different track runs."""
    s, phase = p["size"], p["phase"] * tau
    g.setup(finish="direct")
    for quadrant in range(4):
        for longer, offset in ((False, .31), (True, 1.20)):
            angle = quadrant * pi / 2 + offset
            longitudinal = (.20, .83, 27) if longer else (.21, .62, 21)
            start, end, count = longitudinal
            for i in range(count):
                t = lerp(start, end, i / (count - 1))
                radial = sin(pi * t * .77)
                location = V(.029 * cos(angle) * radial, .043 - .085 * t, .021 * sin(angle) * radial)
                across = V(-.029 * sin(angle), 0, .021 * cos(angle)).normalized()
                normal = UP.cross(across)
                tilt = .00075 * sin(phase + i * .58)
                reach = .0014 + .0006 * sin(pi * i / (count - 1))
                width = .0031 * radial
                root = location - normal * .00065
                tip = location + normal * reach + UP * tilt
                outline = [root - across * width, root + across * width,
                           tip + across * width * .88 + UP * .00045,
                           tip - across * width * .88 + UP * .00045]
                g.slab([v * s for v in outline], normal.cross(across), .00055 * s, bulge=.18)


def ctenophore_oral_lobes(g, p):
    """One broad gelatinous lobe cupped toward the companion across the mouth."""
    s, opening = p["size"], p["opening"]
    g.setup(finish="subsurf_low")
    rings = []
    for y, x, width, thickness in (
        (.012, .012, .006, .002), (.006, .017, .013, .003),
        (-.004, .022, .019, .004), (-.019, .028, .024, .004),
        (-.035, .032, .025, .0035), (-.047, .033, .021, .0027),
        (-.056, .031, .013, .002), (-.060, .028, .005, .0012),
        (-.061, .026, .001, .0006),
    ):
        ring = []
        for j in range(28):
            a = tau * j / 28
            across = cos(a)
            shift = max(0., -y) * opening * .28
            cup = width * .32 * across**2
            ring.append(V(x + shift + thickness * sin(a) - cup,
                          y + width * .08 * across, width * across) * s)
        rings.append(ring)
    _closed_rings(g, rings)


def mussel_mantle_lure(g, p):
    """Mantle flap with a fleshy snout and the flattened split distal streamer."""
    s, deploy = p["size"], p["deployment"]
    g.setup(finish="subsurf_low")
    outline = (
        (-.002, -.003, .010), (.000, .001, .012), (.001, .006, .010),
        (.002, .009, .003), (.002, .009, -.005), (.000, .008, -.012),
        (-.001, .012, -.021), (-.002, .013, -.024), (-.002, .010, -.0245),
        (0., .005, -.018), (.001, .003, -.015), (.002, .000, -.022),
        (.002, -.001, -.022), (.000, .000, -.014), (-.001, .002, -.009),
        (-.002, .002, -.002), (-.002, -.001, .003), (-.002, -.004, .004),
    )
    g.leaf([V(x, y * deploy, z * (.47 + .53 * deploy)) * s for x, y, z in outline],
           RIGHT, .0038 * s, cup=.22)


SIZE = {"size": (.6, 1.6, 1.)}
_PARTS_1 = [
    Part("nautilus_coiled_shell", "aesthetics", "Planispiral shell wrapping an open anterior living chamber.",
         ["nautilus", "coiled", "shell", "aperture"], SIZE, nautilus_coiled_shell,
         orient="native", symmetry="center", hint=_NAUTILUS_APERTURE_HINT),
    Part("nautilus_protective_hood", "aesthetics", "Two-lobed muscular cover above the nautilus aperture.",
         ["nautilus", "aperture", "hood"], {**SIZE, "deployment": _NAUTILUS_DEPLOYMENT},
         nautilus_protective_hood, orient="native", symmetry="center", hint=_NAUTILUS_APERTURE_HINT),
    Part("nautilus_digital_tentacles", "manipulation", "Bilateral outer buccal sheaths with thin retractile cirri.",
         ["nautilus", "buccal", "sheath", "tentacle"], {**SIZE, "deployment": _NAUTILUS_DEPLOYMENT},
         nautilus_digital_tentacles, orient="native", symmetry="center", hint=_NAUTILUS_APERTURE_HINT),
    Part("ray_cephalic_lobes", "feeding", "One rollable cephalic feeding ribbon rooted beside the mouth.",
         ["manta", "ray", "cephalic", "lobe"], {"length": (.55, 1.4, 1.), "roll": (0., 1., .28)},
         ray_cephalic_lobes, orient="native", symmetry="pair", hint={"u": .84, "theta": 0.}),
    Part("ray_continuous_pectoral_disc", "locomotion", "Whole ray core and pectoral disc with a continuous leading edge.",
         ["manta", "ray", "batoid", "disc"], {"span": (.8, 8., 4.2), "tip_lift": (-.12, .16, .015)},
         ray_continuous_pectoral_disc, attach="core", orient="native", symmetry="center"),
    Part("paired_branchial_plumes", "aesthetics", "One branchial bank of three rami and trailing filaments.",
         ["axolotl", "salamander", "external", "gill", "ramus", "filament"],
         {**SIZE, "flare": (.65, 1.35, 1.)}, paired_branchial_plumes,
         orient="native", symmetry="pair", hint={"u": .8, "theta": 0.}),
    Part("salamander_axial_fin", "locomotion", "Continuous dorsal and ventral tail membrane over a tapered axial core.",
         ["axolotl", "salamander", "caudal", "membrane", "tail"], {**SIZE, "bend": (-.65, .65, 0.)},
         salamander_axial_fin, orient="native", symmetry="center", hint={"u": .12, "theta": 90.}),
    Part("goby_pelvic_disc", "locomotion", "Ventral fused pelvic-fin sucker with one recessed contact surface.",
         ["goby", "holdfast", "pelvic", "adhesion", "sucker"], {**SIZE, "cup": (.05, 1., .75)},
         goby_pelvic_disc, orient="native", symmetry="center", hint={"u": .58, "theta": -90.}),
    Part("ctenophore_comb_tracks", "locomotion", "Eight meridional rows of separate ciliary comb plates.",
         ["ctenophore", "comb jelly", "ctene", "cilia"], {**SIZE, "phase": (0., .95, 0.)},
         ctenophore_comb_tracks, orient="native", symmetry="center"),
    Part("ctenophore_oral_lobes", "feeding", "One broad cupped oral lobe of a lobate comb jelly.",
         ["ctenophore", "comb jelly", "lobate", "oral"], {**SIZE, "opening": (0., 1., .55)},
         ctenophore_oral_lobes, orient="native", symmetry="pair", hint={"u": .84, "theta": 0.}),
    Part("mussel_mantle_lure", "aesthetics", "A broad mantle extension with a narrow bifurcate distal streamer.",
         ["lampmussel", "bivalve", "mantle", "lure"], {**SIZE, "deployment": (.15, 1., 1.)},
         mussel_mantle_lure, orient="native", hint={"u": .6, "theta": -90.}),
]

_TRAITS_1 = {
    "nautilus_coiled_shell": {"function": "protect", "shape": "coil aperture"},
    "nautilus_protective_hood": {"function": "protect", "shape": "muscular aperture hood"},
    "nautilus_digital_tentacles": {"function": "grasp", "shape": "many slender sheathed cirri"},
    "ray_cephalic_lobes": {"function": "feed", "shape": "rollable ribbon"},
    "ray_continuous_pectoral_disc": {"function": "swim", "shape": "flat triangular disc"},
    "paired_branchial_plumes": {"function": "breathe", "shape": "three feathered rami"},
    "salamander_axial_fin": {"function": "swim", "shape": "long median membrane"},
    "goby_pelvic_disc": {"function": "adhere", "shape": "recessed flattened rim"},
    "ctenophore_comb_tracks": {"function": "swim", "shape": "eight parallel meridional rows"},
    "ctenophore_oral_lobes": {"function": "feed", "shape": "cupped flat lobe"},
    "mussel_mantle_lure": {"function": "display", "shape": "flap split streamer"},
}


# --------------------------------------------------------------------------
# Local fish anatomy studies. Metres, +Y dorsal, +Z rostral, +X left
# --------------------------------------------------------------------------

def compound_ventral_suction_disc(g, p):
    """A continuous ventral seal with lateral clefts and a recessed chamber."""
    size, release = p["size"], p["release"]
    g.setup(finish="direct")

    def ring(radius, y, textured=False):
        points = []
        for j in range(144):
            angle = tau * j / 144
            lateral, rostral = sin(angle), cos(angle)
            cleft = exp(-((rostral + .06) / .19)**2)
            x = radius * .022 * lateral * (1 + .17 * rostral - .18 * cleft)
            z = radius * .026 * rostral * (1 + .12 * lateral**2)
            height = y + release * .008 * radius**3 * max(0., rostral)**2
            if textured:
                # Rounded papilla crowns resolve as surface relief within the rim.
                relief = (.5 + .5 * cos(36 * angle + textured * pi))**2.2
                height -= .00085 * relief * (1 - .82 * cleft)
            points.append(V(x, height, z) * size)
        return points

    rings = [ring(radius, y, texture) for radius, y, texture in (
        (.08, .0040, 0), (.44, .0039, 0), (.69, .0029, 0),
        (.87, -.0009, 0), (.98, -.0054, 0), (1., -.0084, 0),
        (.984, -.0101, 0), (.956, -.01055, 0), (.931, -.01060, 1),
        (.905, -.01049, 0), (.876, -.01028, 2), (.844, -.00991, 0),
        (.813, -.00952, 1), (.782, -.00891, 0), (.74, -.00815, 0),
        (.65, -.0066, 0), (.51, -.0054, 0), (.31, -.0048, 0), (.08, -.0046, 0),
    )]
    _closed_rings(g, rings)


_FINLET_BONES = [
    {"name": f"{bank}_{index + 1:02}", "pivot": (0, 0, 0), "axis": (1, 0, 0), "angle": angle}
    for bank, angle in (("dorsal", -12), ("ventral", 12)) for index in range(8)
]


def serial_caudal_finlets(g, p):
    """Opposing eight-finlet rows with open gaps and separate root pivots."""
    size = p["size"]
    outline = (
        (-.07, -.19), (.27, -.17), (.29, .02), (.16, .43), (-.42, 1.00),
        (-.58, 1.02), (-.57, .85), (-.57, .73), (-.69, .50), (-.58, .25),
        (-.40, .10), (-.38, -.11),
    )
    for bone in _FINLET_BONES:
        bank, serial = bone["name"].split("_")
        index = int(serial) - 1
        t = index / 7
        side = 1 if bank == "dorsal" else -1
        center = V(0, side * lerp(.018, .006, t) * size, lerp(.081, -.078, t) * size)
        height = lerp(.016, .0068, t) * size
        width = lerp(.017, .011, t) * size
        g.pivots[bone["name"]] = center
        g.use(bone["name"])
        g.setup(finish="subsurf_low")
        points = [center + V(0, side * y * height, z * width) for z, y in outline]
        g.slab(points, RIGHT, .18 * height, bulge=.10)


_SPINELET_BONES = [
    {"name": f"spinelet_{index + 1}", "pivot": (0, 0, z), "axis": (1, 0, 0), "angle": -46}
    for index, z in enumerate((.040, .005, -.030))
]


def segmented_spinelet_dorsal(g, p):
    """Three independently seated anterior dorsal spines with posterior webs."""
    size, fold = p["size"], p["fold"]
    for index, bone in enumerate(_SPINELET_BONES):
        center = V(bone["pivot"]) * size + V(0, -.002 * abs(index - 1) * size, 0)
        rotation = Matrix.Rotation(radians(-45 * fold), 3, "X")
        factor = size * (1 - .09 * index)

        def posed(x, y, z):
            return center + rotation @ (V(x, y, z) * factor)

        g.pivots[bone["name"]] = center
        g.use(bone["name"])
        g.setup(finish="direct")
        spine_path = [(0., -.002, -.001), (0., .004, .0017), (0., .013, .000),
                      (0., .025, -.004), (0., .041, -.013), (0., .047, -.0175)]
        g.loft([posed(*point) for point in spine_path],
               [(a * factor, b * factor) for a, b in (
                   (.0038, .0034), (.0031, .0030), (.0021, .0022), (.0015, .0017),
                   (.00065, .0009), (.00036, .00045))],
               sides=14, up=V(0, 0, 1), density=5)

        web = [
            (0., .0005, -.003), (0., .013, -.001), (0., .025, -.0048),
            (0., .039, -.012), (0., .046, -.0173), (0., .043, -.023),
            (0., .037, -.031), (0., .028, -.036), (0., .014, -.038),
            (0., .002, -.032), (0., .000, -.014),
        ]
        g.slab([posed(*point) for point in web], RIGHT, .0019 * factor, bulge=.20)
        for start, mid, end in (
            ((.0005, .030, -.007), (.0012, .034, -.020), (.0005, .037, -.030)),
            ((.0005, .023, -.004), (.0012, .024, -.022), (.0005, .027, -.035)),
            ((.0005, .013, -.002), (.0012, .013, -.022), (.0005, .014, -.037)),
        ):
            g.loft([posed(*point) for point in (start, mid, end)],
                   [factor * r for r in (.00057, .00046, .00027)], sides=8, density=3)


_PELVIC_BONES = [
    {"name": side, "pivot": (sign * .016, -.003, -.005), "axis": (sign, .12, 0), "angle": -60}
    for side, sign in (("left", 1), ("right", -1))
]


def pelvic_shield_spine_pair(g, p):
    """A fused ventral shield supporting left and right trochlear spine seats."""
    size, spread = p["size"], p["spread"]
    g.setup(finish="direct")
    g.loft([V(0, y * size, z * size) for y, z in (
        (.001, .050), (.000, .036), (-.001, .014), (-.001, -.003),
        (-.0005, -.017), (.001, -.028), (.002, -.041),
    )], [(w * size, d * size) for w, d in (
        (.002, .0011), (.006, .0016), (.014, .0021), (.019, .0028),
        (.012, .0023), (.0055, .0015), (.0014, .0007),
    )], sides=24, exponent=.69, density=6, up=UP)

    for bone, sign in zip(_PELVIC_BONES, (1, -1)):
        pivot = V(bone["pivot"]) * size
        g.oval(pivot + V(0, .0021 * size, 0), V(.0043, .0037, .0058) * size, segs=16, rings=9)
        g.pivots[bone["name"]] = pivot
        angle = radians(58 * spread)
        rotation = Matrix.Rotation(-angle, 3, "X") @ Matrix.Rotation(-sign * angle * .42, 3, "Y")

        def posed(x, y, z):
            return pivot + rotation @ (V(sign * x, y, z) * size)

        g.use(bone["name"])
        g.setup(finish="direct")
        g.loft([posed(*point) for point in (
            (0., 0., .002), (.0002, -.0015, -.005), (.0013, -.0026, -.015),
            (.002, -.0037, -.030), (.0013, -.0032, -.049), (.000, -.002, -.059),
        )], [(w * size, d * size) for w, d in (
            (.0033, .0029), (.0031, .0023), (.0021, .0019),
            (.0015, .0014), (.0007, .0008), (.00022, .00028),
        )], sides=14, density=5)
        for index in range(8):
            fraction = index / 7
            z = lerp(-.014, -.051, fraction)
            radius = size * lerp(.00115, .00046, fraction)
            g.loft([posed(.0017, -.002, z), posed(.0026, -.0036, z - .003),
                    posed(.0026, -.0045, z - .005)],
                   [radius, radius * .55, radius * .13], sides=8, density=3)
        g.use("self")


def paired_caudal_peduncle_keels(g, p):
    """Symmetric long lateral keels plus two shorter oblique vanes per side."""
    size, projection = p["size"], p["projection"]
    g.setup(finish="direct")
    for side in (-1, 1):
        for branch in (0, -1, 1):
            rings = []
            for j in range(37):
                t = j / 36
                ridge = .018 * max(.012, sin(pi * t**.76))**.75 * projection
                height = .0040 * max(.10, sin(pi * t))**.52
                x = lerp(.024, .011, t)
                z = lerp(.077, -.071, t)
                y = 0.
                if branch:
                    x = lerp(.015, .010, t)
                    z = lerp(-.052, -.095, t)
                    y = branch * lerp(.0058, .013, t)
                    ridge *= .33
                    height *= .52
                ring = []
                for k in range(18):
                    angle = tau * k / 18
                    edge = .5 + .5 * cos(angle)
                    normal = -.0020 + (ridge + .0020) * edge
                    depth = height * sin(angle) * (1.15 - .60 * edge)
                    ring.append(V(side * (x + normal), y + depth, z) * size)
                rings.append(ring)
            _closed_rings(g, rings)


def terminal_clavus(g, p):
    """A deep continuous rear fan with broad body seat and scalloped free margin."""
    size, turn = p["size"], p["turn"]
    g.setup(finish="direct")
    rings = []
    for index in range(73):
        t = index / 72
        v = 2 * t - 1
        span = 1 - abs(v)**2.6
        seat = .020 * v**2
        reach = .003 + .099 * span + .0055 * span * cos(tau * 8.5 * t + .55)
        width = .0018 + .026 * span**.67
        for_ring = []
        for k in range(36):
            a = tau * k / 36
            fraction = .5 + .5 * cos(a)
            z = seat - reach * fraction
            thickness = width * max(.02, 1 - fraction)**.72
            # The skin thins across the unsupported fringe beyond the ossicles.
            node = .0028 * span * exp(-((fraction - .85) / .11)**2)
            node *= max(0., cos(tau * 8.5 * t + .55))**2
            x = sin(a) * (thickness + node) + turn * .060 * fraction**1.7 * span
            for_ring.append(V(x, .151 * v, z) * size)
        rings.append(for_ring)
    _closed_rings(g, rings)


_SIZE = {"size": (.60, 1.60, 1.)}

_PARTS_2 = [
    Part("compound_ventral_suction_disc", "locomotion",
         "Ventral adhesive disc with lateral clefts, continuous seal and papilla fields.",
         ["clingfish", "ventral", "adhesive", "suction", "papillae"],
         {**_SIZE, "release": (0., 1., 0.)}, compound_ventral_suction_disc,
         orient="native", symmetry="center", hint={"u": .78, "theta": -90.}),
    Part("serial_caudal_finlets", "locomotion",
         "Eight independently rooted finlets in each of two opposing caudal banks.",
         ["tuna", "finlet", "posterior", "dorsal", "ventral"], _SIZE, serial_caudal_finlets,
         orient="native", symmetry="center", hint={"u": .15, "theta": 0.}, bones=_FINLET_BONES),
    Part("segmented_spinelet_dorsal", "locomotion",
         "Short bichir dorsal run with three leading spines, trailing membranes and separate hinges.",
         ["bichir", "dorsal", "finlet", "spine", "folding"], {**_SIZE, "fold": (0., 1., .05)},
         segmented_spinelet_dorsal, orient="native", symmetry="center",
         hint={"u": .35, "theta": 90.}, bones=_SPINELET_BONES),
    Part("pelvic_shield_spine_pair", "aesthetics",
         "Ventral skeletal shield with bilateral spine seats and serrated pelvic spines.",
         ["stickleback", "girdle", "pelvic", "spine", "shield"], {**_SIZE, "spread": (0., 1., .62)},
         pelvic_shield_spine_pair, orient="native", symmetry="center",
         hint={"u": .55, "theta": -90.}, bones=_PELVIC_BONES),
    Part("paired_caudal_peduncle_keels", "locomotion",
         "Opposite longitudinal peduncle keels flanked by short oblique accessory pairs.",
         ["tuna", "peduncle", "keel", "caudal"], {**_SIZE, "projection": (.6, 1.5, 1.)},
         paired_caudal_peduncle_keels, orient="native", symmetry="center", hint={"u": .10, "theta": 0.}),
    Part("terminal_clavus", "locomotion",
         "Broad terminal rudder with a full-depth seat and scalloped ossicle-supported margin.",
         ["sunfish", "clavus", "terminal", "rudder"], {**_SIZE, "turn": (-1., 1., 0.)},
         terminal_clavus, orient="native", symmetry="center", hint={"u": .01, "theta": 0.}),
]


# --------------------------------------------------------------------------
# The ray-bearing variant of the continuous axial fin envelope
# --------------------------------------------------------------------------

_EEL_LENGTH = .126
_EEL_PROFILE = PchipInterpolator((0., .10, .24, .40, .56, .69, .80, .89, .95, 1.), (
    (.0190, .0340, -.0270), (.0178, .0320, -.0268), (.0159, .0275, -.0258),
    (.0133, .0258, -.0240), (.0108, .0234, -.0228), (.0084, .0211, -.0212),
    (.0060, .0160, -.0172), (.0038, .0104, -.0120), (.0022, .0064, -.0072),
    (.0007, .0019, -.0021),
))


def joined_terminal_median_fin_rim(g, p):
    """A laterally flexing axial membrane with dorsal, tip and ventral rays."""
    scale, bend, ray_relief = p["size"], p["bend"], p["ray_relief"]
    g.setup(finish="direct")
    sections = 129
    stations = [(.004 - _EEL_LENGTH * t, *_EEL_PROFILE(t))
                for t in (i / (sections - 1) for i in range(sections))]

    def relief(z, y):
        t = (.004 - z) / _EEL_LENGTH
        outer = smoothstep(.48, .85, abs(y))
        sweep = t - .125 * abs(y)
        strip = (.5 + .5 * cos(tau * 23 * sweep))**3
        # Terminal rays fan caudally from the last supports in the continuous rim.
        ray_angle = atan2(.022 * y * (1 - t)**.65, max(.001, .126 * (t - .81)))
        fan = (.5 + .5 * cos(16 * ray_angle + pi))**3
        turn = smoothstep(.73, .91, t)
        return .00135 * ray_relief * smoothstep(.02, .10, t) * (1 - smoothstep(.96, 1., t)) * (
            outer * (1 - turn) * strip + turn * fan)

    _axial_fin_envelope(g, stations, scale, bend, _EEL_LENGTH, relief=relief, sides=44)


_PARTS_3 = [
    Part("joined_terminal_median_fin_rim", "locomotion",
         "Continuous eel tail fin with dorsal and ventral rays sweeping into a terminal fan.",
         ["eel", "tail", "axial", "continuous", "median fin", "rayed"],
         {"size": (.6, 1.6, 1.), "bend": (-.72, .72, 0.), "ray_relief": (0., 1., .85)},
         joined_terminal_median_fin_rim, orient="native", symmetry="center",
         hint={"u": .08, "theta": 0.}),
]


_TRAITS_3 = {
    "joined_terminal_median_fin_rim": {
        "function": "swim",
        "shape": "continuous rayed axial membrane",
        "construction": "deformable",
    },
}


# --------------------------------------------------------------------------
# Local swimming and bottom-contact structures in fish anatomical frames
# --------------------------------------------------------------------------

def traveling_wave_anal_ribbon(g, p):
    """Ribbon section with amplitude increasing from the fixed insertion line."""
    size, phase, amplitude = p["size"], p["phase"], p["amplitude"]
    g.setup(finish="direct")
    rings = []
    for index in range(161):
        t = index / 160
        z = lerp(.083, -.085, t)
        root = .0012 * cos(pi * t)
        height = .0025 + .025 * sin(pi * t**.85)**.68 * (1. - .29 * t)
        ray = (.5 + .5 * cos(tau * 32 * t))**3
        angle = radians(54) * amplitude * sin(tau * (2.05 * t - phase))
        ring = []
        for j in range(24):
            a = tau * j / 24
            fraction = .5 + .5 * cos(a)
            thickness = .00027 + .00075 * (1 - fraction) + .00043 * ray * fraction
            reach = height * fraction
            turn = angle * fraction**.6
            x = sin(a) * thickness + reach * sin(turn)
            y = root - reach * cos(turn)
            ring.append(V(x, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_SWORD_CHORDS = (
    # V15 to the midline, then D1 to D15. V7–V10 bridge both sword margins.
    -.018, -.023, -.029, -.036, -.042, -.093, -.134, -.141, -.117, -.071,
    -.065, -.069, -.072, -.074, -.075, -.075, -.074, -.073, -.071, -.068,
    -.064, -.059, -.054, -.047, -.041, -.035, -.030, -.025, -.020, -.016, -.013,
)
_SWORD_EDGE = PchipInterpolator(range(len(_SWORD_CHORDS)), _SWORD_CHORDS)
_SWORD_AZIMUTH = PchipInterpolator((0., 5., 8., 15., 23., 30.),
                                   (-.74, -.36, -.25, 0., .43, .83))


def ray_fan_with_ventral_sword(g, p):
    """One sheet over a caudal ray fan, with four lower rays extending distally."""
    size, spread = p["size"], p["spread"]
    g.setup(finish="direct")
    rings = []
    for index in range(181):
        station = index / 6
        z_edge = _SWORD_EDGE(station)
        root_y = .014 * (station / 15 - 1)
        slope = tan(_SWORD_AZIMUTH(station) * spread)
        ridge = (.5 + .5 * cos(tau * station))**4
        ring = []
        for j in range(28):
            angle = tau * j / 28
            reach = .5 + .5 * cos(angle)
            z = lerp(.003, z_edge, reach)
            y = root_y + (.003 - z) * slope
            thickness = .00040 + .00186 * (1 - reach)**2 + .00102 * ridge * sin(pi * reach)**.65
            ring.append(V(sin(angle) * thickness, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_COELACANTH_BONES = [{"name": "distal_fan", "pivot": (.095, -.018, -.021),
                     "axis": (0, 0, 1), "angle": 40}]
_COELACANTH_RAY_ROOT = PchipInterpolator((0., .18, .50, .76, 1.), (
    (.055, -.009, .009), (.098, -.014, -.003), (.126, -.024, -.033),
    (.105, -.024, -.052), (.066, -.018, -.051)))
_COELACANTH_RAY_EDGE = PchipInterpolator((0., .18, .50, .76, 1.), (
    (.066, -.008, .014), (.148, -.014, .012), (.190, -.026, -.028),
    (.159, -.036, -.081), (.077, -.026, -.083)))


def lobed_fin_with_distal_ray_fan(g, p):
    """A left muscular pectoral lobe with an asymmetric distal ray fringe."""
    size, fold = p["size"], p["fold"]
    pivot = V(_COELACANTH_BONES[0]["pivot"]) * size
    g.pivots["distal_fan"] = pivot
    g.setup(finish="direct")
    centers = [
        (-.008, .000, .000), (.017, -.004, -.006), (.044, -.010, -.014),
        (.075, -.016, -.019), (.101, -.021, -.024), (.125, -.024, -.030),
        (.138, -.024, -.035),
    ]
    g.loft([V(point) * size for point in centers],
           [(width * size, depth * size) for width, depth in (
               (.021, .013), (.025, .014), (.027, .012), (.031, .009),
               (.028, .006), (.020, .0035), (.006, .0016))],
           sides=30, up=UP, density=8)

    g.use("distal_fan")
    g.setup(finish="direct")
    rings = []
    for i in range(145):
        t = i / 144
        start = V(_COELACANTH_RAY_ROOT(t))
        edge = V(_COELACANTH_RAY_EDGE(t))
        bend = Matrix.Rotation(radians(-44 * fold * smoothstep(.048, .141, start.x)), 3, "Z")
        ray = (.5 + .5 * cos(tau * 29 * t))**3
        ring = []
        for j in range(24):
            a = tau * j / 24
            reach = .5 + .5 * cos(a)
            point = start + (bend @ (edge - start)) * reach
            point.y += sin(a) * (.00055 + .0012 * (1 - reach) + .0008 * ray * sin(pi * reach))
            ring.append(point * size)
        rings.append(ring)
    _closed_rings(g, rings)


_WALKING_RAY_BONES = [
    {"name": name, "pivot": (0, 0, 0), "axis": (1, 0, 0), "angle": angle}
    for name, angle in (("rostral_ray", 24), ("middle_ray", -20), ("caudal_ray", 23))
]


def detached_pectoral_walking_rays(g, p):
    """Three free pectoral rays below the compact wing-base proxy."""
    size, stride = p["size"], p["stride"]
    g.setup(finish="direct")
    g.oval(V(0., -.001, -.008) * size, V(.012, .013, .027) * size, segs=20, rings=14)
    g.slab([V(point) * size for point in (
        (-.008, .003, .018), (.015, .012, .024), (.037, .039, .014),
        (.056, .043, -.010), (.059, .031, -.036), (.053, .016, -.055),
        (.035, .008, -.060), (.008, .002, -.040), (-.008, .001, -.014),
    )], V(-.20, 1, .05), .0045 * size, bulge=.15)

    targets = (
        ((.008, -.007, .006), (.046, -.057, .016), (.088, -.092, .024)),
        ((.009, -.008, -.005), (.059, -.051, -.012), (.108, -.092, -.019)),
        ((.007, -.008, -.017), (.057, -.046, -.048), (.098, -.092, -.061)),
    )
    for index, (bone, target) in enumerate(zip(_WALKING_RAY_BONES, targets)):
        name = bone["name"]
        g.use(name)
        g.setup(finish="direct")
        root, middle, end = map(V, target)
        g.pivots[name] = root * size
        pace = stride * (1 if index != 1 else -1)
        end += V(0, .020 * max(0., pace), .018 * pace)
        middle += V(0, .009 * max(0., pace), .010 * pace)
        neck = root.lerp(middle, .22)
        blade = middle.lerp(end, .71)
        g.loft([point * size for point in (
            root, neck, middle, blade, blade.lerp(end, .67), end,
        )], [(width * size, depth * size) for width, depth in (
            (.0042, .0044), (.0038, .0033), (.0024, .0022),
            (.0033, .00155), (.0030, .00130), (.00060, .00060),
        )], up=UP, sides=18, density=6)


_PARTS_4 = [
    Part("traveling_wave_anal_ribbon", "locomotion",
         "Ventral ray ribbon with a fixed insertion and phase-driven lateral undulation.",
         ["knifefish", "anal", "ribbon", "traveling wave", "ray"],
         {**_SIZE, "amplitude": (0., 1., .70), "phase": (0., 1., .15)}, traveling_wave_anal_ribbon,
         orient="native", symmetry="center", hint={"u": .45, "theta": -90.}),
    Part("ray_fan_with_ventral_sword", "aesthetics",
         "Rounded caudal ray fan with four continuous elongating ventral rays.",
         ["swordtail", "caudal", "ray fan", "sword"], {**_SIZE, "spread": (.50, 1.12, 1.)},
         ray_fan_with_ventral_sword, orient="native", symmetry="center", hint={"u": .02, "theta": 0.}),
    Part("lobed_fin_with_distal_ray_fan", "locomotion",
         "Muscular lateral fin lobe continuing into a jointed asymmetrical distal ray fringe.",
         ["coelacanth", "lobe", "pectoral", "fin rays"], {**_SIZE, "fold": (0., 1., .10)},
         lobed_fin_with_distal_ray_fan, orient="native", symmetry="pair", mirror=True,
         hint={"u": .64, "theta": -12.}, bones=_COELACANTH_BONES),
    Part("detached_pectoral_walking_rays", "locomotion",
         "Three free walking rays with tapered tips and a local fin-web proxy.",
         ["sea robin", "pectoral", "walking", "ray", "digging"], {**_SIZE, "stride": (-1., 1., 0.)},
         detached_pectoral_walking_rays, orient="native", symmetry="pair", mirror=True,
         hint={"u": .66, "theta": -32.}, bones=_WALKING_RAY_BONES),
]


# --------------------------------------------------------------------------
# Local polygonal armor, projecting scutes and a flyingfish pectoral blade
# --------------------------------------------------------------------------

_BOX_PROFILE = PchipInterpolator((0., .15, .28, .39, .61, .77, .86, 1.), (
    (-.021, .040), (.002, .040), (.021, .038), (.038, .027), (.044, .003),
    (.044, -.028), (.036, -.038), (.013, -.042),
))
_BOX_NORMAL_DERIVATIVE = _BOX_PROFILE.derivative()


def _polygonal_seam(u, z):
    """Approximate hexagonal tile relief from the nearest staggered column."""
    pitch = .014
    spacing = sqrt(3) * pitch / 2
    col = round(u / spacing)
    dx, dz = min(((u - i * spacing, z - pitch * (round(z / pitch - .5 * (i % 2)) + .5 * (i % 2)))
                  for i in range(col - 1, col + 2)),
                 key=lambda pair: pair[0]**2 + pair[1]**2)
    dist = max(abs(dz), abs(.5 * dz + sqrt(3) / 2 * dx), abs(.5 * dz - sqrt(3) / 2 * dx))
    serration = .00027 * sin(tau * 370 * dx) * sin(tau * 390 * dz)
    return 1 - smoothstep(.0048 + serration, .00725 + serration, dist)


def fused_polygonal_trunk_armor(g, p):
    """A continuous shell coupon around a dorsal fin opening and two corners."""
    size, armor = p["size"], p["thickness"]
    g.setup(finish="direct")
    centers = (.025, -.017)
    u_span = .148
    count = 128
    rings = []
    steps = 36
    for outer, levels in ((True, range(steps + 1)), (False, range(steps, -1, -1))):
        for index in levels:
            t = index / steps
            ring = []
            for j in range(count):
                angle = tau * j / count
                a, b = cos(angle), sin(angle)
                u_limit = (u_span - centers[0]) if a > 0 else centers[0]
                z_limit = (.057 - centers[1]) if b > 0 else (.047 + centers[1])
                ray_limit = min(u_limit / max(abs(a), 1e-6), z_limit / max(abs(b), 1e-6))
                u_hole, z_hole = .011, .019
                hole_limit = 1 / sqrt((a / u_hole)**2 + (b / z_hole)**2)
                radius = lerp(hole_limit, ray_limit, t)
                u, z = centers[0] + a * radius, centers[1] + b * radius
                fraction = min(1., max(0., u / u_span))
                x, y = _BOX_PROFILE(fraction)
                dx, dy = _BOX_NORMAL_DERIVATIVE(fraction)
                normal = V(-dy, dx, 0).normalized()
                # Seams cross the bends in the same sheet. They are weakened
                # at the aperture lip, which remains a smooth open edge.
                relief = .0018 * (_polygonal_seam(u, z) - .50) * smoothstep(0., .15, t)
                depth = relief if outer else -.0036 * armor
                longitudinal = 1 - .08 * (z / .057)**2
                surface = V(x * longitudinal, y * longitudinal, z)
                ring.append((surface + normal * depth) * size)
            rings.append(ring)

    verts = [vertex for ring in rings for vertex in ring]
    faces = []
    for i in range(len(rings)):
        n = (i + 1) % len(rings)
        for j in range(count):
            k = (j + 1) % count
            faces.append((i * count + j, n * count + j, n * count + k, i * count + k))
    volume = 0.
    for a, b, c, d in faces:
        volume += verts[a].dot(verts[b].cross(verts[c]) + verts[c].cross(verts[d]))
    if volume < 0:
        faces = [tuple(reversed(face)) for face in faces]
    g.current._add(verts, faces)


def five_row_bossed_scutes(g, p):
    """Three isolated osteoderms in each of five row-specific local frames."""
    size, boss = p["size"], p["boss"]
    g.setup(finish="direct")
    rows = (
        (V(0, .038, 0), V(0, 1, 0), .016, .013, .012, .000),
        (V(.046, .011, 0), V(1, .18, 0), .012, .011, .007, .005),
        (V(-.046, .011, 0), V(-1, .18, 0), .012, .011, .007, .005),
        (V(.029, -.031, 0), V(.68, -.75, 0), .013, .014, .008, -.006),
        (V(-.029, -.031, 0), V(-.68, -.75, 0), .013, .014, .008, -.006),
    )
    for row_center, direction, width, length, height, shift in rows:
        normal = direction.normalized()
        across = V(0, 0, 1).cross(normal)
        for index in range(3):
            falloff = 1 - .09 * index
            base = row_center * (1 - .055 * index) + V(0, 0, .038 + shift - .038 * index)
            rings = []
            for level, depth in ((.08, -.0027), (.68, -.0026), (.94, -.0018), (1., -.0001),
                                 (.95, .0012), (.82, .0020), (.68, .0032), (.53, .0047),
                                 (.39, .0065), (.23, .0083), (.08, .0100)):
                ring = []
                transition = 1 - level
                for j in range(26):
                    a = tau * j / 26
                    c, s = cos(a), sin(a)
                    petal = 1 - .11 * cos(4 * a)
                    edge = V(0, 0, length * c) + across * (width * s * (1 - .22 * abs(c)))
                    ridge = .0021 * sin(pi * level) * abs(c)**3 if depth > 0 else 0.
                    pits = .00043 * sin(pi * level) * cos(9 * a + level * 27) if depth > 0 else 0.
                    y = (depth + ridge + pits) * height / .010 * boss
                    tip_sweep = -.009 * transition**2 if depth > 0 else 0.
                    ring.append((base + falloff * (edge * (level * petal) + normal * y
                                                   + V(0, 0, tip_sweep))) * size)
                rings.append(ring)
            _closed_rings(g, rings)


_FLYING_FIN_REACH = PchipInterpolator((0., .10, .22, .38, .56, .72, .88, 1.),
                                       (.152, .186, .183, .158, .125, .089, .053, .022))


def deployable_ray_fan_wing(g, p):
    """One elongate fin with sixteen ray bands spreading from a compact base."""
    size, spread = p["size"], p["spread"]
    g.setup(finish="direct")
    rings = []
    for i in range(97):
        t = i / 96
        root = V(-.003 + .004 * t, -.001, .007 - .019 * t)
        angle = radians(9 + 53 * spread) * (1 - t)
        reach = _FLYING_FIN_REACH(t)
        ridge = (.5 + .5 * cos(tau * 15 * t))**3
        ring = []
        for j in range(28):
            a = tau * j / 28
            u = .5 + .5 * cos(a)
            travel = reach * u
            x = root.x + travel * sin(angle)
            z = root.z - travel * cos(angle)
            y = root.y + (.007 + .009 * spread) * sin(pi * t) * u * (1 - .45 * u)
            thickness = .00023 + .00165 * (1 - u)**3 + .00056 * ridge * sin(pi * u)
            ring.append(V(x, y + thickness * sin(a), z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_PARTS_5 = [
    Part("fused_polygonal_trunk_armor", "aesthetics",
         "Rigid boxfish shell coupon with polygonal sutures, two corners and an open fin seat.",
         ["boxfish", "carapace", "suture", "polygonal", "fin opening"],
         {**_SIZE, "thickness": (.65, 1.5, 1.)}, fused_polygonal_trunk_armor,
         orient="native", symmetry="center", hint={"u": .55, "theta": 0.}),
    Part("five_row_bossed_scutes", "aesthetics",
         "Fifteen projecting osteoderms in one dorsal, two lateral and two ventrolateral rows.",
         ["sturgeon", "scute", "dorsal", "ventrolateral", "armor"],
         {**_SIZE, "boss": (.6, 1.4, 1.)}, five_row_bossed_scutes,
         orient="native", symmetry="center", hint={"u": .55, "theta": 0.}),
    Part("deployable_ray_fan_wing", "locomotion",
         "Elongated flyingfish pectoral fan with a compact root and adjustable spread.",
         ["flyingfish", "pectoral", "glide", "rayed", "fan"],
         {**_SIZE, "spread": (0., 1., .88)}, deployable_ray_fan_wing,
         orient="native", symmetry="pair", mirror=True, hint={"u": .66, "theta": 0.}),
]


# --------------------------------------------------------------------------
# Local flippers and external stalks, authored in aquatic anatomical frames
# --------------------------------------------------------------------------

_TURTLE_STATIONS = (
    (-.034, .000, .105, .038, .041, .034),
    (-.018, .000, .095, .054, .068, .045),
    (.012, -.008, .105, .058, .083, .041),
    (.062, -.024, .126, .048, .080, .031),
    (.108, -.036, .139, .044, .085, .023),
    (.156, -.042, .124, .043, .106, .016),
    (.218, -.047, .105, .035, .108, .011),
    (.282, -.052, .083, .028, .098, .008),
    (.342, -.057, .060, .020, .073, .006),
    (.391, -.062, .030, .009, .043, .004),
    (.424, -.067, .001, .004, .015, .003),
    (.436, -.070, -.010, .0012, .0037, .0012),
)
_TURTLE_PROFILE = PchipInterpolator([row[0] for row in _TURTLE_STATIONS],
                                    [row[1:] for row in _TURTLE_STATIONS])


def shell_seated_foreflipper(g, p):
    """A single cheloniid shoulder cuff, flex region and tapering hydrofoil."""
    size, flex, stroke = p["size"], p["flex"], p["stroke"]
    g.setup(finish="direct")
    sections = []
    for i in range(70):
        x = lerp(-.034, .436, i / 69)
        y, lead, forward, behind, depth = _TURTLE_PROFILE(x)
        elbow_turn = Matrix.Rotation(radians(56 * flex * smoothstep(.025, .252, x)), 3, "Y")
        stroke_turn = Matrix.Rotation(radians(69 * stroke * smoothstep(-.020, .085, x)), 3, "Z")
        center = V(x, y, lead - forward)
        elbow = V(.106, -.035, .102)
        ring = []
        for j in range(40):
            angle = tau * j / 40
            chord = cos(angle)
            thickness = depth * (1 + .21 * chord)
            z = chord * (forward if chord > 0 else behind)
            ridge = .00125 * max(0., cos(3 * tau * ((chord + 1) / 2 - .12)))**5
            ridge *= smoothstep(.125, .24, x) * (1 - smoothstep(.32, .432, x))
            point = center + V(0, sin(angle) * (thickness + ridge), z)
            point = elbow + elbow_turn @ (point - elbow)
            ring.append((stroke_turn @ point) * size)
        sections.append(ring)
    _closed_rings(g, sections)


_SEA_LION_REACH = PchipInterpolator((0., .12, .24, .38, .51, .66, .79, .90, 1.),
                                    (.149, .154, .129, .144, .130, .150, .139, .167, .174))


_HINDFLIPPER_BONES = [{"name": "web", "pivot": (0, 0, .015), "axis": (0, 1, 0), "angle": 148}]


def rotating_hindflipper_foot(g, p):
    """One otariid ankle and a five-rayed web with forward and trailing poses."""
    size, stance, splay = p["size"], p["stance"], p["splay"]
    g.setup(finish="direct")
    pivot = V(_HINDFLIPPER_BONES[0]["pivot"])
    g.pivots["web"] = pivot * size
    g.oval((pivot + V(0, .001, .004)) * size, V(.029, .019, .022) * size, segs=36, rings=22)
    g.use("web")
    g.setup(finish="direct")
    rotation = Matrix.Rotation(radians(148 * stance), 3, "Y")
    rings = []
    # The flexible web starts just inside the short, fixed tarsal cuff.
    for i in range(97):
        t = i / 96
        root_x = lerp(-.024, .022, t)
        angle = radians(25 + 17 * splay) * (2 * t - 1)
        length = _SEA_LION_REACH(t)
        toe = (.5 + .5 * cos(4 * tau * t))**4
        ring = []
        for j in range(36):
            a = tau * j / 36
            u = .5 + .5 * cos(a)
            x = root_x + length * u * sin(angle)
            z = .019 - length * u * cos(angle)
            y = -.005 * sin(pi * u)
            thickness = (.0019 + .019 * (1 - u)**2.8
                         + .0034 * toe * sin(pi * u)**.85)
            thickness *= .48 + .52 * sin(pi * t)**.48
            point = V(x, y + thickness * sin(a), z)
            point = pivot + rotation @ (point - pivot)
            point.y -= stance * .027 * sin(pi * u * .63)
            ring.append(point * size)
        rings.append(ring)
    _closed_rings(g, rings)


_SEADRAGON_STALKS = (
    ((-.003, .006, .048), (.020, .031, .052), (.030, .082, .075), .014, -.34),
    ((-.003, -.008, .035), (.018, -.028, .020), (.029, -.067, .003), .013, .38),
    ((-.004, .009, .006), (.015, .029, -.009), (.037, .059, -.048), .014, -.51),
    ((-.005, -.006, -.029), (.014, -.023, -.048), (.022, -.065, -.077), .012, .56),
    ((-.004, .006, -.054), (.013, .022, -.077), (.032, .049, -.117), .011, -.25),
)


def stalked_camouflage_blades(g, p):
    """Five separate stalks supporting irregular compressed dermal blades."""
    size, flow = p["size"], p["flow"]
    g.setup(finish="subsurf_low")
    for i, (root_data, neck_data, tip_data, blade_width, camber) in enumerate(_SEADRAGON_STALKS):
        root, neck, tip = V(root_data), V(neck_data), V(tip_data)
        neck.z -= .009 * flow
        tip.z -= .016 * flow
        tip.x += .005 * flow
        along = (tip - neck).normalized()
        side = along.cross(V(.71, .15, -.30)).normalized()
        normal = side.cross(along).normalized()
        middle = root.lerp(neck, .54) + V(.003, 0, .002 * cos(i))
        g.loft([point * size for point in (root, middle, neck, neck.lerp(tip, .41))],
               [r * size for r in (.0032, .0030, .0024, .0009)], sides=12, density=4, up=normal)
        outline = [(0., 0.), (.17, -.40), (.29, -.81), (.47, -.94),
                   (.57, -.73), (.69, -.93), (.78, -.53), (1., -.07),
                   (.86, .19), (.80, .54), (.57, .87), (.46, .76),
                   (.34, .52), (.22, .69), (.10, .23)]
        blade = []
        for t, across in outline:
            cup = camber * blade_width * sin(pi * t) * (1 - .5 * abs(across))
            point = neck.lerp(tip, t) + side * (blade_width * across) + normal * cup
            blade.append(point * size)
        g.leaf(blade, normal, .0020 * size, cup=.26)


def external_egg_suspension_stalks(g, p):
    """Staggered ventral stalk cups, optionally carrying separate ova."""
    size, eggs = p["size"], p["eggs"]
    g.setup(finish="direct")
    for row in range(3):
        for column in range(4):
            x = .013 * (column - 1.5) + .0030 * (row % 2)
            z = .015 * (1 - row)
            offset = .0020 * sin(2.2 * column + 1.6 * row)
            root = V(x, .0025 - .0007 * abs(column - 1.5), z)
            end = root + V(.0016 * (column - 1.5), -.010 + offset, .0009 * (row - 1))
            curve = root.lerp(end, .53) + V(0, 0, .001 * cos(row + column))
            rings = []
            ring_stations = (
                (root + V(0, .0008, 0), .0025),
                (root, .0038), (root.lerp(curve, .46), .0029), (curve, .0022),
                (curve.lerp(end, .65), .0023), (end - V(0, -.0014, 0), .0035),
                (end, .00425), (end + V(0, -.0006, 0), .0041),
                (end + V(0, -.0002, 0), .00355), (end + V(0, .0012, 0), .0024),
                (end + V(0, .0016, 0), .0007),
            )
            for center, radius in ring_stations:
                rings.append([(center + V(radius * cos(a), 0, radius * sin(a))) * size
                              for a in (tau * i / 28 for i in range(28))])
            _closed_rings(g, rings)
            if eggs:
                g.slot("egg")
                center = end + V(.00021 * sin(column), -.0041, .00023 * cos(row))
                g.oval(center * size, V(.0046, .0047, .0045) * size, segs=24, rings=16)
                g.slot("base")


_PARTS_6 = [
    Part("shell_seated_foreflipper", "locomotion",
         "Cheloniid shoulder cuff and tapered digit-supported blade with elbow flex.",
         ["green turtle", "sea turtle", "foreflipper", "shell notch", "swim"],
         {**_SIZE, "flex": (0., 1., .30), "stroke": (-.73, .75, 0.)},
         shell_seated_foreflipper, orient="native", symmetry="pair", mirror=True,
         hint={"u": .74, "theta": -12.}),
    Part("rotating_hindflipper_foot", "locomotion",
         "Otariid hindfoot with an ankle transition and spread web for paddling and stance.",
         ["sea lion", "hindflipper", "foot", "webbing", "ankle"],
         {**_SIZE, "stance": (0., 1., .15), "splay": (0., 1., .66)},
         rotating_hindflipper_foot, orient="native", symmetry="pair", mirror=True,
         hint={"u": .16, "theta": -42.}, bones=_HINDFLIPPER_BONES),
    Part("stalked_camouflage_blades", "aesthetics",
         "Individually rooted stalks carrying lobed seadragon dermal blades.",
         ["leafy seadragon", "dermal", "stalk", "leaf", "camouflage"],
         {**_SIZE, "flow": (-1., 1., .10)}, stalked_camouflage_blades,
         orient="native", symmetry="pair", mirror=True, hint={"u": .37, "theta": 0.}),
    Part("external_egg_suspension_stalks", "aesthetics",
         "Staggered ventral cotylephores with cupped ends and optional ova.",
         ["banjo catfish", "egg", "cotylephore", "brood", "stalk"],
         {**_SIZE, "eggs": (0, 1, 1)}, external_egg_suspension_stalks,
         orient="native", symmetry="center", hint={"u": .56, "theta": -90.}, discrete=("eggs",)),
]


# --------------------------------------------------------------------------
# Local brood structures, axial paddles and dermal surface anatomy
# --------------------------------------------------------------------------

def closing_ventral_brood_folds(g, p):
    """Paired skin folds ending in inward-turned lips along a ventral seam."""
    size, opening, fill = p["size"], p["opening"], p["fill"]
    g.setup(finish="direct")
    for side in (-1, 1):
        rings = []
        for index in range(65):
            t = index / 64
            shape = .08 + .92 * sin(pi * t)**.52
            width = .0165 * shape
            depth = (.013 + .007 * fill) * shape
            root_x = .0035 + .015 * shape
            closure = .00028 + opening * width * .70
            seam = [
                (root_x, .0014), (root_x + .0020, -.0015),
                (root_x + (.0015 + .115 * opening * width) * shape, -depth * .42),
                (lerp(root_x, closure, .42), -depth * .86),
                (lerp(root_x, closure, .80), -depth * .99),
                (closure + .0014 * shape, -depth),
                (closure, -depth * .92), (closure + .00045 * shape, -depth * .72),
                (closure + .0018 * shape, -depth * .70),
                (closure + .0022 * shape, -depth * .83),
                (lerp(root_x, closure, .75), -depth * .85),
                (lerp(root_x, closure, .26), -depth * .60),
                (root_x - .00165, -depth * .29), (root_x - .00195, .0004),
            ]
            z = lerp(.084, -.084, t)
            rings.append([V(side * x, y, z) * size for x, y in seam])
        _closed_rings(g, rings)


_SNAKE_STATIONS = PchipInterpolator((0., .08, .20, .32, .43, .56, .69, .81, .91, 1.), (
    (.018, .014, -.002), (.017, .014, -.002), (.014, .0147, -.002),
    (.011, .0149, -.003), (.008, .0159, -.004), (.006, .0167, -.0036),
    (.005, .0143, -.0038), (.0038, .0107, -.0035), (.0024, .0062, -.0026),
    (.0006, .0009, -.001),
))


def solid_axial_swim_paddle(g, p):
    """A one-piece compressed tail with no seam between root and paddle."""
    size, bend = p["size"], p["bend"]
    g.setup(finish="direct")
    rings = []
    for i in range(75):
        t = i / 74
        width, height, y = _SNAKE_STATIONS(t)
        theta = bend * 1.15 * t**1.7
        z = -.132 * t * (1 - .18 * bend**2 * t**2)
        x = .073 * bend * t**2.25
        lateral = V(cos(theta), 0, sin(theta))
        ring = []
        for j in range(40):
            a = tau * j / 40
            # The two faces are broad, with a small thickness towards the top and bottom.
            transverse = width * sin(a) * (1. - .36 * t * abs(cos(a))**2)
            point = V(x, y + height * cos(a), z) + lateral * transverse
            ring.append(point * size)
        rings.append(ring)
    _closed_rings(g, rings)


def _inflated_flank(x, z, inflation):
    width = .094 * (1 + .25 * inflation)
    length = .088 * (1 + .18 * inflation)
    y = .022 * inflation - (.007 + .015 * inflation) * ((x / width)**2 + (z / length)**2)
    return V(x, y, z)


def pressure_erectile_dermal_spine_field(g, p):
    """A skin coupon carrying recessed roots that stand with local expansion."""
    size, inflation = p["size"], p["inflation"]
    g.setup(finish="direct")
    rings = []
    for index in range(32):
        t = index / 31
        z = lerp(.083, -.084, t) * (1 + .18 * inflation)
        width = .094 * (1 + .25 * inflation) * (.85 + .15 * sin(pi * t))
        ring = []
        for i in range(40):
            a = tau * i / 40
            shift = .0035 * (sin(a) - 1)
            surface = _inflated_flank(width * cos(a), z, inflation)
            ring.append((surface + UP * shift) * size)
        rings.append(ring)
    _closed_rings(g, rings)

    for row in range(5):
        for column in range(7):
            x = (.023 * (column - 3) + .006 * (row % 2)) * (1 + .25 * inflation)
            z = .029 * (2 - row) * (1 + .18 * inflation)
            root = _inflated_flank(x, z, inflation)
            side = _inflated_flank(x + .003, z, inflation) - root
            caudad = _inflated_flank(x, z - .003, inflation) - root
            normal = side.cross(caudad).normalized()
            rise = radians(13 + 65 * inflation)
            fan = (caudad.normalized() + RIGHT * (.055 * (column - 3))).normalized()
            direction = (fan * cos(rise) + normal * sin(rise)).normalized()
            length = .023 + .006 * cos(1.34 * row + .74 * column)
            heel = root - normal * .0027
            base = root + direction * .0034
            shaft = root + direction * (length * .51)
            tip = root + direction * length + normal * length * .08
            g.loft([point * size for point in (heel, base, shaft, tip)],
                   [radius * size for radius in (.0026, .00225, .00120, .00024)],
                   sides=11, density=4, up=RIGHT)


_CROC_TAIL_ROWS = (
    (.098, .036, .020), (.065, .032, .022), (.032, .027, .024),
    (.001, .019, .022), (-.030, 0., .026), (-.061, 0., .023),
    (-.091, 0., .019), (-.117, 0., .015),
)


def paired_to_single_caudal_scute_crest(g, p):
    """Short crocodilian scute run carrying the bilateral-to-median transition."""
    size, bend = p["size"], p["bend"]
    g.setup(finish="subsurf_low")
    for z, half_width, height in _CROC_TAIL_ROWS:
        sides = (-1, 1) if half_width else (0,)
        for side in sides:
            t = (.098 - z) / .215
            center = V(half_width * side + bend * .046 * t**2, .027 - .018 * t, z)
            n = V(side * .32, 1, .08)
            a = V(1, -side * .14, bend * .33 * t).normalized()
            f = a.cross(n).normalized()
            points = [
                center + f * .014 - n * .003,
                center + f * .012 + n * height * .19,
                center + f * .004 + n * height * .88,
                center - f * .003 + n * height,
                center - f * .008 + n * height * .68,
                center - f * .014 + n * height * .24,
                center - f * .017 - n * .002,
            ]
            g.slab([point * size for point in points], a, .009 * size, bulge=.22)


def pedicled_ribbed_denticle_field(g, p):
    """Magnified flank denticles carrying three longitudinal crown ribs apiece."""
    size, tilt = p["size"], p["tilt"]
    rotation = Matrix.Rotation(radians(29 * tilt), 3, "X")
    hinge = V(0, .003, -.0025)
    g.setup(finish="direct")
    for row in range(4):
        for col in range(5):
            x = .017 * (col - 2) + .008 * (row % 2)
            z = .019 * (1.5 - row)
            y = -.2 * (x*x + z*z)
            root = V(x, y, z)
            g.loft([(root + offset) * size for offset in (
                V(0, -.003, 0), V(0, -.0017, 0), V(0, .0013, -.0011), V(0, .0028, -.0025),
            )], [radius * size for radius in (.0038, .0044, .0018, .0025)], sides=14, density=3)

            rings = []
            for longitudinal, width, depth in (
                (-.0052, .0014, .0010), (-.0040, .0036, .0014),
                (-.0015, .0061, .0014), (.0020, .0071, .00135),
                (.0060, .0069, .00105), (.0091, .0054, .00067),
                (.0118, .0031, .00035), (.0131, .00078, .00022),
            ):
                ring = []
                for j in range(44):
                    a = tau * j / 44
                    lateral, vertical = width * cos(a), sin(a)
                    rib = sum(exp(-((lateral - offset * width) / .00065)**2) for offset in (-.54, 0., .54))
                    rib *= .00136 * max(0., vertical) * smoothstep(.001, .0045, width)
                    crown = V(lateral, .0030 + depth * vertical + rib, -longitudinal)
                    ring.append((root + hinge + rotation @ (crown - hinge)) * size)
                rings.append(ring)
            _closed_rings(g, rings)


_PARTS_7 = [
    Part("closing_ventral_brood_folds", "aesthetics",
         "Paired ventral pipefish tissue folds forming an inward-lipped longitudinal closure.",
         ["pipefish", "brood", "ventral", "pouch", "fold"],
         {**_SIZE, "opening": (0., 1., .15), "fill": (0., 1., .65)}, closing_ventral_brood_folds,
         orient="native", symmetry="center", hint={"u": .36, "theta": -90.}),
    Part("solid_axial_swim_paddle", "locomotion",
         "One continuous sea snake tail with a round root and flattened axial paddle.",
         ["sea snake", "tail", "paddle", "lateral", "keel"],
         {**_SIZE, "bend": (-1., 1., .12)}, solid_axial_swim_paddle,
         orient="native", symmetry="center", hint={"u": .02, "theta": 0.}),
    Part("pressure_erectile_dermal_spine_field", "aesthetics",
         "A local porcupinefish flank sample with skin-linked changes in dermal spine stance.",
         ["porcupinefish", "dermal", "skin", "spines", "inflation"],
         {**_SIZE, "inflation": (0., 1., .75)}, pressure_erectile_dermal_spine_field,
         orient="native", symmetry="center", hint={"u": .48, "theta": 90.}),
    Part("paired_to_single_caudal_scute_crest", "aesthetics",
         "Separate crocodilian dorsal scutes moving from two lateral ranks into one median crest.",
         ["crocodile", "caudal", "scute", "keel", "transition"],
         {**_SIZE, "bend": (-1., 1., 0.)}, paired_to_single_caudal_scute_crest,
         orient="native", symmetry="center", hint={"u": .22, "theta": 90.}),
    Part("pedicled_ribbed_denticle_field", "aesthetics",
         "Magnified shark skin denticles with distinct stalks and three-ribbed swept crowns.",
         ["mako", "denticle", "dermal", "riblet", "placoid"],
         {**_SIZE, "tilt": (0., 1., .20)}, pedicled_ribbed_denticle_field,
         orient="native", symmetry="center", hint={"u": .57, "theta": 90.}),
]


# --------------------------------------------------------------------------
# Local pelvic, anal and pectoral joints and an expanding ventral skin coupon
# --------------------------------------------------------------------------

def expandable_trunk_envelope(g, p):
    """A continuous ventrolateral skin section with fixed shoulder and tail borders."""
    size, inflation = p["size"], p["inflation"]
    g.setup(finish="direct")
    rings = []
    for i in range(67):
        t = i / 66
        middle = sin(pi * t)**1.55
        width = .046 + .023 * middle + .050 * inflation * middle
        y = .060 + .020 * middle + .085 * inflation * middle
        z = .142 - .284 * t
        ring = []
        samples = 48
        for j in range(2 * samples):
            outside = j < samples
            k = j if outside else 2 * samples - 1 - j
            a = lerp(-1.62, 1.62, k / (samples - 1))
            c, s = cos(a), sin(a)
            # Outer contour has a deep belly. The inner face follows its
            # expansion with a small reduction in skin thickness.
            depth = 0. if outside else .0038 - .0012 * inflation * middle
            x = (width - depth) * s
            vy = -(y - depth) * c - .020
            ring.append(V(x, vy, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_MUDSKIPPER_BONES = [{"name": "contact_fan", "pivot": (.054, -.047, -.011),
                      "axis": (0, 0, 1), "angle": 37.}]
_MUD_ROOT = PchipInterpolator((0., .25, .50, .75, 1.), (
    (.052, -.041, .002), (.058, -.047, -.003), (.060, -.052, -.012),
    (.058, -.055, -.021), (.053, -.052, -.024),
))
_MUD_TIPS = PchipInterpolator((0., .12, .31, .51, .71, .89, 1.), (
    (.089, -.060, .032), (.117, -.065, .022), (.133, -.067, .004),
    (.136, -.067, -.019), (.128, -.065, -.044), (.109, -.064, -.061),
    (.081, -.060, -.063),
))


def ground_contact_pectoral_crutch(g, p):
    """Short fleshy radial lever ending in a compliant mud-contact fan."""
    size, recovery = p["size"], p["recovery"]
    hinge = V(_MUDSKIPPER_BONES[0]["pivot"])
    g.pivots["contact_fan"] = hinge * size
    g.setup(finish="direct")
    centerline = [(-.009, .004, .006), (.015, -.006, .005), (.031, -.018, .000),
                  (.049, -.037, -.009), (.061, -.049, -.012)]
    g.loft([V(point) * size for point in centerline],
           [(a * size, b * size) for a, b in (
               (.016, .015), (.018, .015), (.013, .012), (.010, .009), (.009, .006),
           )], sides=28, density=9)
    g.use("contact_fan")
    g.setup(finish="direct")
    swing = Matrix.Rotation(radians(34 * recovery), 3, "Z")
    rings = []
    for i in range(105):
        t = i / 104
        root, edge = V(_MUD_ROOT(t)), V(_MUD_TIPS(t))
        ridge = (.5 + .5 * cos(tau * 15 * t))**4
        ring = []
        for j in range(26):
            a = tau * j / 26
            u = .5 + .5 * cos(a)
            point = root.lerp(edge, u)
            point.y += sin(a) * (.0008 + .0024 * (1 - u) + .00112 * ridge * sin(pi * u))
            point = hinge + swing @ (point - hinge)
            ring.append(point * size)
        rings.append(ring)
    _closed_rings(g, rings)


_CLASPER_BONES = [
    {"name": "shaft", "pivot": (.0035, -.001, -.018), "axis": (0, 1, 0), "angle": -25.},
    {"name": "terminal_fold", "pivot": (.004, -.004, -.102), "axis": (0, 0, 1), "angle": 38.},
]


def segmented_caudad_clasper(g, p):
    """Left pelvic seat, grooved cartilaginous shaft and mobile distal dermal fold."""
    size, release = p["size"], p["release"]
    for bone in _CLASPER_BONES:
        g.pivots[bone["name"]] = V(bone["pivot"]) * size
    g.setup(finish="subsurf_low")
    g.slab([V(point) * size for point in (
        (-.008, .001, .014), (.008, -.001, .018), (.030, -.003, .011),
        (.052, -.004, -.018), (.047, -.005, -.035), (.028, -.006, -.038),
        (.011, -.004, -.031), (-.008, -.002, -.021),
    )], UP, .009 * size, bulge=.32)

    g.use("shaft")
    g.setup(finish="direct")
    stations = (
        (.002, .011, .007, .00), (-.014, .010, .008, .02),
        (-.026, .009, .0065, .22), (-.043, .0078, .0055, .54),
        (-.061, .0071, .0054, .72), (-.077, .0078, .0062, .87),
        (-.091, .0095, .0065, 1.), (-.106, .0098, .0058, 1.),
        (-.119, .0076, .0044, .90), (-.128, .0037, .0028, .60),
        (-.131, .0013, .0011, .35),
    )
    profile = PchipInterpolator([-row[0] for row in stations],
                                [row[1:] for row in stations])
    rings = []
    for index in range(60):
        z = lerp(stations[0][0], stations[-1][0], index / 59)
        width, depth, gutter = profile(-z)
        ring = []
        for j in range(44):
            a = tau * j / 44
            x, dorsality = cos(a), max(0., sin(a))
            y = depth * (sin(a) - .95 * dorsality * gutter * exp(-(x / .24)**2))
            ring.append(V(.004 + width * x, y - .004, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)

    g.use("terminal_fold")
    g.setup(finish="subsurf_low")
    hinge = V(_CLASPER_BONES[1]["pivot"])
    rotation = Matrix.Rotation(radians(37 * release), 3, "Z")
    outline = (
        (.008, -.001, -.085), (.012, -.001, -.092), (.014, -.002, -.106),
        (.011, -.003, -.120), (.006, -.004, -.130), (.004, -.003, -.126),
        (.006, -.001, -.106), (.006, -.001, -.098),
    )
    g.leaf([(hinge + rotation @ (V(point) - hinge)) * size for point in outline],
           UP, .0035 * size, cup=.28)


_GONOPODIUM_BONES = [{"name": "anal_ray_bundle", "pivot": (0, -.001, .001),
                      "axis": (1, 0, 0), "angle": -91.}]


def modified_anal_ray_gonopodium(g, p):
    """Modified anal rays 3–5, a shared pivot and compact terminal features."""
    size, rotate = p["size"], p["rotate"]
    g.setup(finish="subsurf_low")
    base_outline = (
        (0., .003, .016), (0., -.006, .012), (0., -.012, .003),
        (0., -.009, -.015), (0., -.003, -.019), (0., .004, -.010),
    )
    g.slab([V(point) * size for point in base_outline], RIGHT, .0045 * size, bulge=.12)
    hinge = V(_GONOPODIUM_BONES[0]["pivot"])
    g.pivots["anal_ray_bundle"] = hinge * size
    motion = Matrix.Rotation(radians(-103 * rotate), 3, "X")
    g.use("anal_ray_bundle")
    g.setup(finish="direct")

    def moved(x, y, z):
        return (hinge + motion @ (V(x, y, z) - hinge)) * size

    for index, width in enumerate((.00215, .00157, .00135)):
        x = .0011 * (index - 1)
        y = -.0024 * (index - 1)
        path = []
        radii = []
        for sample in range(23):
            t = sample / 22
            path.append(moved(x * (1 - .61 * t), y - .012 * sin(pi * t * .70),
                              .005 - (.091 - .004 * index) * t))
            radius = width * (1 - .67 * t) * (1 + .13 * cos(tau * 9 * t))
            radii.append(radius * size)
        g.loft(path, radii, sides=12, density=2)
        if index > 0:
            z = -.080 + .0035 * index
            g.loft([moved(x * .40, y - .012, z), moved(x * 1.2, y - .016, z - .003),
                    moved(x * 1.4, y - .017, z - .002), moved(x, y - .016, z + .0010)],
                   [size * radius for radius in (.00115, .00102, .00064, .00023)],
                   sides=10, density=3)
        if index == 1:
            for tooth in range(5):
                z = -.057 - .00355 * tooth
                g.loft([moved(x, y - .011, z), moved(x, y - .014, z - .0019),
                        moved(x, y - .0144, z - .0023)],
                       [r * size for r in (.00075, .00040, .00015)], sides=8, density=2)


_PARTS_8 = [
    Part("expandable_trunk_envelope", "aesthetics",
         "Local puffer skin envelope widening continuously between fixed trunk borders.",
         ["pufferfish", "trunk", "abdomen", "inflation", "skin"],
         {**_SIZE, "inflation": (0., 1., .56)}, expandable_trunk_envelope,
         orient="native", symmetry="center", hint={"u": .52, "theta": -90.}),
    Part("ground_contact_pectoral_crutch", "locomotion",
         "Mudskipper pectoral lever with a separate distal hinge and ray-supported contact fan.",
         ["mudskipper", "pectoral", "crutch", "substrate", "fin"],
         {**_SIZE, "recovery": (0., 1., .08)}, ground_contact_pectoral_crutch,
         orient="native", symmetry="pair", mirror=True,
         hint={"u": .62, "theta": -34.}, bones=_MUDSKIPPER_BONES),
    Part("segmented_caudad_clasper", "aesthetics",
         "Catshark pelvic fin seat with longitudinally grooved clasper and terminal fold.",
         ["catshark", "clasper", "pelvic", "groove", "cartilage"],
         {**_SIZE, "release": (0., 1., .20)}, segmented_caudad_clasper,
         orient="native", symmetry="pair", mirror=True,
         hint={"u": .46, "theta": -68.}, bones=_CLASPER_BONES),
    Part("modified_anal_ray_gonopodium", "aesthetics",
         "A narrow bundle of three modified anal rays with a basal pivot and small terminal features.",
         ["mosquitofish", "gonopodium", "anal rays", "segmentation", "fin"],
         {**_SIZE, "rotate": (0., 1., .18)}, modified_anal_ray_gonopodium,
         orient="native", symmetry="center", hint={"u": .47, "theta": -90.}, bones=_GONOPODIUM_BONES),
]


# --------------------------------------------------------------------------
# Local dorsal lock and caudal spine studies, with rounded clay edges
# --------------------------------------------------------------------------

_TRIGGER_BONES = [
    {"name": "primary_spine", "pivot": (0, -.006, .027), "axis": (1, 0, 0), "angle": -75.},
    {"name": "locking_spine", "pivot": (.009, -.005, .008), "axis": (1, 0, 0), "angle": -63.},
]


def interlocking_dorsal_spines(g, p):
    """Two unequal spines with neighboring roots, a lock recess and receiving trough."""
    size, raised, release = p["size"], p["raised"], p["release"]
    g.setup(finish="direct")
    rings = []
    for i in range(42):
        t = i / 41
        z = lerp(.045, -.087, t)
        width = .013 + .020 * sin(pi * t)**.65
        depth = .012 + .013 * sin(pi * t)**.72
        ring = []
        for j in range(42):
            a = tau * j / 42
            x, top = cos(a), max(0., sin(a))
            recessed = .032 * top * exp(-(x / .77)**6) * sin(pi * t)**.46
            ring.append(V(width * x, -depth + depth * sin(a) - recessed, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)
    for bone in _TRIGGER_BONES:
        seat = V(bone["pivot"]) - UP * .014
        g.oval(seat * size, V(.0084, .017, .0082) * size, segs=22, rings=14)

    mount = V(_TRIGGER_BONES[0]["pivot"])
    g.pivots["primary_spine"] = mount * size
    g.use("primary_spine")
    g.setup(finish="direct")
    rotation = (Matrix.Rotation(radians(20 * (1 - raised * raised)), 3, "Y")
                @ Matrix.Rotation(radians(-76 * (1 - raised)), 3, "X"))
    primary = (
        (-.007, .0059, .0079, -.0007, 0.), (.004, .0071, .0098, -.0012, .34),
        (.013, .0067, .0099, -.0014, 1.), (.023, .0051, .0083, -.0029, .85),
        (.039, .0038, .0057, -.0062, .46), (.055, .0031, .0043, -.0094, .30),
        (.068, .0024, .0024, -.0136, .14), (.075, .0016, .0015, -.0178, .0),
    )
    profile = PchipInterpolator([row[0] for row in primary], [row[1:] for row in primary])
    rings = []
    for index in range(42):
        y = lerp(primary[0][0], primary[-1][0], index / 41)
        width, depth, shift, groove = profile(y)
        ring = []
        for i in range(42):
            a = tau * i / 42
            x, z = cos(a), sin(a)
            cut = depth * groove * .60 * max(0., -z) * exp(-(x / .39)**2)
            point = V(width * x, y, shift + depth * z + cut)
            ring.append((mount + rotation @ point) * size)
        rings.append(ring)
    _closed_rings(g, rings)

    mount = V(_TRIGGER_BONES[1]["pivot"])
    g.pivots["locking_spine"] = mount * size
    g.use("locking_spine")
    g.setup(finish="direct")
    rotation = (Matrix.Rotation(radians(-15 * (1 - raised * raised)), 3, "Y")
                @ Matrix.Rotation(radians(-92 * (1 - raised) - (25 * raised + 15 * sin(pi * raised)) * release), 3, "X"))
    # The staggered hinge carries a medial hook into the upright recess.
    g.loft([(mount + rotation @ V(x - .009 * min(1., max(0., y / .014)), y, z)) * size
            for x, y, z in (
        (0., -.004, -.0015), (0., .003, .0010), (0., .014, .0063),
        (0., .024, .0032), (0., .034, -.0032), (0., .042, -.0101),
        (0., .047, -.0132),
    )], [(a * size, b * size) for a, b in (
        (.0039, .0045), (.0043, .0047), (.0041, .0081), (.0034, .0045),
        (.0025, .0031), (.0017, .0021), (.0011, .0011),
    )], sides=20, density=6, up=V(0, 0, 1))


_TANG_BONES = [{"name": "caudal_spine", "pivot": (.005, 0., -.027),
                "axis": (0., 1., 0.), "angle": 51.}]


def folding_peduncular_scalpel(g, p):
    """One lateral body patch with a longitudinal pocket and a folding modified scale."""
    size, opened = p["size"], p["opened"]
    g.setup(finish="direct")
    rings = []
    for i in range(56):
        t = i / 55
        z = lerp(.056, -.051, t)
        width = .023 - .006 * t
        depth = .009 + .004 * sin(pi * t)
        ring = []
        for j in range(50):
            a = tau * j / 50
            y, outward = cos(a), sin(a)
            groove = .005 * exp(-(y / .26)**4) * max(0., outward)
            groove *= smoothstep(-.045, -.021, z) * (1 - smoothstep(.018, .044, z))
            x = -.003 + depth * outward - groove
            ring.append(V(x, width * y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)

    hinge = V(_TANG_BONES[0]["pivot"])
    g.pivots["caudal_spine"] = hinge * size
    g.use("caudal_spine")
    g.setup(finish="direct")
    rotation = Matrix.Rotation(radians(51 * opened), 3, "Y")
    stations = (
        (-.007, .0009, .0031, .0000), (.000, .00155, .0063, .0000),
        (.010, .0017, .0058, .0007), (.022, .00145, .0043, .0017),
        (.034, .00125, .0027, .0014), (.044, .0011, .0015, .0013),
        (.048, .0008, .0010, .0010),
    )
    rings = []
    for z, thickness, width, lift in stations:
        ring = []
        for j in range(26):
            a = tau * j / 26
            x = lift + thickness * cos(a)
            y = width * sin(a) - .0012 * z / .048
            ring.append((hinge + rotation @ V(x, y, z)) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_STING_ENVELOPE = PchipInterpolator((0., .10, .23, .38, .58, .73, .86, 1.), (
    (.0072, .0040, -.0031), (.0073, .0043, -.0017), (.0068, .0033, .0006),
    (.0069, .0027, .0031), (.0060, .0025, .0044), (.0047, .0022, .0047),
    (.0030, .0019, .0041), (.0012, .0010, .0034),
))


def barbed_caudal_sting(g, p):
    """A low tail-rooted spine with coarse recurved relief and a smooth buried root."""
    size = p["size"]
    g.setup(finish="direct")
    g.loft([V(0, y, z) * size for y, z in (
        (-.0044, .021), (-.0039, .009), (-.0046, -.003),
        (-.0049, -.014), (-.0053, -.026),
    )], [(width * size, height * size) for width, height in (
        (.005, .0031), (.010, .0044), (.0102, .0043), (.0086, .0035), (.0055, .0027),
    )], sides=28, density=6, up=UP)
    rings = []
    tooth_count = 12
    for i in range(117):
        t = i / 116
        width, depth, y = _STING_ENVELOPE(t)
        relief = .0015 * smoothstep(.17, .30, t) * (1 - smoothstep(.79, .98, t))
        phase = (tooth_count * t + .68) % 1.
        lobe = smoothstep(0., .22, phase) * (1 - smoothstep(.31, 1., phase))
        ring = []
        for j in range(30):
            a = tau * j / 30
            x, vertical = cos(a), sin(a)
            edge = relief * lobe * abs(x)**5
            center_ridge = .0009 * max(0., vertical) * (1 - abs(x))
            ring.append(V(x * (width + edge), y + vertical * depth + center_ridge,
                          lerp(.017, -.109, t)) * size)
        rings.append(ring)
    _closed_rings(g, rings)


_PARTS_9 = [
    Part("interlocking_dorsal_spines", "aesthetics",
         "Paired triggerfish dorsal spines, with a recessed first spine and shared supporting trough.",
         ["triggerfish", "dorsal", "spines", "groove", "lock"],
         {**_SIZE, "raised": (0., 1., .95), "release": (0., 1., .0)}, interlocking_dorsal_spines,
         orient="native", symmetry="center", hint={"u": .71, "theta": 90.}, bones=_TRIGGER_BONES),
    Part("folding_peduncular_scalpel", "aesthetics",
         "Folding surgeonfish caudal scale with a recessed flank pocket.",
         ["blue tang", "peduncle", "scale", "groove", "fold"],
         {**_SIZE, "opened": (0., 1., .73)}, folding_peduncular_scalpel,
         orient="native", symmetry="pair", mirror=True,
         hint={"u": .15, "theta": 0.}, bones=_TANG_BONES),
    Part("barbed_caudal_sting", "aesthetics",
         "Dorsal stingray tail seat and flat spine with rounded recurved edge relief.",
         ["stingray", "tail", "caudal", "spine", "serration"], _SIZE, barbed_caudal_sting,
         orient="native", symmetry="center", hint={"u": .24, "theta": 90.}),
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
    *_PARTS_9,
]
TRAITS = {
    **_TRAITS_1,
    **_TRAITS_3,
}
