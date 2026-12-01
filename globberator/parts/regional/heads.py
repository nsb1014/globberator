"""Head, face and feeding parts.

Part of the active library: these families appear in the palette and search
and are available to the AI loop.
"""
from math import cos, exp, pi, radians, sin
import math

from scipy.interpolate import PchipInterpolator

from .. import Part
from ...kit import BACK, RIGHT, UP, V, lerp, rot, smoothstep
from ..anatomy import _loft
from ..research_aesthetics import _closed_sections
from ..research_locomotion import _closed_rings


# --------------------------------------------------------------------------
# Cranial and feeding anatomy in the native +Y-up, +Z-forward frame
# --------------------------------------------------------------------------

SIZE = (.6, 1.8, 1)
FRONT = {"u": .89, "theta": -90}
DORSAL = {"u": .89, "theta": 90}


def seahorse_coronet(g, p):
    scale, height, lean = p["size"], p["height"], p["lean"]
    # Broad roof seat, narrower shaft, low flared rim and depressed crown.
    # The small undulations represent bony ridges on a blunt crown.
    stations = (
        (-.032, .004, .040, .056, 0.),
        (-.012, .001, .051, .061, 0.),
        (.004, -.003, .047, .056, 0.),
        (.020, -.010, .038, .045, 0.),
        (.042, -.018, .027, .032, .001),
        (.064, -.024, .026, .029, .004),
        (.078, -.026, .033, .034, .010),
        (.082, -.026, .032, .033, .012),
        (.078, -.026, .026, .027, .010),
        (.069, -.026, .018, .018, .004),
        (.068, -.026, .007, .007, 0.),
    )
    rings = []
    for y, z, width, depth, relief in stations:
        ring = []
        for i in range(40):
            a = math.tau * i / 40
            ridge = (.5 + .5 * cos(4 * a + .45)) ** 1.5
            crest = (y + relief * ridge) * height
            ring.append(V(width * cos(a), crest, z + depth * sin(a) - max(0., crest) * lean) * scale)
        rings.append(ring)
    g.setup(finish="subsurf_low")
    _closed_rings(g, rings)


def seahorse_suction_snout(g, p):
    scale, length, opening = p["size"], p["length"], p["opening"]
    outer = (
        (-.039, .010, .050, .056),
        (-.020, .008, .057, .055),
        (.000, .004, .050, .045),
        (.036, -.005, .039, .037),
        (.070, -.012, .031, .031),
        (.120, -.016, .028, .026),
        (.166, -.013, .028, .024),
        (.185, -.008, .035, .031),
        (.197, -.006, .037, .030),
        (.207, -.006, .031, .023),
    )
    aperture = .65 + .35 * opening
    inner = (
        (.210, -.006, .026 * aperture, .019 * opening),
        (.204, -.006, .022 * aperture, .016 * opening),
        (.189, -.007, .018 * aperture, .013 * opening),
        (.168, -.009, .014 * aperture, .010 * opening),
        (.150, -.011, .006 * aperture, .005 * opening),
    )
    angles = [pi / 2 - 2 * pi * index / 48 for index in range(48)]
    rings = [[(w * cos(a), y + d * sin(a), z * length) for a in angles]
             for z, y, w, d in outer + inner]
    g.setup(finish="subsurf_low")
    _closed_sections(g, rings, (0, .010, -.049 * length), (0, -.012, .146 * length), scale)


def monotreme_bill(g, p):
    scale, width, crown = p["size"], p["width"], p["crown"]
    upper = (
        (-.046, .088, .043, .015), (-.024, .138, .043, .011),
        (.000, .130, .031, .013), (.029, .100, .026, .008),
        (.068, .102, .023, .007), (.123, .112, .024, .005),
        (.176, .112, .021, .007), (.211, .102, .018, .009),
        (.231, .075, .014, .007), (.242, .045, .009, .006),
        (.249, .004, .002, .002),
    )
    lower = (
        (-.045, .081, -.028, .017), (-.018, .111, -.027, .020),
        (.021, .096, -.020, .015), (.070, .094, -.018, .012),
        (.126, .107, -.018, .011), (.179, .104, -.018, .010),
        (.212, .087, -.016, .007), (.233, .056, -.014, .005),
        (.240, .005, -.012, .002),
    )
    g.setup(finish="direct")
    _loft(g, scale, [(0, y, z) for z, _, y, _ in upper],
          [(w * width, d * crown) for _, w, _, d in upper], exponent=.56, sides=72, density=10)
    # Bound the indentation on the roof so dorsal nares never cut through the palate.
    for vertex in g.prims[-1].v:
        x, y, z = vertex / scale
        dx = abs(x) - .057 * width
        dz = z - .180
        along = .46 * dx + .89 * dz
        across = .89 * dx - .46 * dz
        profile = exp(-((along / .014) ** 2 + (across / .007) ** 2))
        vertex.y -= .014 * scale * profile * smoothstep(.022, .033, y)

    g.pivots["jaw"] = V(0, -.020, -.030) * scale
    g.use("jaw")
    g.setup(finish="direct")
    _loft(g, scale, [(0, y + .012 * smoothstep(-.023, .072, z), z) for z, _, y, _ in lower],
          [(w * width, d) for _, w, _, d in lower], exponent=.64, sides=40, density=6)


def bat_noseleaf(g, p):
    scale, spear, spread = p["size"], p["spear"], p["spread"]
    g.setup(finish="direct")
    g.oval(V(0, -.006, .012) * scale, (.095 * spread * scale, .046 * scale, .039 * scale),
           segs=88, rings=45)
    for vertex in g.prims[-1].v:
        x, y, z = vertex / scale
        x /= spread
        front = smoothstep(.016, .039, z)
        radius = ((x / .069) ** 2 + ((y + .001) / .035) ** 2) ** .5
        horseshoe = .011 * exp(-((radius - .94) / .20) ** 2) * (1 - .72 * smoothstep(.011, .030, y))
        dx = abs(x) - .029
        tilt = y + .005 - .33 * dx
        nares = .029 * exp(-((dx / .020) ** 2 + (tilt / .009) ** 2))
        septum = .006 * exp(-((x / .012) ** 2 + ((y + .006) / .021) ** 2))
        vertex.z += scale * front * (horseshoe + septum - nares)

    blade = ((.014, .022, .024, .020), (.036, .015, .040, .020),
             (.065, .007, .052, .016), (.096, .003, .047, .013),
             (.127, .006, .035, .012), (.157, .012, .021, .011),
             (.179, .022, .009, .006), (.187, .026, .002, .002))
    _loft(g, scale, [(0, y * spear, z) for y, z, _, _ in blade],
          [(w, d) for _, _, w, d in blade], up=BACK, sides=36, exponent=.72)


def sawfish_toothed_rostrum(g, p):
    scale, taper = p["size"], p["taper"]
    length = .674
    # The toothless continuation widens under the preorbital head. It gives the
    # host a long, curved contact rather than exposing the end of a short peg.
    stations = (-.285, -.267, -.242, -.213, -.182, -.150, -.116, -.068, 0,
                .12, .32, .57, .78, .91, .96, .982, .994, 1)
    widths = (.015, .049, .073, .083, .074, .065, .061, .055, .048,
              .046, .043, .040, .036, .032, .029, .027, .022, .009)
    depths = (.010, .025, .039, .043, .0435, .038, .031, .024, .018,
              .016, .014, .012, .009, .007, .006, .005, .004, .002)
    heights = (.016, .015, .013, .009, .004, .001, .001, .000, .000,
               .002, .005, .010, .015, .018, .019, .020, .021, .021)
    width_at = PchipInterpolator(stations, [w * (1 - taper * max(0, s)) for s, w in zip(stations, widths)])
    depth_at = PchipInterpolator(stations, depths)
    height_at = PchipInterpolator(stations, heights)
    samples = {*stations, *(i / 44 for i in range(-12, 44))}
    # The base of an awl-like tooth lies slightly anterior to its apex.
    # Use thin bases to preserve the exposed blade between successive teeth.
    tooth_profile = ((-.135, 0), (-.080, .60), (0, 1), (.115, .58), (.255, .27), (.315, 0))
    rows = {}
    for side, parameter in ((1, "left_teeth"), (-1, "right_teeth")):
        count = round(p[parameter])
        fractions = [index / (count - 1) for index in range(count)]
        centers = [.026 + .951 * (f + .53 * f * (1 - f)) for f in fractions]
        z_values, reaches = [stations[0]], [0]
        for center, fraction in zip(centers, fractions):
            spacing = .951 * (1.53 - 1.06 * fraction) / (count - 1)
            # The DNA-confirmed Naples rostrum's longest crown is 3.8% of TRL
            # (Fioravanti et al. 2023, table 1).
            tooth = (.0205 + .0057 * sin(pi * fraction)) * (1 - .38 * fraction ** 3)
            for offset, reach in tooth_profile:
                z_values.append(round(center + spacing * offset, 7))
                reaches.append(tooth * reach)
        rows[side] = PchipInterpolator(z_values + [1], reaches + [0])
        samples.update(z_values)

    profile = []
    for angle in (pi / 2 - 2 * pi * i / 24 for i in range(24)):
        x, y = cos(angle), sin(angle)
        side = 1 if x >= 0 else -1
        profile.append((x, y, side))
    rings = []
    ordered_samples = []
    for station in sorted(samples):
        if not ordered_samples or station - ordered_samples[-1] > 1e-5:
            ordered_samples.append(station)
    for station in ordered_samples:
        width, depth = float(width_at(station)), float(depth_at(station))
        center_y = float(height_at(station))
        reach = {side: max(0.0, float(row(station))) for side, row in rows.items()}
        section = 1 - .28 * smoothstep(-.16, 0, station)
        rings.append([(side * (abs(x) ** section * width + reach[side] * abs(x) ** 16),
                       center_y + depth * (1 if y >= 0 else -1) * abs(y) ** section,
                       length * station)
                      for x, y, side in profile])
    g.setup(finish="direct")
    _closed_sections(g, rings, (0, .016, -.297 * length), (0, .021, 1.002 * length), scale)


def anglerfish_esca_on_illicium(g, p):
    scale, flex = p["size"], p["flex"]
    g.setup(finish="direct")
    _loft(g, scale, [(0, -.019, -.050), (0, -.014, -.022), (0, -.007, .002),
                     (0, -.014, .016)],
          [(.010, .009), (.020, .014), (.011, .011), (.006, .007)], sides=22)
    g.pivots["illicium"] = V(0, -.004, 0) * scale
    g.use("illicium")
    g.setup(voxel=.00085 * scale, detail=2.6, smooth=.26)
    tip = V(0, .215 - .080 * flex, .213 + .078 * flex)
    _loft(g, scale, [(0, -.011, 0), (0, .039, .007), (0, .110, .053),
                     (0, .179 - .021 * flex, .115 + .008 * flex),
                     (0, .213 - .057 * flex, .169 + .040 * flex), tip],
          [(.009, .009), (.0078, .0072), (.006, .006),
           (.0050, .0047), (.0041, .0041), (.004, .004)], sides=20, density=6)
    for side in (-1, 1):
        points = [(side * x, y, z) for x, y, z in (
            (0, .000, -.007), (.009, -.002, .007), (.019, -.007, .017),
            (.026, -.021, .021), (.029, -.038, .019), (.025, -.047, .015))]
        _loft(g, scale, [tip + V(point) for point in points],
              [(.004, .005), (.012, .006), (.013, .006), (.011, .005),
               (.007, .0032), (.0014, .0014)], sides=22, density=5, up=BACK)


def rhinoceros_beetle_opposed_horns(g, p):
    scale, reach = p["size"], p["reach"]
    g.setup(voxel=.00165 * scale, detail=2.2, smooth=.30)
    _loft(g, scale, [(0, .017, -.063), (0, .047, -.034), (0, .078, .008),
                     (0, .107, .059), (0, .129, .127 * reach), (0, .128, .241 * reach),
                     (0, .106, .332 * reach), (0, .067, .406 * reach),
                     (0, .041, .444 * reach)],
          [(.037, .040), (.058, .049), (.050, .043), (.037, .035), (.027, .027),
           (.018, .021), (.014, .017), (.009, .012), (.0016, .003)], sides=32, density=6)
    for side in (-1, 1):
        _loft(g, scale, [(side * .013, .112, .171 * reach), (side * .021, .086, .181 * reach),
                         (side * .018, .058, .192 * reach)],
              [(.014, .014), (.013, .012), (.0019, .002)], sides=16, density=5, up=BACK)

    g.pivots["head"] = V(0, -.030, -.017) * scale
    g.use("head")
    g.setup(voxel=.0015 * scale, detail=2.1, smooth=.28)
    _loft(g, scale, [(0, -.054, -.029), (0, -.053, .010), (0, -.051, .065),
                     (0, -.051, .123 * reach), (0, -.040, .208 * reach),
                     (0, -.012, .291 * reach), (0, .016, .343 * reach),
                     (0, .044, .375 * reach)],
          [(.034, .026), (.054, .039), (.039, .028), (.027, .019),
           (.022, .015), (.016, .012), (.011, .008), (.002, .0025)], sides=30, density=6)
    for y, z, height in ((-.041, .130, .044), (-.032, .203, .040), (-.014, .269, .031)):
        _loft(g, scale, [(0, y, z * reach), (0, y + height * .56, (z + .004) * reach),
                         (0, y + height, (z + .010) * reach)],
              [(.019, .017), (.012, .009), (.0017, .0017)], up=BACK, sides=16, density=4)


def pelican_expandable_buccal_pouch(g, p):
    scale, spread, depth = p["size"], p["spread"], p["depth"]
    stations = (
        (-.085, .032, -.069, .024), (-.058, .074, -.061, .069),
        (-.009, .100, -.041, .137), (.056, .107, -.029, .172),
        (.129, .101, -.019, .170), (.218, .089, -.011, .154),
        (.304, .070, -.006, .121), (.382, .050, -.002, .083),
        (.446, .035, .000, .045), (.493, .022, .002, .020),
        (.515, .010, .001, .009), (.526, .002, .000, .002),
    )
    rings = []
    for z, width, seam, drop in stations:
        t = (z + .085) / .611
        width *= .90 + .10 * spread + .47 * spread * sin(pi * t)
        drop *= depth
        fractions = [cos(pi * i / 40) for i in range(40, -1, -1)]
        outer = []
        inside = []
        for x in fractions:
            wall = max(0.0, 1 - x * x) ** .70
            fold = .0025 * (1 - .67 * depth) * wall * sin(28 * t + 2 * x)
            y = seam - drop * wall + fold
            outer.append((width * x, y - .0038, z))
            inside.append((width * x, y + .0038, z))
        rings.append(inside + list(reversed(outer)))

    g.setup(finish="subsurf_low", slot_finish={"jaw_rim": "direct"})
    _closed_sections(g, rings, (0, -.069 - .024 * depth, -.090), (0, .000, .529), scale)
    g.slot("jaw_rim")
    for side in (-1, 1):
        rim = [(side * width * (.90 + .10 * spread + .47 * spread * sin(pi * (z + .085) / .611)),
                seam, z) for z, width, seam, _ in stations]
        _loft(g, scale, rim,
              [(radius, .83 * radius) for radius in (.010, .011, .010, .009, .0085, .008,
                                                    .007, .006, .0055, .005, .004, .0028)],
              sides=14, density=5)


def racked_baleen_plates(g, p):
    scale, count, curtain = p["size"], round(p["plates"]), p["curtain"]
    g.setup(finish="direct")
    rail = ((.139, -.004, -.185), (.144, .006, -.117), (.147, .008, -.010),
            (.135, .007, .141), (.106, .004, .267), (.069, .002, .356),
            (.035, -.001, .412), (.010, -.003, .435))
    half_width_at = PchipInterpolator([z for _, _, z in rail], [x for x, _, _ in rail])
    for side in (-1, 1):
        _loft(g, scale, [(side * x, y, z) for x, y, z in rail],
              [(.023, .021), (.027, .021), (.027, .018), (.025, .017),
               (.022, .016), (.017, .016), (.008, .009), (.003, .004)],
              sides=16, density=4)
        for index in range(count):
            t = (index + .5) / count
            z = -.174 + .601 * t
            x = float(half_width_at(z))
            drop = (.037 + .135 * sin(pi * t) ** .81) * curtain
            broad = min(.025 + .049 * sin(pi * t) ** .70, max(.004, x - .022))
            reach = min(.004 + .030 * sin(pi * t), broad * .55)
            plate_x = x - .019
            outline = [(side * (plate_x + dx), y, z + dz) for dx, y, dz in (
                (-broad, .008, -.001), (.034, .009, .002), (.033, -.24 * drop, .006),
                (.026, -.57 * drop, .010), (.009, -drop, .014),
                (-reach, -.83 * drop, .010), (-(broad - .010), -.40 * drop, .006))]
            g.slab([V(pt) * scale for pt in outline], BACK,
                   min(.0046, .25 * .601 / count) * scale, bulge=.24)
            for fringe in (.28, .56, .86):
                y = -drop * (.40 + .43 * fringe)
                root_x = side * (plate_x - (broad - .010) * (1 - fringe) - reach * fringe + .001)
                root_z = z + .006 + .004 * fringe
                fringe_len = (.007 + .013 * fringe) * min(1, drop / .09, 8 * x)
                _loft(g, scale,
                      [(root_x, y, root_z), (root_x - side * fringe_len * .45, y - fringe_len * .5, root_z + .001),
                       (root_x - side * fringe_len, y - fringe_len, root_z + .002)],
                      [(.0015, .0011), (.0011, .0009), (.00055, .00048)],
                      sides=5, density=1)


_PARTS_1 = [
    Part("seahorse_coronet", "aesthetics", "Compact median cranial column with a blunt dwarf-seahorse crown.",
         ["seahorse", "coronet", "column", "skull"], {"size": SIZE, "height": (.75, 1.30, 1), "lean": (-.15, .24, .03)},
         seahorse_coronet, orient="native", hint=DORSAL, symmetry="center"),
    Part("seahorse_suction_snout", "feeding", "Slender cranial tube with an inset terminal oral cavity.",
         ["seahorse", "suction", "mouth", "tube"], {"size": SIZE, "length": (.75, 1.32, 1), "opening": (.28, 1, .73)},
         seahorse_suction_snout, orient="native", hint=FRONT, symmetry="center"),
    Part("monotreme_bill", "sensory", "Flattened sensory bill with a bill shield and paired dorsal nostrils.",
         ["platypus", "monotreme", "bill", "nares"], {"size": SIZE, "width": (.85, 1.2, 1), "crown": (.75, 1.25, 1)},
         monotreme_bill, orient="native", hint=FRONT, symmetry="center",
         bones=[{"name": "jaw", "pivot": (0, -.020, -.030), "axis": (1, 0, 0), "angle": 16}]),
    Part("bat_noseleaf", "sensory", "Thin facial spear and raised horseshoe surrounding paired nostrils.",
         ["bat", "phyllostomid", "noseleaf", "echolocation"], {"size": SIZE, "spear": (.76, 1.25, 1), "spread": (.8, 1.25, 1)},
         bat_noseleaf, orient="native", hint=FRONT, symmetry="center"),
    Part("sawfish_toothed_rostrum", "feeding", "Flat anterior rostrum with independently counted lateral tooth rows.",
         ["sawfish", "rostrum", "denticles", "ray"], {"size": SIZE, "taper": (.05, .34, .15),
                                                   "left_teeth": (22, 29, 26), "right_teeth": (22, 29, 25)},
         sawfish_toothed_rostrum, orient="native", hint={"u": .996, "theta": 90}, symmetry="center",
         discrete=("left_teeth", "right_teeth")),
    Part("anglerfish_esca_on_illicium", "feeding", "Pivoted median dorsal ray carrying a bifid terminal bait.",
         ["monkfish", "anglerfish", "illicium", "esca", "lure"], {"size": SIZE, "flex": (0, 1, .30)},
         anglerfish_esca_on_illicium, orient="native", hint=DORSAL, symmetry="center",
         bones=[{"name": "illicium", "pivot": (0, -.004, 0), "axis": (1, 0, 0), "angle": 40}]),
    Part("rhinoceros_beetle_opposed_horns", "aesthetics", "Opposed cephalic and pronotal horns on distinct roots.",
         ["beetle", "dynastes", "head", "pronotum", "horns"], {"size": SIZE, "reach": (.80, 1.25, 1)},
         rhinoceros_beetle_opposed_horns, orient="native", hint=FRONT, symmetry="center",
         bones=[{"name": "head", "pivot": (0, -.030, -.017), "axis": (1, 0, 0), "angle": -4}]),
    Part("pelican_expandable_buccal_pouch", "feeding", "Open dependent scoop spanning the bowing lower mandible.",
         ["pelican", "bill", "lower jaw", "gular pouch"], {"size": SIZE, "spread": (0, 1, .50), "depth": (.24, 1, .66)},
         pelican_expandable_buccal_pouch, orient="native", hint=FRONT, symmetry="center"),
    Part("racked_baleen_plates", "feeding", "Paired palatal racks with transverse plates and medial fringes.",
         ["humpback", "whale", "baleen", "filter", "palate"], {"size": SIZE, "plates": (22, 48, 39), "curtain": (.65, 1.4, 1)},
         racked_baleen_plates, orient="native", hint=FRONT, symmetry="pair", discrete=("plates",)),
]

_TRAITS_1 = {
    "seahorse_coronet": {"function": "display", "construction": "rigid", "shape": "knobbed cranial column"},
    "seahorse_suction_snout": {"function": "feed", "construction": "deformable", "shape": "tube with terminal opening"},
    "monotreme_bill": {"function": "sense", "construction": "rigid", "shape": "broad oval bill with dorsal nares"},
    "bat_noseleaf": {"function": "sense", "construction": "deformable", "shape": "nose spear and narial horseshoe"},
    "sawfish_toothed_rostrum": {"function": "feed", "construction": "rigid", "shape": "flat rostral blade with lateral teeth"},
    "anglerfish_esca_on_illicium": {"function": "feed", "construction": "deformable", "shape": "curved ray with bifid bait"},
    "rhinoceros_beetle_opposed_horns": {"function": "display", "construction": "rigid", "shape": "opposed head and pronotal horns"},
    "pelican_expandable_buccal_pouch": {"function": "feed", "construction": "deformable", "shape": "open scoop suspended from bowing jaw"},
    "racked_baleen_plates": {"function": "feed", "construction": "rigid", "shape": "paired palatal curtains of transverse plates"},
}


# --------------------------------------------------------------------------
# Isolated vertebrate oral, respiratory, sensory and display anatomy parts
# --------------------------------------------------------------------------

SIZE_2 = (.65, 1.65, 1.)
FRONT_2 = {"u": .91, "theta": -90}
SIDE = {"u": .91, "theta": 0}
CROWN = {"u": .99, "theta": 90}


def hinged_gill_cover(g, p):
    """One arched cheek plate with its anterior edge fixed at the hinge."""
    scale, spread = p["size"], p["width"]
    # Viewed along the anatomical lateral axis, anterior is toward +Z.
    perimeter = ((-.006, .101, .042), (.025, .092, -.018), (.062, .066, -.087),
                 (.066, .065, -.115), (.069, .053, -.139), (.068, .037, -.140),
                 (.063, .026, -.119), (.058, .012, -.113), (.048, -.018, -.100),
                 (.033, -.057, -.083), (.015, -.090, -.044), (-.005, -.086, .019),
                 (-.009, -.061, .037), (-.008, -.021, .043), (-.008, .036, .043),
                 (-.007, .079, .043))
    pivot = V(-.010, 0, .041)
    g.pivots["operculum"] = pivot * scale
    g.setup(finish="direct")
    g.oval(V(-.014, .001, .039) * scale, (.012 * scale, .080 * scale, .012 * scale),
           segs=26, rings=16)
    g.use("operculum")
    g.setup(finish="subsurf_low")
    rotate = rot(UP, -radians(p["open_deg"]))
    outline = [scale * (pivot + rotate @ (V(x, y, pivot.z + (z - pivot.z) * spread) - pivot))
               for x, y, z in perimeter]
    g.slab(outline, rotate @ RIGHT, .018 * scale, bulge=.82)


def bill_edge_filter(g, p):
    """Short opposing jaw rims bearing staggered coarse marginal lamellae."""
    scale, count, gape = p["size"], round(p["lamellae"]), p["gape"]
    rail = ((.046, .022, -.052), (.058, .018, -.021), (.061, .008, .020),
            (.056, -.009, .060), (.047, -.025, .098), (.032, -.036, .126),
            (.021, -.041, .145))
    for bone, up in (("self", 1), ("jaw", -1)):
        g.use(bone)
        g.setup(finish="direct")
        g.pivots["jaw"] = V(0, 0, -.052) * scale
        for side in (-1, 1):
            _loft(g, scale, [(side * x, y + up * (.014 + gape * (z + .06)), z) for x, y, z in rail],
                  [(k, .61 * k) for k in (.007, .012, .014, .014, .013, .011, .005)],
                  up=UP, sides=16, density=4)
            step = (len(rail) - 1) / (count + 1)
            for index in range(count):
                t = (index + (1.2 if up > 0 else .68)) * step
                station = int(t)
                a, b = V(rail[station]), V(rail[station + 1])
                x, y, z = a.lerp(b, t - station)
                base = y + up * (.011 + gape * (z + .06))
                height = (.010 + .009 * sin(pi * t / 6)) * (1 if up > 0 else .75)
                outline = [(side * x, base + up * .004, z), (side * (x + .005), base - up * .003, z),
                           (side * (x + .005), base - up * height * .75, z + .0012),
                           (side * (x + .001), base - up * height, z + .0021),
                           (side * (x - .004), base - up * height * .75, z + .001),
                           (side * (x - .005), base + up * .004, z)]
                g.slab([V(point) * scale for point in outline], BACK, .0024 * scale, bulge=.25)


def annular_suction_mouth(g, p):
    """An annular flaring oral cup with circlet teeth and a recessed center."""
    scale, flare, depth = p["size"], p["flare"], p["depth"]
    stations = ((-.057, .023), (-.047, .045), (-.026, .062), (-.009, .079),
                (.012, .101), (.041, .123), (.063, .137), (.072, .138),
                (.079, .129), (.074, .118), (.064, .105), (.052, .081),
                (.032, .053), (.016, .035), (.010, .023), (.010, .010))

    def oral_position(radius, z, a):
        # The disc is slightly oval and lower rim projects farther in profile.
        return (flare * radius * cos(a), flare * radius * 1.06 * sin(a),
                depth * (z - .10 * radius * sin(a)))

    angles = [pi / 2 - 2 * pi * i / 64 for i in range(64)]
    g.setup(finish="direct")
    rings = [[oral_position(radius, z, a) for a in angles] for z, radius in stations]
    _closed_sections(g, rings, (0, 0, -.063 * depth), (0, 0, .010 * depth), scale)
    for radius, bed, count, length in ((.036, .018, 9, .016), (.061, .037, 15, .017),
                                       (.087, .055, 23, .012), (.107, .065, 33, .008)):
        for index in range(count):
            a = 2 * pi * (index + .3) / count
            base = V(oral_position(radius, bed, a))
            inward = V(-cos(a), -sin(a), 0)
            _loft(g, scale, [base, base + .36 * length * (BACK + .24 * inward),
                             base + length * (.85 * BACK + .45 * inward)],
                  [(length * .22, length * .24), (length * .18, length * .16),
                   (length * .035, length * .033)], sides=7, density=1)
    for index in range(46):
        a = 2 * pi * (index + .5) / 46
        radial = V(cos(a), sin(a), 0)
        base = V(oral_position(.130, .075, a))
        _loft(g, scale, [base - .003 * BACK, base + .002 * (radial + BACK),
                         base + .005 * (.7 * radial + BACK)],
              [(.0019, .0019), (.0016, .0014), (.00055, .00065)], sides=6, density=1)


def crossed_bill_tips(g, p):
    """Opposing curved ramphothecae with lateral overlap in the closed pose."""
    scale, twist, gape = p["size"], p["crossing"], p["gape_deg"]
    upper = ((-.017, 0, .020, .027, .018), (0, 0, .022, .036, .021),
             (.027, .002, .021, .030, .019), (.057, .009, .019, .022, .015),
             (.078, .024, .006, .013, .011), (.098, .028, -.014, .008, .007),
             (.111, .027, -.044, .0035, .0033), (.113, .028, -.048, .0012, .0014))
    lower = ((-.017, 0, -.022, .028, .018), (0, 0, -.025, .031, .018),
             (.031, -.002, -.022, .027, .015), (.050, -.009, -.022, .021, .013),
             (.074, -.022, -.008, .012, .008), (.090, -.028, .012, .007, .005),
             (.102, -.026, .029, .0028, .0026), (.104, -.027, .032, .0011, .0012))
    jaw = V(0, -.015, -.016)
    g.pivots["jaw"] = jaw * scale
    for name, stations in (("self", upper), ("jaw", lower)):
        g.use(name)
        g.setup(finish="direct")
        rotation = rot(RIGHT, radians(gape) if name == "jaw" else 0)
        _loft(g, scale, [jaw + rotation @ (V(x * twist, y, z) - jaw) for z, x, y, _, _ in stations],
              [(w, d) for _, _, _, w, d in stations], up=UP, sides=28, density=5, exponent=.77)


def deployable_feather_crown(g, p):
    """Paired overlapping, forward-curving crown feathers with sweep control."""
    scale, raised, reach = p["size"], p["deploy"], p["reach"]
    g.setup(finish="direct")
    roots = ((.010, -.004, -.052, .084, 3), (.014, .001, -.033, .118, -5),
             (.020, .006, -.014, .146, -15), (.023, .004, .006, .124, -23))
    feather = ((0, -.010, 0), (.021, .10, -.038), (.034, .36, -.064),
               (.034, .65, -.008), (.027, .85, .104), (.012, .98, .207), (.006, 1, .234))
    for side in (-1, 1):
        for root_x, root_y, root_z, length, fan in roots:
            root = V(root_x * side, root_y, root_z)
            rotation = rot(RIGHT, -radians(77 - raised * (67 - fan)))
            _loft(g, scale,
                  [root + rotation @ (V(side * x, y, z) * length * reach) for x, y, z in feather],
                  [(length * reach * w, length * reach * d) for w, d in
                   ((.041, .021), (.079, .022), (.097, .025), (.085, .023), (.058, .018),
                    (.022, .011), (.007, .005))],
                  up=BACK, sides=18, density=5, exponent=.77)


def rotating_ocular_turret(g, p):
    """A co-rotating round eyelid with a small forward eye aperture."""
    scale, yaw, pitch = p["size"], p["yaw_deg"], p["pitch_deg"]
    g.setup(finish="direct")
    # Fixed basal collar keeps the attachment invariant while the visible lid turns.
    g.oval(V(0, 0, -.010) * scale, (.058 * scale, .052 * scale, .031 * scale),
           segs=38, rings=22)
    pivot = V(0, 0, -.009)
    g.pivots["turret"] = pivot * scale
    g.use("turret")
    g.setup(finish="direct")
    stations = ((-.043, .013), (-.039, .032), (-.029, .046), (-.011, .054),
                (.011, .052), (.029, .043), (.044, .032), (.051, .025), (.055, .020),
                (.057, .0145), (.055, .0105), (.050, .0094), (.051, .0086), (.056, .006),
                (.059, .003))
    angles = [pi / 2 - 2 * pi * i / 48 for i in range(48)]
    rotate = rot(UP, radians(yaw)) @ rot(RIGHT, -radians(pitch))

    def turn(x, y, z):
        return pivot + rotate @ (V(x, y, z) - pivot)

    rings = [[turn(radius * cos(a), .94 * radius * sin(a), z) for a in angles] for z, radius in stations]
    _closed_sections(g, rings, turn(0, 0, -.049), turn(0, 0, .060), scale)


_PARTS_2 = [
    Part("hinged_gill_cover", "sensory", "Arched opercular plate on an anterior hinge with a free rear edge.",
         ["operculum", "bluegill", "gill", "respiration"],
         {"size": SIZE_2, "width": (.78, 1.19, 1.), "open_deg": (0., 23., 5.)}, hinged_gill_cover,
         orient="native", mirror=True, hint=SIDE, symmetry="pair",
         bones=[{"name": "operculum", "pivot": (-.010, 0, .041), "axis": (0, 1, 0), "angle": -15}]),
    Part("bill_edge_filter", "feeding", "Opposing bill margins with staggered hooked lamellar rows.",
         ["flamingo", "bill", "filter", "lamellae"],
         {"size": SIZE_2, "lamellae": (16, 34, 24), "gape": (.02, .16, .065)}, bill_edge_filter,
         orient="native", hint=FRONT_2, symmetry="center", discrete=("lamellae",),
         bones=[{"name": "jaw", "pivot": (0, 0, -.052), "axis": (1, 0, 0), "angle": 8}]),
    Part("annular_suction_mouth", "feeding", "Rimmed suction disc with a deep oral bowl and circlet teeth.",
         ["lamprey", "sucking disc", "annular", "oral teeth"],
         {"size": SIZE_2, "flare": (.78, 1.22, 1.), "depth": (.72, 1.2, 1.)}, annular_suction_mouth,
         orient="forward", hint=FRONT_2, symmetry="center"),
    Part("crossed_bill_tips", "feeding", "Hooked opposing bill tips that cross sideways past each other.",
         ["bill", "crossbill", "cone", "feeding"],
         {"size": SIZE_2, "crossing": (.86, 1.25, 1.), "gape_deg": (0., 19., 3.)}, crossed_bill_tips,
         orient="native", hint=FRONT_2, symmetry="center",
         bones=[{"name": "jaw", "pivot": (0, -.015, -.016), "axis": (1, 0, 0), "angle": 14}]),
    Part("deployable_feather_crown", "aesthetics", "Paired curved crest feathers folding toward the nape.",
         ["crest", "display", "cockatoo", "feathers"],
         {"size": SIZE_2, "deploy": (0., 1., .85), "reach": (.75, 1.25, 1.)}, deployable_feather_crown,
         orient="native", hint=CROWN, symmetry="center"),
    Part("rotating_ocular_turret", "sensory", "Rotating ocular skin turret with an inset eye aperture.",
         ["eye", "chameleon", "turret", "orbit"],
         {"size": SIZE_2, "yaw_deg": (-32., 32., 12.), "pitch_deg": (-24., 24., 5.)}, rotating_ocular_turret,
         orient="forward", mirror=True, hint=SIDE, symmetry="pair",
         bones=[{"name": "turret", "pivot": (0, 0, -.009), "axis": (0, 1, 0), "angle": 22}]),
]
_TRAITS_2 = {
    "hinged_gill_cover": {"function": "breathe", "construction": "rigid", "shape": "anterior hinge and curved gill cover"},
    "bill_edge_filter": {"function": "feed", "construction": "rigid", "shape": "opposing rails with hooked lamellae"},
    "annular_suction_mouth": {"function": "feed", "construction": "deformable", "shape": "annular oral cup with circumoral teeth"},
    "crossed_bill_tips": {"function": "feed", "construction": "rigid", "shape": "opposed bills with a lateral overcross"},
    "deployable_feather_crown": {"function": "display", "construction": "deformable", "shape": "folding paired crown feathers"},
    "rotating_ocular_turret": {"function": "sense", "construction": "rigid", "shape": "orbital turret with a small aperture"},
}


# --------------------------------------------------------------------------
# Additional isolated vertebrate head attachments
# --------------------------------------------------------------------------

FRONT_3 = {"u": .96, "theta": -90}


def lateral_headfoil_sensor_seats(g, p):
    """Continuous transversely swept sensor housing with anterior indentations."""
    scale, spread, notch = p["size"], p["spread"], p["notch"]
    # Lateral positions, leading and rear edges, and dorsoventral half-heights.
    half = ((0, .105, -.093, .032), (.025, .113, -.087, .032), (.060, .130, -.074, .030),
            (.105, .124, -.053, .026), (.148, .107, -.038, .022), (.178, .095, -.040, .019),
            (.199, .097, -.047, .015), (.228, .080, -.052, .014), (.249, .056, -.041, .013),
            (.260, .034, -.031, .011), (.265, .019, -.021, .008), (.268, .008, -.009, .004))
    stations = [(-x, front, rear, depth) for x, front, rear, depth in reversed(half[1:])] + list(half)
    angles = [pi / 2 + 2 * pi * i / 56 for i in range(56)]
    rings = []
    for x, front, rear, depth in stations:
        center = (front + rear) / 2
        chord = (front - rear) / 2
        mid_notch = .09 * (notch - 1) * exp(-(x / .029) ** 2)
        nare_seat = .007 * exp(-((abs(x) - .208) / .026) ** 2)
        rings.append([(x * spread,
                       depth * sin(a) + (.002 - .004 * abs(x) / .268),
                       center + chord * cos(a) - (nare_seat + mid_notch) * max(0., cos(a)) ** 4)
                      for a in angles])
    g.setup(finish="subsurf_low")
    _closed_sections(g, rings, (-.270 * spread, 0, 0), (.270 * spread, 0, 0), scale)
    g.slot("eyes")
    g.setup(slot_finish={"eyes": "direct"})
    for side in (-1, 1):
        g.oval(V(side * .266 * spread, .001, .009) * scale,
               (.006 * scale, .009 * scale, .010 * scale), segs=24, rings=14)


def immersed_lower_bill_blade(g, p):
    """A thin lower mandible that continues past the upper as a leading blade."""
    scale, reach, gape = p["size"], p["reach"], p["gape"]
    upper = ((-.025, .022, .025, .020), (.008, .025, .023, .019), (.058, .024, .018, .015),
             (.117, .020, .011, .013), (.165, .016, .007, .009), (.199, .010, .0034, .006),
             (.211, .006, .0016, .002))
    lower = ((-.024, -.018, .026, .019), (.008, -.021, .023, .016), (.064, -.018, .015, .014),
             (.123, -.015, .008, .013), (.165, -.011, .0048, .012), (.213, -.006, .0035, .010),
             (.252, -.003, .0026, .008), (.277, .000, .0011, .002))
    g.pivots["jaw"] = V(0, -.018, -.024) * scale
    for bone, stations in (("self", upper), ("jaw", lower)):
        g.use(bone)
        g.setup(finish="direct")
        points = []
        for z, y, _, _ in stations:
            if bone == "jaw":
                z += max(0, z - .1) * (reach - 1)
                y -= gape * max(0, z + .025)
            points.append((0, y, z))
        _loft(g, scale, points, [(x, y) for _, _, x, y in stations],
              up=UP, sides=28, density=5, exponent=.73)


def waterline_split_eye(g, p):
    """One ocular surface with asymmetrical upper and lower apertures."""
    scale, split, flatten = p["size"], p["split_height"], p["flatten"]
    g.setup(finish="direct")
    g.oval(V(0, 0, -.009) * scale, (.053 * scale, .050 * scale, .042 * scale),
           segs=84, rings=45)
    for vertex in g.prims[-1].v:
        x, y, z = vertex / scale
        if z <= .005:
            continue
        surface_weight = min(1, (z - .005) / .021)
        decentered_x = x + .13 * y
        upper = exp(-((decentered_x / .037) ** 2 + ((y - split - .018) / .011) ** 2))
        lower = exp(-((decentered_x / .028) ** 2 + ((y - split + .016) / .008) ** 2))
        separator = exp(-((y - split) / .0038) ** 2 - (x / .041) ** 4)
        aperture = exp(-((decentered_x / .022) ** 4 + ((y - split - .018) / .006) ** 4))
        aperture += exp(-((decentered_x / .014) ** 4 + ((y - split + .016) / .0048) ** 4))
        vertex.z += scale * surface_weight * (.009 * upper + .012 * lower + .004 * separator
                                              - flatten * .008 * aperture)


def nasal_tactile_rosette(g, p):
    """Eleven paired fleshy sampling rays around a two-nostril center."""
    scale, spread, contact = p["size"], p["spread"], p["contact"]
    g.setup(finish="direct")
    g.oval(V(0, .004, -.010) * scale, (.038 * scale, .032 * scale, .034 * scale), segs=72, rings=44)
    for vertex in g.prims[-1].v:
        x, y, z = vertex / scale
        if z <= .004:
            continue
        depression = exp(-((abs(x) - .0135) / .0065) ** 4 - ((y - .007) / .009) ** 4)
        vertex.z -= .0105 * scale * min(1, (z - .004) / .015) * depression
    lengths = (.054, .074, .084, .088, .087, .079, .063, .052, .038, .031, .024)
    for side in (-1, 1):
        for index, radius in enumerate(lengths):
            a = (.074 + index * .087) * pi
            dx, dy = side * sin(a), cos(a)
            # The last pair projects near the center below the nares.
            base = V(dx * .030, dy * .024 + .004, .001)
            ray = V(dx, dy, 0)
            tip = base + ray * (spread * radius)
            tip.z += (.025 + .21 * radius) * contact
            tip.x += side * (.0015 if index < 8 else .004)
            mid = base.lerp(tip, .50)
            mid.z -= .010 * contact
            width = .0068 + .040 * radius
            _loft(g, scale, [base, base.lerp(mid, .38), mid, mid.lerp(tip, .55), tip],
                  [(width, .64 * width), (.97 * width, .72 * width), (.82 * width, .61 * width),
                   (.64 * width, .51 * width), (.18 * width, .16 * width)],
                  up=BACK, sides=15, density=4, exponent=.81)


def paired_dorsal_nasal_tubes(g, p):
    """Joined raised housing around two forward-open nasal passages."""
    scale, length, openness = p["size"], p["length"], p["openness"]
    # March the two adjacent ducts from an embedded heel to each free rim.
    # The inner wall continues almost to the base of the saddle.
    g.setup(finish="direct")
    stations = ((-.061, -.001, .005, .005, .007), (-.050, .008, .007, .011, .012),
                (-.033, .014, .010, .014, .017), (-.011, .016, .011, .014, .016),
                (.012, .014, .011, .013, .015), (.027, .012, .011, .012, .013),
                (.030, .012, .011, .010, .011), (.028, .012, .011, .007, .008),
                (.021, .012, .011, .007, .008), (.005, .012, .010, .006, .007),
                (-.013, .010, .009, .005, .006), (-.028, .010, .008, .002, .002))
    angles = [pi / 2 - 2 * pi * i / 34 for i in range(34)]
    for side in (-1, 1):
        rings = []
        for index, (z, y, center, x_rad, y_rad) in enumerate(stations):
            factor = openness if index >= 7 else 1
            rings.append([(side * center + factor * x_rad * cos(a), y + factor * y_rad * sin(a), z * length)
                          for a in angles])
        _closed_sections(g, rings, (side * .005, -.004, -.067 * length),
                         (side * .008, .010, -.030 * length), scale)


_PARTS_3 = [
    Part("lateral_headfoil_sensor_seats", "sensory", "Continuous flattened cranial crossbar with lateral eye seats.",
         ["hammerhead", "cephalofoil", "naris", "vision"],
         {"size": SIZE_2, "spread": (.8, 1.28, 1.), "notch": (.65, 1.35, 1.)},
         lateral_headfoil_sensor_seats, orient="native", hint=FRONT_3, symmetry="center"),
    Part("immersed_lower_bill_blade", "feeding", "Narrow lower bill projects ahead of the upper bill during skimming.",
         ["skimmer", "surface", "mandible", "blade"],
         {"size": SIZE_2, "reach": (.77, 1.25, 1.), "gape": (.045, .30, .125)},
         immersed_lower_bill_blade, orient="native", hint=FRONT_3, symmetry="center",
         bones=[{"name": "jaw", "pivot": (0, -.018, -.024), "axis": (1, 0, 0), "angle": 12}]),
    Part("waterline_split_eye", "sensory", "Single globular orbit with two asymmetrical optical apertures.",
         ["four-eyed fish", "eye", "waterline", "vision"],
         {"size": SIZE_2, "split_height": (-.005, .006, 0.0), "flatten": (.80, 1.18, 1.)},
         waterline_split_eye, orient="forward", mirror=True, hint=SIDE, symmetry="pair"),
    Part("nasal_tactile_rosette", "sensory", "Twenty-two fleshy facial rays surrounding paired nares.",
         ["star-nosed mole", "rosette", "rhinarium", "tactile sensing"],
         {"size": SIZE_2, "spread": (.76, 1.20, 1.), "contact": (.65, 1.30, 1.)},
         nasal_tactile_rosette, orient="forward", hint=FRONT_3, symmetry="center"),
    Part("paired_dorsal_nasal_tubes", "sensory", "Raised nasal housing with paired forward-facing duct entrances.",
         ["fulmar", "tubenose", "nasal tubes", "olfaction"],
         {"size": SIZE_2, "length": (.76, 1.25, 1.), "openness": (.66, 1.18, 1.)},
         paired_dorsal_nasal_tubes, orient="native", hint={"u": .97, "theta": 90}, symmetry="center"),
]
_TRAITS_3 = {
    "lateral_headfoil_sensor_seats": {"function": "sense", "construction": "rigid", "shape": "continuous transverse cranial crossbar"},
    "immersed_lower_bill_blade": {"function": "feed", "construction": "rigid", "shape": "thin extended lower jaw blade"},
    "waterline_split_eye": {"function": "sense", "construction": "rigid", "shape": "two optical apertures on one globe"},
    "nasal_tactile_rosette": {"function": "sense", "construction": "deformable", "shape": "twenty-two circumoral nasal rays"},
    "paired_dorsal_nasal_tubes": {"function": "sense", "construction": "rigid", "shape": "paired tubes across dorsal bill saddle"},
}


# --------------------------------------------------------------------------
# Additional isolated vertebrate cranial and cervical attachments
# --------------------------------------------------------------------------

FRONT_4 = {"u": .94, "theta": -90}


def radial_acoustic_face_disc(g, p):
    """Continuous shallow facial ruff with a radial fringe and lateral recesses."""
    size, spread, cup = p["size"], p["spread"], p["cup"]
    # Five perimeter samples per relief cycle keep the inner hem continuous.
    angles = [2 * pi * i / 180 for i in range(180)]
    # The crest notch above the eyes and the pointed medial lower seam are
    # part of a single heart-shaped perimeter.
    outline = [(.1504 * (.78 * sin(a) ** 3 + .22 * sin(a)) * spread,
                .0094 * (13.7 * cos(a) - 3.4 * cos(2 * a) - 1.3 * cos(3 * a) - .65 * cos(4 * a)) + .014)
               for a in angles]
    sections = ((.18, -.032), (.38, -.025), (.65, -.016), (.86, -.005), (.97, .005),
                (1., .017), (.984, .031), (.934, .035), (.86, .030), (.77, .015),
                (.63, .001), (.47, -.002), (.29, -.004), (.11, -.004))
    # Smooth the cup profile between the lateral recess and the upturned rim.
    # The rear rings follow the outside of the shell and meet the cup at r=1.
    curve = PchipInterpolator([r for r, _ in reversed(sections[5:])],
                              [z for _, z in reversed(sections[5:])])
    front_radii = sorted({r for r, _ in sections[6:]} | {i / 40 for i in range(5, 40)}, reverse=True)
    profiles = list(sections[:6]) + [(r, float(curve(r))) for r in front_radii]
    rings = []
    for index, (r, height) in enumerate(profiles):
        points = []
        for a, (x, y) in zip(angles, outline):
            xx, yy = x * r, y * r
            relief = sin(36 * a + 6 * r) * .0018 * max(0, 1 - abs(r - .866) / .27)
            asym_offset = .015 if xx >= 0 else -.015
            ear = exp(-((abs(xx) - .094 * spread) / .027) ** 2 - ((yy - asym_offset) / .031) ** 2)
            z = height if index < 6 else height * cup + relief - .009 * ear
            points.append((xx, yy, z))
        rings.append(points)
    g.setup(finish="direct")
    _closed_sections(g, rings, (0, 0, -.035), (0, 0, -.004), size)


def bill_supported_hollow_casque(g, p):
    """Pneumatized casque shell with a broad underside seat on the bill."""
    size, height, length = p["size"], p["height"], p["length"]
    stations = ((-.094, .028, -.011, .037), (-.073, .047, -.009, .060),
                (-.039, .059, -.006, .083), (.001, .064, -.003, .098),
                (.040, .069, -.004, .107), (.079, .065, -.009, .110),
                (.112, .061, -.018, .107), (.141, .056, -.024, .101),
                (.159, .049, -.028, .096), (.169, .040, -.028, .089))
    angles = [pi - pi * i / 38 for i in range(39)]
    rings = []
    for z, width, base, top in stations:
        outer = []
        inner = []
        end_wall = max(.82 * (1 - smoothstep(-.094, -.039, z)), smoothstep(.124, .169, z))
        for a in angles:
            # The roof is asymmetric in profile and has two subtle raised shoulders.
            shoulder = .014 * (abs(cos(a)) ** 2) * sin(a) * max(0, (z + .045) / .22)
            forward_concavity = .018 * exp(-((z - .164) / .027) ** 2) * sin(a) ** 4
            roof = (top - base) * sin(a) ** .53 + shoulder
            x, y = width * cos(a), base + height * roof
            outer.append((x, y, length * (z - forward_concavity)))
            inside_roof = height * roof * (1 - end_wall)
            inner.append((x * .84, base + inside_roof - .009 - .006 * sin(a),
                          length * (z - forward_concavity)))
        rings.append(outer + inner[::-1])

    count = len(rings[0])
    points = [V(point) * size for ring in rings for point in ring]
    faces = []
    for ring in range(len(rings) - 1):
        start = ring * count
        for i in range(count):
            nxt = (i + 1) % count
            faces.append((start + i, start + count + i, start + count + nxt, start + nxt))
    back = (len(rings) - 1) * count
    for i in range(count // 2 - 1):
        cap = (i, i + 1, count - 2 - i, count - 1 - i)
        faces.append(cap)
        faces.append(tuple(back + index for index in reversed(cap)))
    g.setup(finish="subsurf_low")
    g._add(points, faces)


def paired_cervical_display_sacs(g, p):
    """Two separately rimmed throat membranes with a preserved medial gap."""
    size, inflate, broad = p["size"], p["inflate"], p["broad"]
    angles = [pi / 2 - 2 * pi * i / 52 for i in range(52)]
    levels = ((.21, -.018), (.48, -.016), (.69, -.012), (.87, -.007),
              (.97, -.002), (1.0, 0.), (.977, .003), (.915, .012),
              (.80, .027), (.63, .044), (.44, .055), (.19, .064))
    g.setup(finish="direct")
    for side in (-1, 1):
        rings = []
        for r, z in levels:
            depth = z * (.17 + .83 * inflate) if z > .004 else z
            outline = []
            for a in angles:
                x = .068 + (.046 + .006 * inflate) * broad * r * cos(a)
                y = .066 * r * sin(a) + .018 * r * cos(a)
                outline.append((side * x, y, depth - .18 * (x - .068)))
            rings.append(outline if side > 0 else outline[::-1])
        _closed_sections(g, rings, (side * .068, 0, -.0185),
                         (side * .068, 0, .065 * (.17 + .83 * inflate)), size)


def ventral_protrusible_suction_mouth(g, p):
    """Constricted throat collar extending down to a flattened oral lip ring."""
    size, reach, flare = p["size"], p["reach"], p["flare"]
    stations = ((-.036, .036, .022), (-.022, .046, .025), (-.009, .050, .025), (.006, .045, .022),
                (.022, .040, .019), (.040, .049, .022), (.052, .058, .027), (.060, .063, .028),
                (.067, .061, .026), (.071, .051, .018), (.066, .042, .012), (.057, .037, .009),
                (.043, .029, .008), (.027, .020, .007), (.017, .008, .004))
    angles = [pi / 2 - 2 * pi * i / 56 for i in range(56)]
    # Local opening normal is slightly forward of strictly ventral.
    def position(x, y, z):
        return (x, -.935 * z + .355 * y, .355 * z + .935 * y)

    rings = []
    for z, w, height in stations:
        flared = 1 + (flare - 1) * min(1., max(0., z / .052))
        extension = z * (.37 + .63 * reach) if z > 0 else z
        rings.append([position(w * flared * cos(a), height * flared * sin(a),
                               extension + .008 * (1 - reach) * cos(2 * a))
                      for a in angles])
    g.setup(finish="direct")
    _closed_sections(g, rings, position(0, 0, -.041), position(0, 0, .015 * (.37 + .63 * reach)), size)


_PARTS_4 = [
    Part("radial_acoustic_face_disc", "sensory", "Continuous heart-shaped facial ruff with a radial feather wall.",
         ["barn owl", "facial disc", "ruff", "directional hearing"],
         {"size": SIZE_2, "spread": (.87, 1.19, 1.), "cup": (.75, 1.26, 1.)},
         radial_acoustic_face_disc, orient="forward", hint=FRONT_4, symmetry="center"),
    Part("bill_supported_hollow_casque", "aesthetics", "Hollow casque shell spanning the forehead and upper bill.",
         ["great hornbill", "casque", "bill saddle", "cranial display"],
         {"size": SIZE_2, "height": (.78, 1.24, 1.), "length": (.76, 1.21, 1.)},
         bill_supported_hollow_casque, orient="native", hint={"u": .95, "theta": 90}, symmetry="center"),
    Part("paired_cervical_display_sacs", "aesthetics", "Paired cervical membranes inflate through separate openings.",
         ["sage grouse", "air sac", "display", "neck"],
         {"size": SIZE_2, "inflate": (0., 1., .82), "broad": (.83, 1.13, 1.)},
         paired_cervical_display_sacs, orient="forward", hint={"u": .8, "theta": -90}, symmetry="center"),
    Part("ventral_protrusible_suction_mouth", "feeding", "Elliptical ventral mouth with a protruding collar.",
         ["sturgeon", "suction", "mouth", "protrusion"],
         {"size": SIZE_2, "reach": (0., 1., .82), "flare": (.78, 1.20, 1.)},
         ventral_protrusible_suction_mouth, orient="native", hint={"u": .95, "theta": -90}, symmetry="center"),
]
_TRAITS_4 = {
    "radial_acoustic_face_disc": {"function": "sense", "construction": "deformable", "shape": "heart-shaped radial ruff and lateral recesses"},
    "bill_supported_hollow_casque": {"function": "display", "construction": "rigid", "shape": "arched shell across the upper bill"},
    "paired_cervical_display_sacs": {"function": "display", "construction": "deformable", "shape": "paired volume-changing throat membranes"},
    "ventral_protrusible_suction_mouth": {"function": "feed", "construction": "deformable", "shape": "ventral oral collar with flared tube"},
}


# --------------------------------------------------------------------------
# Additional isolated amphibian and reptile head attachments
# --------------------------------------------------------------------------

def tadpole_scraping_oral_disc(g, p):
    """Elliptical larval lip, transverse labial tooth rows and two jaw sheaths."""
    size, width, gape = p["size"], p["width"], p["gape"]
    angles = [pi / 2 - 2 * pi * i / 52 for i in range(52)]
    stations = ((-.026, .025, .016), (-.018, .038, .021), (-.006, .051, .030),
                (.006, .060, .036), (.017, .063, .038), (.023, .061, .036),
                (.022, .053, .030), (.017, .042, .022), (.011, .028, .014),
                (.007, .016, .007), (.006, .007, .004))
    g.setup(finish="direct")
    rings = [[(width * w * cos(a), h * sin(a), z - .18 * h * sin(a)) for a in angles]
             for z, w, h in stations]
    _closed_sections(g, rings, (0, 0, -.030), (0, 0, .006), size)
    for sign in (1, -1):
        root_y = sign * (.006 + .005 * gape)
        _loft(g, size,
              [(-.028 * width, root_y, .012), (-.021 * width, root_y + sign * .002, .017),
               (0, root_y + sign * .002, .021), (.021 * width, root_y + sign * .002, .017),
               (.028 * width, root_y, .012)],
              [(.0014, .002), (.0022, .0035), (.0026, .0040), (.0022, .0035), (.0014, .002)],
              up=UP, sides=15, density=4, exponent=.70)
        for row in range(2 if sign > 0 else 3):
            span = width * (.033 + .007 * row)
            for tooth in range(-11, 12):
                if sign > 0 and row == 1 and abs(tooth) <= 1:
                    continue
                t = tooth / 11
                x = span * t
                y = sign * (.011 + .007 * row + .007 * t * t)
                z = .012 + .004 * row + .004 * t * t
                _loft(g, size, [(x, y, z - .004), (x, y, z + .003), (x, y - sign * .001, z + .0045)],
                      [(.0011, .0013), (.001, .00095), (.00032, .00031)],
                      up=UP, sides=6, density=1)
    for index, a in enumerate(angles):
        if sin(a) > .53:  # a quiet outer margin above the anterior tooth rows
            continue
        tip_y = .040 * sin(a)
        x = .061 * width * cos(a)
        z = .020 - .12 * tip_y
        g.oval(V(x, tip_y, z) * size, (.0018 * size, .0026 * size,
                                     (.0031 + .0004 * (index % 2)) * size), segs=9, rings=6)


def retractile_chemosensory_tentacle(g, p):
    """A retractile facial tentacle seated through a small rimmed canal."""
    size, reach, curl = p["size"], p["reach"], p["curl"]
    stations = ((-.030, .014, .012), (-.021, .023, .018), (-.008, .029, .022),
                (.002, .026, .019), (.008, .019, .013), (.010, .013, .009),
                (.011, .008, .006), (.009, .006, .004), (.003, .005, .003),
                (-.005, .004, .003), (-.013, .002, .002))
    angles = [pi / 2 - 2 * pi * i / 44 for i in range(44)]
    g.setup(finish="direct")
    rings = [[(w * cos(a), h * sin(a) + .13 * w * cos(a), z) for a in angles]
             for z, w, h in stations]
    _closed_sections(g, rings, (0, 0, -.035), (0, 0, -.015), size)
    passage = .007 + .056 * reach
    side_bend = .014 * curl
    _loft(g, size, [(0, 0, -.009), (.001, 0, .002),
                     (.001 + .18 * reach * side_bend, -.001, .006 + passage * .25),
                     (.001 + .44 * reach * side_bend, -.004 * reach, .006 + passage * .63),
                     (.001 + reach * side_bend, -.010 * reach, .006 + passage)],
          [(.0038, .0035), (.0043, .0038), (.0044, .004), (.0039, .0034), (.0022, .002)],
          up=UP, sides=17, density=5)


def suspended_thermal_pit(g, p):
    """Loreal pit aperture with a recessed membrane separating chamber volumes."""
    size, opening, depth = p["size"], p["opening"], p["depth"]
    stations = ((-.040, .015, .010), (-.030, .026, .015), (-.014, .036, .023),
                (.002, .035, .022), (.012, .030, .017), (.016, .023, .014),
                (.018, .018, .010), (.014, .015, .0085), (.005, .013, .0078),
                (-.009, .012, .0070), (-.018, .011, .0060), (-.027, .007, .004))
    angles = [pi / 2 - 2 * pi * i / 52 for i in range(52)]
    rings = []
    for index, (z, w, h) in enumerate(stations):
        factor = opening if index >= 6 else 1
        axial = z * depth if index >= 8 else z
        rings.append([(factor * w * cos(a) - .18 * factor * h * sin(a),
                       factor * h * sin(a) * (1 - .24 * cos(a)), axial + .19 * factor * w * cos(a))
                      for a in angles])
    g.setup(finish="direct")
    _closed_sections(g, rings, (0, 0, -.044), (0, 0, -.030 * depth), size)
    g.slot("membrane")
    g.oval(V(0, 0, -.017 * depth) * size,
           (.0136 * opening * size, .0078 * opening * size, .0019 * size), segs=36, rings=14)


def gular_palatal_seal(g, p):
    """Opposing posterior oral folds that can separate at the free contact edge."""
    size, width, opening = p["size"], p["width"], p["opening"]
    angles = [pi / 2 + 2 * pi * i / 44 for i in range(44)]
    # Width, dorsoventral reach, anteroposterior thickness and center height.
    upper = ((0., .031, .013, .021), (.026, .029, .014, .022), (.050, .026, .015, .024),
             (.072, .021, .013, .026), (.094, .012, .009, .028), (.103, .004, .004, .032))
    lower = ((0., .019, .016, -.027), (.026, .019, .019, -.026), (.049, .017, .019, -.019),
             (.072, .014, .017, -.009), (.096, .009, .012, .007), (.103, .003, .005, .025))
    g.pivots["lower_fold"] = V(0, -.034, -.058) * size
    for bone, stations in (("self", upper), ("lower_fold", lower)):
        g.use(bone)
        g.setup(finish="direct")
        full = [(-x, h, d, center) for x, h, d, center in reversed(stations[1:])] + list(stations)
        is_lower = bone == "lower_fold"
        rings = []
        for x, h, d, center in full:
            gap = .052 * opening * (1 - .32 * abs(x) / .103) if is_lower else 0.
            z_mid = (.014 if is_lower else 0.) - .014 * (x / .103) ** 2
            rings.append([(x * width, center - gap + h * sin(a),
                           z_mid + d * cos(a) - .31 * h * sin(a)) for a in angles])
        pole_y = stations[-1][3] - (.036 * opening if is_lower else 0)
        pole_z = -.015 + (.014 if is_lower else 0)
        _closed_sections(g, rings, (-.106 * width, pole_y, pole_z),
                         (.106 * width, pole_y, pole_z), size)


_PARTS_5 = [
    Part("tadpole_scraping_oral_disc", "feeding", "Shallow larval oral disc with transverse scraper rows and jaw sheaths.",
         ["tadpole", "labial teeth", "oral disc", "grazing"],
         {"size": SIZE_2, "width": (.80, 1.24, 1.), "gape": (.25, 1., .55)},
         tadpole_scraping_oral_disc, orient="forward", hint=FRONT_4, symmetry="center"),
    Part("retractile_chemosensory_tentacle", "sensory", "Short eversible facial tentacle in a recessed aperture.",
         ["caecilian", "chemosense", "tentacle", "sensory pit"],
         {"size": SIZE_2, "reach": (0., 1., .68), "curl": (-1., 1., .25)},
         retractile_chemosensory_tentacle, orient="forward", mirror=True, hint=SIDE, symmetry="pair"),
    Part("suspended_thermal_pit", "sensory", "Loreal chamber with a free-sided internal sensor membrane.",
         ["rattlesnake", "pit organ", "loreal", "infrared"],
         {"size": SIZE_2, "opening": (.77, 1.23, 1.), "depth": (.70, 1.30, 1.)},
         suspended_thermal_pit, orient="forward", mirror=True, hint=SIDE, symmetry="pair"),
    Part("gular_palatal_seal", "feeding", "Two opposed posterior oral folds across the pharyngeal opening.",
         ["alligator", "gular valve", "palate", "pharynx"],
         {"size": SIZE_2, "width": (.79, 1.22, 1.), "opening": (0., 1., .64)},
         gular_palatal_seal, orient="native", hint=FRONT_4, symmetry="center",
         bones=[{"name": "lower_fold", "pivot": (0., -.034, -.058), "axis": (1, 0, 0), "angle": 7}]),
]
_TRAITS_5 = {
    "tadpole_scraping_oral_disc": {"function": "feed", "construction": "deformable", "shape": "oral disc with transverse labial teeth"},
    "retractile_chemosensory_tentacle": {"function": "sense", "construction": "deformable", "shape": "facial canal and eversible tentacle"},
    "suspended_thermal_pit": {"function": "sense", "construction": "rigid", "shape": "recessed loreal pit with a membrane"},
    "gular_palatal_seal": {"function": "feed", "construction": "deformable", "shape": "paired transverse folds across the pharynx"},
}


# --------------------------------------------------------------------------
# Head attachment parts
# --------------------------------------------------------------------------

def _paired_sided_sections(g, sections, size):
    """Cap a sweep whose two strips meet along matching parametric edges."""
    count = len(sections[0])
    verts = [V(p) * size for section in sections for p in section]
    faces = []
    for row in range(len(sections) - 1):
        base = row * count
        for i in range(count):
            nxt = (i + 1) % count
            faces.append((base + i, base + count + i, base + count + nxt, base + nxt))
    end = (len(sections) - 1) * count
    for i in range(count // 2 - 1):
        face = (i, i + 1, count - 2 - i, count - 1 - i)
        faces.append(face)
        faces.append(tuple(end + index for index in reversed(face)))
    g._add(verts, faces)


def valved_dorsal_spiracle(g, p):
    """A dorsal spiracular inlet with a recessed hinged valve flap."""
    size, aperture, opening = p["size"], p["aperture"], p["open_deg"]
    stations = ((-.048, .023, .018), (-.037, .040, .028), (-.021, .052, .035),
                (-.006, .051, .034), (.007, .044, .026), (.011, .038, .021),
                (.009, .031, .017), (.001, .027, .016), (-.012, .025, .015),
                (-.029, .019, .010), (-.044, .012, .007))
    angles = [pi / 2 - 2 * pi * i / 52 for i in range(52)]
    g.setup(finish="direct")
    rings = []
    for index, (z, w, h) in enumerate(stations):
        a = aperture if index >= 5 else 1
        rings.append([(w * a * cos(t) - .18 * h * a * sin(t),
                       h * a * sin(t) * (1 - .17 * cos(t)),
                       z - .19 * w * cos(t))
                      for t in angles])
    _closed_sections(g, rings, (0, 0, -.052), (0, 0, -.047), size)

    pivot = V(.004, .014 * aperture, -.003)
    g.pivots["gate"] = pivot * size
    g.use("gate")
    g.setup(finish="subsurf_low")
    turn = rot(RIGHT, -radians(opening))
    profile = ((-.021, .013, -.003), (.014, .016, -.003), (.025, .006, -.004),
               (.021, -.006, -.005), (.008, -.014, -.005), (-.008, -.015, -.004),
               (-.022, -.010, -.004), (-.027, .000, -.004))
    rim = [size * (pivot + turn @ (V(x * aperture, y * aperture, z) - pivot))
           for x, y, z in profile]
    g.slab(rim, turn @ BACK, .006 * size, bulge=.48)


def paired_mobile_mandibular_rami(g, p):
    """Two bowed mandibular pieces with independent advances and an elastic bridge."""
    size, spread, advance = p["size"], p["spread_deg"], p["advance"]
    stations = ((-.071, .057, -.006, .017, .016), (-.043, .060, -.014, .017, .014),
                (.002, .054, -.023, .015, .013), (.045, .046, -.026, .013, .011),
                (.089, .038, -.023, .011, .009), (.135, .026, -.015, .009, .008),
                (.166, .015, -.008, .007, .006), (.178, .010, -.005, .004, .004))
    tips = []
    for side, bone in ((-1, "left_ramus"), (1, "right_ramus")):
        pivot = V(side * .058, -.006, -.066)
        g.pivots[bone] = pivot * size
        g.use(bone)
        g.setup(finish="direct")
        turn = rot(UP, side * radians(spread))

        def place(x, y, z):
            shift = .036 * advance * ((side + 1) / 2 + .12) * max(0, (z + .07) / .248)
            return pivot + turn @ (V(side * x, y, z + shift) - pivot)

        centerline = [place(x, y, z) for z, x, y, _, _ in stations]
        _loft(g, size, centerline, [(d, h) for _, _, _, d, h in stations], up=UP,
              sides=24, density=5, exponent=.78)
        tips.append(centerline[-1])
        for index in range(7):
            first = centerline[index]
            second = centerline[index + 1]
            for fraction in (.26, .75):
                seat = first.lerp(second, fraction) + V(0, .0085 - .00065 * index, 0)
                length = .012 - .00075 * index
                tip = seat + V(-side * .002, length, -.004)
                _loft(g, size, [seat - .004 * UP, seat + .42 * (tip - seat), tip],
                      [(.0028, .0024), (.0022, .0019), (.00065, .00070)], sides=8, density=1)
    g.use("self")
    g.setup(finish="direct")
    a, b = tips
    middle = (a + b) / 2 - V(0, .009, .002)
    _loft(g, size, [a - .002 * (b - a).normalized(), a.lerp(middle, .45),
                     middle, middle.lerp(b, .55), b + .002 * (b - a).normalized()],
          [(.0035, .0040), (.0035, .0032), (.0032, .0030), (.0035, .0032), (.0035, .0040)],
          up=UP, sides=14, density=5)


def oral_jet_nozzle(g, p):
    """Lengthwise palatal channel over the movable hyoid insert."""
    size, width, gape = p["size"], p["width"], p["gape"]
    stations = ((-.061, .025, .010, .010), (-.043, .032, .012, .009),
                (-.020, .041, .016, .008), (.008, .040, .015, .0065),
                (.030, .035, .010, .0055), (.055, .025, .008, .0045),
                (.074, .016, .005, .0042), (.084, .011, .003, .0038))
    sections = []
    for z, plate, reach, groove in stations:
        outer = []
        inner = []
        for i in range(37):
            x = -cos(pi * i / 36)
            y = .006 + .008 * max(0., 1 - x * x) ** .7
            channel = reach * max(0., 1 - (x * .45 * plate / groove) ** 2) ** 1.8
            outer.append((x * width * plate, y - .008 * x * x, z))
            inner.append((x * width * plate, -.010 + channel + .003 * x * x, z))
        sections.append(outer + list(reversed(inner)))
    g.setup(finish="subsurf_low")
    _paired_sided_sections(g, sections, size)

    g.pivots["basihyal"] = V(0, -.032, -.048) * size
    g.use("basihyal")
    g.setup(finish="direct")
    _loft(g, size, [(0, -.034, -.053), (0, -.032, -.035), (0, -.035, -.007),
                     (0, -.034, .020), (0, -.035, .047), (0, -.033, .065),
                     (0, -.029, .076)],
          [(.011, .008), (.022, .021), (.023, .014), (.019, .010),
           (.014, .009), (.009, .006), (.004, .004)],
          up=UP, sides=32, density=5, exponent=.73)
    for vertex in g.prims[-1].v:
        x, y, z = vertex / size
        vertex.y -= size * gape * max(0, z + .051)
        if y > -.026 and z > -.008:
            # Round off the oral-facing center of the receiving surface.
            vertex.y -= size * .006 * max(0, 1 - (x / .010) ** 2)


def externally_opening_cheek_pouch(g, p):
    """External cheek opening with a narrow neck and blind soft-tissue pocket."""
    size, fill, turn_out = p["size"], p["fill"], p["evert"]
    stations = ((-.103, .011, .009), (-.094, .025, .017), (-.079, .037, .028),
                (-.055, .044, .032), (-.030, .037, .027), (-.010, .025, .019),
                (.005, .020, .018), (.013, .017, .015), (.016, .013, .011),
                (.012, .010, .008), (-.010, .013, .011), (-.030, .022, .015),
                (-.051, .030, .021), (-.071, .027, .018), (-.089, .017, .012),
                (-.098, .007, .005))
    angles = [pi / 2 - 2 * pi * i / 56 for i in range(56)]
    # Past the aperture the pouch follows the lateral cheek, with optional
    # forward displacement as a simple inspection pose.
    def point(w, h, z, a):
        depth = max(0., -z / .103)
        broad = .72 + .28 * fill if z < -.010 else 1
        return (.062 * depth + w * broad * cos(a),
                -.025 * depth + h * broad * sin(a),
                z * (1 - .55 * turn_out) + .018 * depth * turn_out - .17 * w * cos(a))

    g.setup(finish="direct")
    rings = [[point(w, h, z, a) for a in angles] for z, w, h in stations]
    _closed_sections(g, rings, point(0, 0, -.107, 0), point(0, 0, -.100, 0), size)


def paired_nectar_trapping_tongue(g, p):
    """A bifid tongue with two open grooves and separate closing distal lamellae."""
    size, fork, open_tips = p["size"], p["fork"], p["tip_open"]
    g.setup(finish="direct")
    _loft(g, size, [(0, 0, -.049), (0, 0, -.039), (0, -.001, -.021),
                     (0, -.002, .002), (0, -.004, .028)],
          [(.007, .005), (.009, .006), (.010, .006), (.009, .005), (.006, .004)],
          up=UP, sides=20, density=4)
    positions = (.007, .021, .035, .051, .069, .087, .103, .114, .122)
    for side in (-1, 1):
        sections = []
        for z in positions:
            t = (z - .007) / .115
            x_mid = side * (.004 + fork * .018 * t)
            y_mid = -.003 + .004 * t ** 2
            radius = (.0055 - .0026 * t ** 2) * (1 - .33 * open_tips * t)
            angle = (.69 + .23 * t - .35 * open_tips * t) * pi
            a = [3 * pi / 2 + angle - 2 * angle * index / 22 for index in range(23)]
            surface = [(x_mid + cos(phi) * radius, y_mid + sin(phi) * radius, z) for phi in a]
            lining = [(x_mid + cos(phi) * (radius - .0012),
                        y_mid + sin(phi) * (radius - .0012), z) for phi in reversed(a)]
            sections.append(surface + lining)
        _paired_sided_sections(g, sections, size)
        for index in range(9):
            z = .079 + .0045 * index
            t = (z - .007) / .115
            x_mid = side * (.004 + fork * .018 * t)
            y_mid = -.003 + .004 * t * t
            radius = (.0055 - .0026 * t ** 2) * (1 - .33 * open_tips * t)
            angle = (.69 + .23 * t - .35 * open_tips * t) * pi
            for sign in (-1, 1):
                phi = 3 * pi / 2 + sign * angle
                x = x_mid + radius * cos(phi)
                y = y_mid + radius * sin(phi)
                _loft(g, size, [(x, y, z), (x + sign * .002, y + .003, z + .0010),
                                 (x + sign * (.006 * open_tips - .003), y + .0039, z + .0019)],
                      [(.00125, .0010), (.0011, .0007), (.00036, .00032)],
                      sides=7, density=2)


_PARTS_6 = [
    Part("valved_dorsal_spiracle", "sensory", "Dorsal inlet and recessed valve with an independent hinge.",
         ["skate", "spiracle", "respiration", "intake valve"],
         {"size": SIZE_2, "aperture": (.82, 1.22, 1.), "open_deg": (0., 36., 20.)},
         valved_dorsal_spiracle, orient="forward", mirror=True, hint=SIDE, symmetry="pair",
         bones=[{"name": "gate", "pivot": (.004, .014, -.003), "axis": (1, 0, 0), "angle": -16}]),
    Part("paired_mobile_mandibular_rami", "feeding", "Separate forward-swept jaw rami connected by a compliant anterior bridge.",
         ["snake", "python", "mandible", "mobile rami"],
         {"size": SIZE_2, "spread_deg": (0., 20., 7.), "advance": (0., 1., .30)},
         paired_mobile_mandibular_rami, orient="native", hint=FRONT_4, symmetry="center",
         bones=[{"name": "left_ramus", "pivot": (-.058, -.006, -.066), "axis": (0, 1, 0), "angle": -12},
                {"name": "right_ramus", "pivot": (.058, -.006, -.066), "axis": (0, 1, 0), "angle": 12}]),
    Part("oral_jet_nozzle", "feeding", "Narrow palatal groove opposing a raised movable basihyal.",
         ["archerfish", "palatal groove", "basihyal", "oral nozzle"],
         {"size": SIZE_2, "width": (.83, 1.18, 1.), "gape": (.02, .22, .10)},
         oral_jet_nozzle, orient="native", hint=FRONT_4, symmetry="center",
         bones=[{"name": "basihyal", "pivot": (0, -.032, -.048), "axis": (1, 0, 0), "angle": 8}]),
    Part("externally_opening_cheek_pouch", "feeding", "External cheek aperture leading to a blind storage pocket.",
         ["gopher", "cheek pouch", "food storage", "pocket"],
         {"size": SIZE_2, "fill": (0., 1., .65), "evert": (0., .78, .20)},
         externally_opening_cheek_pouch, orient="forward", mirror=True, hint=SIDE, symmetry="pair"),
    Part("paired_nectar_trapping_tongue", "feeding", "Bifid grooved tongue with a compliant distal lamellar fringe.",
         ["hummingbird", "tongue", "nectar", "lamellae"],
         {"size": SIZE_2, "fork": (.60, 1.27, 1.), "tip_open": (0., 1., .45)},
         paired_nectar_trapping_tongue, orient="native", hint=FRONT_4, symmetry="center"),
]
_TRAITS_6 = {
    "valved_dorsal_spiracle": {"function": "breathe", "construction": "rigid", "shape": "slanted inlet with a recessed valve"},
    "paired_mobile_mandibular_rami": {"function": "feed", "construction": "rigid", "shape": "separately moving jaw rami joined by a soft bridge"},
    "oral_jet_nozzle": {"function": "feed", "construction": "rigid", "shape": "palatal groove over a spaced basihyal"},
    "externally_opening_cheek_pouch": {"function": "feed", "construction": "deformable", "shape": "side opening and blind storage pocket"},
    "paired_nectar_trapping_tongue": {"function": "feed", "construction": "deformable", "shape": "paired C-section tongue grooves with fringed tips"},
}


# --------------------------------------------------------------------------
# Vertebrate jaw, oral and swallowing mechanisms in isolation
# --------------------------------------------------------------------------

def projectile_tongue_skeleton(g, p):
    """Long tongue projectile carrying distal pad and paired skeletal struts."""
    size, reach, lift = p["size"], p["reach"], p["lift"]
    tip_z = .046 + .211 * reach
    tip_y = .010 + .035 * lift * reach
    g.setup(finish="direct")
    # Tapering muscular tether follows the deployable skeleton into the mouth.
    _loft(g, size,
          [(0, -.010, -.036), (0, -.011, -.016), (0, -.012, .012),
           (0, -.011 + .006 * reach, .37 * tip_z),
           (0, .33 * tip_y - .006, .69 * tip_z), (0, tip_y, tip_z)],
          [(.019, .015), (.017, .011), (.012, .008), (.008, .006), (.006, .005), (.004, .004)],
          up=UP, sides=24, density=6)
    g.slot("projectile_skeleton")
    for side in (-1, 1):
        _loft(g, size,
              [(side * .010, -.010, -.017 + .38 * tip_z),
               (side * .010, -.007 + .18 * tip_y, .49 * tip_z),
               (side * .008, -.007 + .36 * tip_y, .71 * tip_z),
               (side * .004, -.002 + .82 * tip_y, .92 * tip_z)],
              [(.0028, .0024), (.0028, .0024), (.0024, .0020), (.0013, .0013)],
              up=UP, sides=10, density=4)
    g.slot("adhesive_pad")
    _loft(g, size,
          [(0, tip_y - .001, tip_z - .014), (0, tip_y, tip_z - .004),
           (0, tip_y + .002, tip_z + .007), (0, tip_y + .004, tip_z + .018),
           (0, tip_y + .004, tip_z + .025)],
          [(.010, .0058), (.021, .009), (.023, .009), (.018, .007), (.007, .004)],
          up=UP, sides=24, density=5, exponent=.74)


def gape_interlocking_mandibular_tusks(g, p):
    """Flattened mandibular teeth wrap up, back and over the upper rostrum."""
    size, rise, curl = p["size"], p["rise"], p["curl"]
    g.setup(finish="direct")
    stations = ((.058, -.030, .016, .013, .010), (.060, -.011, .015, .017, .010),
                (.064, .015, .003, .018, .008), (.064, .045, -.017, .018, .007),
                (.055, .069, -.037, .017, .006), (.041, .085, -.057, .015, .005),
                (.021, .094, -.071, .011, .004), (.004, .094, -.080, .006, .003),
                (-.003, .097, -.084, .0025, .0015))
    for side in (-1, 1):
        def position(x, y, z):
            # Full-height tips pass at different dorsal positions.
            end = max(0, (y - .034) / .063)
            return V(side * (.063 + (x - .063) * (1 + (curl - 1) * end)),
                     y * rise + .004 * side * end, z + .012 * side * end)

        _loft(g, size, [position(x, y, z) for x, y, z, _, _ in stations],
              [(w, t) for _, _, _, w, t in stations], up=RIGHT,
              sides=28, density=5, exponent=.69)
        x, y, z, _, _ = stations[7]
        point = position(x, y, z)
        _loft(g, size, [point - .003 * UP, point + .002 * UP,
                         point + V(side * .001, .008, -.003)],
              [(.005, .003), (.0037, .0025), (.0008, .0008)],
              sides=14, density=4)


def erectile_nectar_brush_tongue(g, p):
    """Distal tongue with a dense movable field of filamentous papillae."""
    size, extension, erect = p["size"], p["length"], p["erect"]
    g.setup(finish="direct")
    _loft(g, size,
          [(0, -.004, z * extension) for z in (-.067, -.052, -.025, .006, .041, .069, .094, .109)],
          [(.012, .010), (.014, .011), (.014, .012), (.016, .013), (.016, .014),
           (.014, .012), (.010, .009), (.005, .004)],
          up=UP, sides=32, density=5)
    for row in range(12):
        z = .019 + row * .0069
        width = .016 - .008 * (row / 11) ** 2.7
        count = 12
        for i in range(count):
            a = (-.27 + 1.54 * i / (count - 1)) * pi
            radial = V(cos(a), .78 * sin(a), 0)
            setback = .013 - .005 * (row / 11)
            base = V(0, -.004, z * extension) + width * radial
            tip = base + (.004 + .016 * erect) * radial - setback * (1 - .72 * erect) * BACK
            mid = base.lerp(tip, .52) - .002 * BACK
            _loft(g, size, [base - .0025 * radial, mid, tip],
                  [(.00108, .00092), (.00074, .00066), (.00022, .00022)],
                  up=UP, sides=6, density=1)


def postincisor_oral_seal(g, p):
    """Upper and lower postincisor folds paired with external digging incisors."""
    size, gape, projection = p["size"], p["gape"], p["projection"]
    stations = ((-.055, .006), (-.047, .009), (-.028, .012), (0, .015),
                (.028, .012), (.047, .009), (.055, .006))
    g.pivots["jaw"] = V(0, -.010, -.053) * size
    for side, bone in ((1, "self"), (-1, "jaw")):
        g.use(bone)
        g.setup(finish="direct")
        lip_y = side * .014 - (.034 * gape if side < 0 else 0)
        _loft(g, size, [(x, lip_y + side * .003 * (x / .055) ** 2, -.005 - .017 * (x / .055) ** 2)
                         for x, _ in stations],
              [(h, 1.08 * h) for _, h in stations], up=UP, sides=24, density=5)
        for x in (-.010, .010):
            y = .034 * side - (.018 * gape if side < 0 else 0)
            _loft(g, size, [(x, y, -.035), (x, y, -.015), (x, y + side * .002, .008),
                             (x, y - side * .007, .030 * projection),
                             (x, y - side * .015, .045 * projection),
                             (x, y - side * .022, .051 * projection)],
                  [(.007, .009), (.008, .009), (.0085, .0085), (.0085, .007),
                   (.008, .004), (.007, .002)], up=UP, sides=20, density=5, exponent=.48)


def intracranial_jaw_hinge(g, p):
    """Divided neurocranium with an anterior cranial sector on a second hinge."""
    size, breadth, angle = p["size"], p["breadth"], p["elevate_deg"]
    rear = ((-.143, .016, .033, .019), (-.124, .022, .053, .036),
            (-.087, .027, .062, .041), (-.047, .033, .060, .043),
            (-.018, .037, .052, .039), (-.006, .033, .044, .033))
    front = ((.003, .037, .044, .033), (.018, .040, .046, .035),
             (.044, .037, .044, .035), (.075, .034, .037, .031),
             (.109, .029, .029, .026), (.133, .023, .025, .022),
             (.151, .019, .017, .016), (.160, .017, .008, .008))
    pivot = V(0, .012, -.006)
    g.pivots["ethmosphenoid"] = pivot * size
    for side in (-1, 1):
        g.setup(finish="direct")
        g.oval(V(side * .036 * breadth, .011, -.007) * size,
               (.014 * size, .018 * size, .020 * size), segs=24, rings=14)
    for bone, blocks in (("self", rear), ("ethmosphenoid", front)):
        g.use(bone)
        g.setup(finish="direct")
        rotation = rot(RIGHT, -radians(angle) if bone == "ethmosphenoid" else 0.)
        points = [pivot + rotation @ (V(0, y, z) - pivot) for z, y, _, _ in blocks]
        _loft(g, size, points, [(x * breadth, h) for _, _, x, h in blocks],
              up=UP, sides=34, density=5, exponent=.73)


def swallowing_orbit_plunger(g, p):
    """Globe and moving oral contact pad in a continuous orbital collar."""
    size, retract, oval = p["size"], p["retract"], p["oval"]
    profile = ((-.052, .019, .017), (-.044, .034, .031), (-.026, .046, .042),
               (-.010, .051, .044), (.004, .044, .039), (.006, .035, .031),
               (.003, .030, .027), (-.013, .029, .026), (-.033, .025, .023),
               (-.043, .019, .016))
    angles = [pi / 2 - 2 * pi * i / 56 for i in range(56)]
    g.setup(finish="direct")
    # Shape the collar around the movable eyeball opening.
    rings = [[(oval * w * cos(a), h * sin(a) + .08 * w * cos(a), z) for a in angles]
             for z, w, h in profile]
    _closed_sections(g, rings, (0, 0, -.054), (0, 0, -.046), size)
    g.slot("orbit_globe")
    globe_depth = .001 - .029 * retract
    g.oval(V(0, 0, globe_depth) * size,
           (.033 * oval * size, .031 * size, .027 * size), segs=40, rings=23)
    for vertex in g.prims[-1].v:
        x, y, z = vertex / size
        aperture = exp(-((x / .012) ** 4 + (y / .0048) ** 4))
        front = max(0., (z - globe_depth) / .027) ** 4
        vertex.z -= .0025 * size * front * aperture
    g.slot("palatal_contact")
    g.oval(V(0, -.003, -.044 - .020 * retract) * size,
           (.029 * oval * size, .026 * size, (.010 + .005 * retract) * size),
           segs=34, rings=18)


_PARTS_7 = [
    Part("projectile_tongue_skeleton", "feeding", "Ballistic tongue pad on an extended skeletal and soft-tissue tether.",
         ["ensatina", "ballistic", "tongue", "feeding"],
         {"size": SIZE_2, "reach": (.03, 1., .81), "lift": (-.38, .76, .28)},
         projectile_tongue_skeleton, orient="native", hint=FRONT_4, symmetry="center"),
    Part("gape_interlocking_mandibular_tusks", "feeding", "Mandibular strap tusks curve backward and inward above the rostrum.",
         ["strapped teeth", "beaked whale", "mandible", "display"],
         {"size": SIZE_2, "rise": (.75, 1.27, 1.), "curl": (.78, 1.18, 1.)},
         gape_interlocking_mandibular_tusks, orient="native", hint=FRONT_4, symmetry="center"),
    Part("erectile_nectar_brush_tongue", "feeding", "Distal brush with erectable filamentous papillae.",
         ["nectar bat", "tongue", "papillae", "brush"],
         {"size": SIZE_2, "length": (.78, 1.24, 1.), "erect": (0., 1., .72)},
         erectile_nectar_brush_tongue, orient="native", hint=FRONT_4, symmetry="center"),
    Part("postincisor_oral_seal", "feeding", "Lips seat behind teeth that protrude for substrate contact.",
         ["mole rat", "incisors", "oral folds", "digging"],
         {"size": SIZE_2, "gape": (0., 1., .48), "projection": (.76, 1.24, 1.)},
         postincisor_oral_seal, orient="native", hint=FRONT_4, symmetry="center",
         bones=[{"name": "jaw", "pivot": (0, -.010, -.053), "axis": (1, 0, 0), "angle": 9}]),
    Part("intracranial_jaw_hinge", "feeding", "Anterior cranial sector articulates independently of the posterior braincase.",
         ["coelacanth", "cranial joint", "ethmosphenoid", "feeding"],
         {"size": SIZE_2, "breadth": (.79, 1.22, 1.), "elevate_deg": (0., 16., 7.)},
         intracranial_jaw_hinge, orient="native", hint=FRONT_4, symmetry="center",
         bones=[{"name": "ethmosphenoid", "pivot": (0, .012, -.006), "axis": (1, 0, 0), "angle": -7}]),
    Part("swallowing_orbit_plunger", "feeding", "An orbital globe retracts toward a soft palate contact pad.",
         ["leopard frog", "orbit", "eye retraction", "swallow"],
         {"size": SIZE_2, "retract": (0., 1., .35), "oval": (.83, 1.18, 1.)},
         swallowing_orbit_plunger, orient="forward", mirror=True, hint={"u": .94, "theta": 20}, symmetry="pair"),
]
_TRAITS_7 = {
    "projectile_tongue_skeleton": {"function": "feed", "construction": "deformable", "shape": "skeletal projectile tether and broad pad"},
    "gape_interlocking_mandibular_tusks": {"function": "display", "construction": "rigid", "shape": "paired backward-curving strap teeth"},
    "erectile_nectar_brush_tongue": {"function": "feed", "construction": "deformable", "shape": "cylindrical distal tongue with brush papillae"},
    "postincisor_oral_seal": {"function": "feed", "construction": "deformable", "shape": "external incisors and separate recessed lip folds"},
    "intracranial_jaw_hinge": {"function": "feed", "construction": "rigid", "shape": "anterior and posterior cranial sectors with a hinge"},
    "swallowing_orbit_plunger": {"function": "feed", "construction": "deformable", "shape": "orbital collar with a retractile globe and oral pad"},
}


# --------------------------------------------------------------------------
# Distal bill flexure on a probing shorebird's narrow, opposed bill
# --------------------------------------------------------------------------

STATIONS = (
    (0., .0084, .0076), (.10, .0064, .0056), (.28, .0048, .0043),
    (.53, .0032, .0031), (.69, .0027, .0025), (.81, .0025, .0021),
    (.90, .0030, .00245), (.97, .0021, .00185), (1., .00065, .00065),
)


def distal_bill_flexure(g, p):
    g.setup(finish="subsurf_low")
    for upper in (True, False):
        rings = []
        for t, width, depth in STATIONS:
            distal = smoothstep(.60, 1., t)
            flex = .019 * p["flex"] * distal if upper else 0.
            gape = .024 * p["gape"] * t if not upper else 0.
            direction = 1. if upper else -1.
            curvature = -.011 * t + flex - gape
            ring = []
            for j in range(16):
                theta = math.tau * j / 16
                s = math.sin(theta)
                height = depth * (s if s > 0 else .14 * s)
                ring.append(V(width * math.cos(theta), curvature + direction * (.0011 + height),
                              .119 * t) * p["size"])
            rings.append(ring if upper else list(reversed(ring)))
        _closed_rings(g, rings)


_PARTS_8 = [
    Part("distal_bill_flexure", "feeding", "Slender probing bill with independent upper-tip flex and lower-jaw gape.",
         ["snipe", "shorebird", "rhynchokinesis", "probe bill"],
         {"size": (.7, 1.45, 1.), "flex": (0., 1., .53), "gape": (0., 1., .59)},
         distal_bill_flexure, orient="native", symmetry="center", hint={"u": .96, "theta": 0.}),
]
_TRAITS_8 = {"distal_bill_flexure": {"function": "feed", "construction": "deformable"}}


# --------------------------------------------------------------------------
# Isolated soft vestibule and specialized opposing dental surfaces
# --------------------------------------------------------------------------

SIZE_3 = {"size": (.70, 1.45, 1.)}


def pendulous_nasal_vestibule(g, p):
    size, hang = p["size"], p["hang"]
    g.setup(finish="subsurf_low")
    stations = ((.015,-.055,.035,.035),(.012,-.030,.040,.045),
                (-.010,.002,.046,.049),(-.043,.031,.049,.042),
                (-.074,.047,.043,.031),(-.091,.047,.032,.020),(-.100,.044,.012,.009))
    rings = []
    for y,z,w,depth in stations:
        rings.append([V(w*math.cos(math.tau*j/20), y*hang, z+depth*math.sin(math.tau*j/20))*size
                      for j in range(20)])
    _closed_rings(g,rings)
    skin = g.current.prims[-1]
    faces = []
    for face in skin.f:
        if set(face) not in ({82,83,102,103}, {86,87,106,107}):
            faces.append(face)
            continue
        corners = [skin.v[i] for i in face]
        center = sum(corners,V(0,0,0)) / 4
        last = face
        for width, depth in ((.84,.001),(.62,.007),(.42,.013)):
            ring = tuple(range(len(skin.v),len(skin.v)+4))
            skin.v.extend(center.lerp(corner,width)+V(0,0,-depth*size) for corner in corners)
            faces.extend((last[j],last[(j+1)%4],ring[(j+1)%4],ring[j]) for j in range(4))
            last=ring
        faces.append(last)
    skin.f=faces


def interdigitating_sieve_teeth(g, p):
    g.setup(finish="subsurf_low")
    size, gap = p["size"], p["gape"]
    for upper in (False,True):
        direction = -1 if upper else 1
        pivot = V(0, 0, -.035)
        jaw_rotation = rot(RIGHT, direction * radians(13 * gap))
        for tooth in range(4):
            width = .017*(1.07-.11*tooth)
            start = .021*tooth + (.0105 if upper else 0)
            crown_scale = 1 - .08 * tooth
            y = -direction * .0098 * crown_scale
            outline = ((0.,0.),(.04,.17),(.16,.39),(.22,.26),(.33,.60),
                       (.44,.43),(.57,1.),(.65,.57),(.77,.70),(.85,.33),
                       (.94,.43),(1.,.09),(1.,-.14),(.55,-.21),(0.,-.14))
            points = [V(.004 * sin(tooth * .80), y + direction * .018 * h * crown_scale,
                        start + width * u) for u, h in outline]
            points = [(pivot + jaw_rotation @ (point - pivot)) * size for point in points]
            g.leaf(points, RIGHT, .0067*size,cup=.05)


def radial_crushing_tooth_plates(g, p):
    g.setup(finish="subsurf_low")
    size, gap = p["size"], p["opening"]
    for upper in (False,True):
        sign = 1 if upper else -1
        y = sign*(.008+gap*.015)
        corners = ((-.025,.015),(-.023,-.008),(-.012,-.021),
                   (.002,-.021),(.024,-.013),(.036,.002),
                   (.028,.022),(.010,.030),(-.004,.022),(-.013,.022))
        g.leaf([V(x,y,z)*size for x,z in corners], -UP*sign, .006*size,cup=.12)
        root=V(-.018,y,-.004)
        for i in range(6):
            turn = lerp(-.47,1.15,i/5) + (.05 if upper else 0.)
            d=V(math.cos(turn),0,math.sin(turn))
            extent=.041-.004*abs(i-2.8)
            ridge=UP*(-sign)
            g.loft([v*size for v in (root+d*.004,root+d*(extent*.35)+ridge*.0045,
                                      root+d*(extent*.72)+ridge*.0048,
                                      root+d*extent+ridge*.002)],
                   [r*size for r in (.0022,.0036,.0032,.00055)],
                   sides=12,density=2,up=UP)


_PARTS_9 = [
    Part("pendulous_nasal_vestibule","sensory","Broad pendulous vestibule with two separately rimmed nasal passages.",
         ["saiga","nose","vestibule"],{**SIZE_3,"hang":(.68,1.18,1.)},pendulous_nasal_vestibule,
         orient="native",symmetry="center",hint={"u":.94,"theta":90.}),
    Part("interdigitating_sieve_teeth","feeding","Opposing postcanine rows with tall center cusps and smaller lobes.",
         ["seal","dentition","sieve"],{**SIZE_3,"gape":(0.,1.,.30)},interdigitating_sieve_teeth,
         orient="native",symmetry="pair",hint={"u":.89,"theta":0.}),
    Part("radial_crushing_tooth_plates","feeding","Two dense dental plates with radiating ridges and free grooves.",
         ["lungfish","tooth plate","crushing"],{**SIZE_3,"opening":(.02,1.,.38)},radial_crushing_tooth_plates,
         orient="native",symmetry="pair",hint={"u":.87,"theta":0.}),
]
_TRAITS_9={"pendulous_nasal_vestibule":{"function":"breathe","construction":"deformable"},
        "interdigitating_sieve_teeth":{"function":"feed"},"radial_crushing_tooth_plates":{"function":"feed"}}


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
    **_TRAITS_2,
    **_TRAITS_3,
    **_TRAITS_4,
    **_TRAITS_5,
    **_TRAITS_6,
    **_TRAITS_7,
    **_TRAITS_8,
    **_TRAITS_9,
}
