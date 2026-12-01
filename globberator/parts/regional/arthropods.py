"""Arthropod limb, mouthpart and shell parts.

Part of the active library: these families appear in the palette and search
and are available to the AI loop.
"""
import math

from .. import Part
from ...kit import BACK, RIGHT, UP, V, rot
from ..research_locomotion import _closed_rings


# --------------------------------------------------------------------------
# Parts for arthropod, pangolin and chiton anatomy
# --------------------------------------------------------------------------

SIZE = (.5, 1.8, 1.)
UNIT = (0., 1., 0.)


def _loft(g, size, points, sections, *, up=UP, sides=24, density=5):
    g.loft([V(point) * size for point in points],
           [tuple(value * size for value in r) if isinstance(r, tuple) else r * size for r in sections],
           up=up, sides=sides, density=density)


def _station_strip(g, size, stations, transform, *, sides=32):
    """Close a series of transverse profiles along an authored midline."""
    rings = []
    for z, x, y, width, depth, rake in stations:
        ring = []
        for i in range(sides):
            phi = math.tau * i / sides
            lateral = math.cos(phi)
            ring.append(V(transform(V(x + width * lateral, y + depth * math.sin(phi),
                                      z + rake * lateral**2))) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def stomatopod_hammer_limb(g, p):
    """Right second maxilliped with merus, short carpus, propodus and dactyl."""
    g.setup(finish="direct")
    size = p["size"]
    # Longer, inflated merus. The shoulder seat is tucked up into the thorax.
    hinge = V(.020, -.143, .140)
    _loft(g, size, [(0, .032, -.055), (0, 0, -.026), (.004, -.043, .012),
                    (.014, -.086, .065), (.020, -.119, .114), hinge],
          [(.028, .023), (.047, .032), (.064, .040), (.062, .042), (.046, .036), (.027, .024)],
          up=RIGHT)
    pose = rot(RIGHT, -p["extend"] * math.radians(55))

    def pivot(point):
        return hinge + pose @ (V(point) - hinge)

    distal = (
        # Short carpus links the distal merus to the base of the returning propodus.
        ((.020, -.132, .129), (.026, -.151, .151), (.035, -.173, .155)),
        ((.029, -.160, .153), (.045, -.181, .138), (.053, -.194, .093),
         (.057, -.196, .035), (.057, -.184, -.016), (.052, -.166, -.041)),
        # Dactyl heel is proximal to its long recurved free tip.
        ((.052, -.169, -.037), (.055, -.199, -.043), (.057, -.226, -.022),
         (.057, -.236, .014), (.056, -.235, .064), (.049, -.228, .126),
         (.038, -.216, .174)),
    )
    sections = (
        ((.024, .021), (.029, .026), (.021, .018)),
        ((.023, .022), (.031, .025), (.032, .023), (.029, .018), (.023, .014), (.015, .012)),
        ((.019, .019), (.035, .035), (.041, .036), (.033, .026),
         (.021, .013), (.011, .008), (.0017, .002)),
    )
    for points, radii in zip(distal, sections):
        _loft(g, size, [pivot(point) for point in points], radii, up=RIGHT)
    # The dactyl's inner-edge teeth are small compared with the striking heel.
    for z, y in ((.074, -.225), (.115, -.218)):
        _loft(g, size, [pivot((.056, y - .012, z - .01)), pivot((.055, y + .001, z)),
                        pivot((.054, y + .009, z + .008))], [.008, .005, .0015], up=RIGHT, sides=12)


def crustacean_tail_fan(g, p):
    """A keeled terminal plate and two biramous uropods on abdominal somite six."""
    g.setup(finish="direct")
    size = p["size"]
    _station_strip(g, size, (
        (.037, 0, .002, .058, .017, -.012), (.006, 0, .002, .120, .024, -.017),
        (-.047, 0, .003, .164, .030, -.012), (-.130, 0, .004, .174, .031, .008),
        (-.210, 0, .002, .159, .028, .016), (-.265, 0, 0, .116, .019, .011),
        (-.289, 0, 0, .046, .012, .007), (-.304, 0, 0, .013, .005, 0),
    ), V)
    # Median crest and three paired dorsal carinae.
    for x, radius, reach in ((0, .014, -.301), (.037, .009, -.259), (.072, .008, -.243),
                             (.108, .007, -.213)):
        for side in ((-1, 1) if x else (1,)):
            _loft(g, size, [(side * x * .65, .027, -.026), (side * x, .035 - x * .1, -.082),
                            (side * x * 1.04, .034 - x * .10, reach + .035),
                            (side * x * .92, .018, reach)],
                  [radius * .40, radius, radius * .60, .002], sides=14)
    # The free telson margin ends in paired submedian, intermediate and
    # lateral teeth. Their anterior roots sit inside the plate shell.
    for side in (-1, 1):
        for x, z, tip_x, tip_z, radius in (
            (.035, -.248, .036, -.324, .022),
            (.087, -.232, .098, -.311, .020),
            (.131, -.195, .146, -.273, .018),
        ):
            _loft(g, size, [(side * x, .001, z),
                            (side * (.52 * x + .48 * tip_x), 0, .52 * z + .48 * tip_z),
                            (side * tip_x, -.003, tip_z)],
                  [(radius, .013), (radius * .74, .011), .0015], sides=14, density=4)
    for side in (-1, 1):
        root = V(.135, -.014, -.030)
        swing = rot(UP, -math.radians(25 * p["spread"]))

        def outer(point):
            point = root + swing @ (V(point) - root)
            return V(side * point.x, point.y, point.z)

        _loft(g, size, [outer(v) for v in ((.104, -.010, .016), root, (.169, -.015, -.087))],
              [(.026, .015), (.038, .021), (.022, .014)], sides=20)
        # Medial endopod, long proximal exopod article, then rounded distal article.
        for stations in (
            ((-.061, .151, -.020, .017, .010, 0), (-.116, .168, -.020, .037, .013, 0),
             (-.198, .187, -.021, .043, .010, .008), (-.261, .210, -.020, .025, .006, .002),
             (-.280, .215, -.020, .007, .003, 0)),
            ((-.067, .167, .001, .018, .012, 0), (-.119, .202, .005, .038, .016, -.013),
             (-.185, .240, .006, .049, .015, -.012), (-.236, .264, .006, .036, .011, -.008),
             (-.254, .271, .004, .020, .008, 0)),
            ((-.237, .265, .005, .014, .007, 0), (-.269, .273, .002, .038, .011, -.008),
             (-.308, .284, -.001, .036, .009, -.003), (-.334, .286, -.001, .016, .005, 0),
             (-.338, .282, -.001, .005, .003, 0)),
        ):
            _station_strip(g, size, stations, outer, sides=24)
        for i in range(10):
            t = i / 9
            x = .222 + .072 * t
            z = -.112 - .121 * t
            _loft(g, size, [outer((x, .007, z)), outer((x + .016, .009, z - .008)),
                            outer((x + .026, .007, z - .024))],
                  [(.007, .005), (.006, .004), .0013], sides=10, density=3)


def crustacean_swimmerets(g, p):
    """Five serial pairs of abdominal pleopods, each with two paddle rami."""
    g.setup(finish="direct")
    size = p["size"]
    # Spacing is a relative construction target from the published O. scyllarus G/L ratio.
    for row in range(5):
        for side in (-1, 1):
            fraction = row / 4
            socket = V(side * (.124 - .021 * fraction), 0, .133 - row * .067)
            # The downstroke uses posterior-to-anterior phase offsets.
            # In recovery these offsets close up toward common anterior reach.
            phase = p["stroke"]
            recovery = max(0., math.sin(math.tau * phase))
            swing_phase = phase + row * .14 * (1 - .9 * recovery)
            pitch = math.radians(-23 + 49 * math.sin(math.tau * swing_phase))
            sweep = rot(RIGHT, pitch)
            span = 1 - .20 * fraction

            def place(point):
                point = V(point) * span
                return socket + sweep @ V(side * point.x, point.y, point.z)

            _loft(g, size, [place(v) for v in ((0, .036, 0), (.009, -.023, -.006),
                                               (.014, -.066, -.022))], [(.025, .017), (.025, .017),
                                                                        (.031, .015)], up=RIGHT, sides=18, density=4)
            for points, sections in (
                (((.014, -.060, -.017), (.030, -.092, -.040), (.050, -.126, -.068),
                  (.063, -.154, -.090), (.061, -.166, -.099)),
                 ((.019, .007), (.036, .009), (.042, .008), (.028, .005), (.006, .002))),
                (((.010, -.058, -.021), (-.019, -.086, -.038), (-.036, -.108, -.068),
                  (-.041, -.121, -.090), (-.038, -.128, -.102)),
                 ((.017, .007), (.029, .008), (.034, .007), (.021, .004), (.005, .002))),
            ):
                _loft(g, size, [place(v) for v in points], sections, up=RIGHT, sides=18, density=4)


def centipede_forcipules(g, p):
    """Midline coxosternite and paired modified first trunk appendages."""
    g.setup(finish="direct")
    size = p["size"]
    _station_strip(g, size, (
        (-.101, 0, .021, .036, .011, 0), (-.085, 0, .012, .091, .027, -.009),
        (-.038, 0, .003, .138, .032, -.008), (.012, 0, -.001, .140, .033, -.011),
        (.052, 0, .001, .114, .029, -.008), (.076, 0, .006, .060, .023, -.003),
        (.084, 0, .010, .037, .008, -.003),
    ), V)
    for side in (-1, 1):
        hinge = V(.115, -.006, .006)
        turn = rot(UP, math.radians(27 * p["open"]))

        def place(point):
            point = hinge + turn @ (V(point) - hinge)
            return V(side * point.x, point.y, point.z)

        # The broad trochanteroprefemur narrows across two short articles.
        for path, radii in (
            (((.111, -.004, -.017), (.132, -.014, .014), (.151, -.025, .053),
              (.147, -.030, .087)), ((.033, .024), (.041, .025), (.037, .023), (.027, .020))),
            (((.150, -.030, .077), (.143, -.033, .101), (.135, -.036, .120)),
             ((.026, .018), (.025, .018), (.021, .015))),
            (((.138, -.036, .111), (.123, -.040, .139), (.092, -.045, .164),
              (.058, -.050, .170), (.028, -.052, .153), (.021, -.054, .136)),
             ((.027, .020), (.032, .023), (.027, .018), (.016, .013), (.008, .006), .0016)),
        ):
            _loft(g, size, [place(v) for v in path], radii)
        for i in range(4):
            x = side * (.012 + i * .011)
            _loft(g, size, [(x, -.005, .069), (x, -.007, .082), (x, -.008, .092 - .001 * i)],
                  [.009, .009, .002], sides=12, density=3)


def odonate_prehensile_labium(g, p):
    """Darner nymph flat mask with an unfolding postmentum and terminal palps."""
    g.setup(finish="direct")
    size = p["size"]
    deploy = p["extend"]
    proximal = rot(RIGHT, math.radians(166 - 135 * deploy))
    endpoint = V(0, 0, .161)
    knee = proximal @ endpoint
    distal = proximal @ rot(RIGHT, math.radians(-161 + 163 * deploy))
    _station_strip(g, size, (
        (-.017, 0, .010, .031, .013, 0), (0, 0, 0, .035, .017, 0),
        (.042, 0, 0, .032, .016, 0), (.102, 0, 0, .029, .013, 0),
        (.158, 0, 0, .034, .015, 0), (.173, 0, 0, .018, .009, 0),
    ), lambda v: proximal @ v)

    def place(point):
        return knee + distal @ V(point)

    _station_strip(g, size, (
        (-.009, 0, 0, .016, .008, 0), (.015, 0, 0, .029, .012, 0),
        (.052, 0, 0, .037, .013, 0), (.111, 0, -.002, .051, .015, 0),
        (.154, 0, -.004, .065, .015, -.005), (.180, 0, -.007, .068, .014, -.017),
        (.193, 0, -.008, .049, .009, -.019), (.198, 0, -.008, .015, .004, -.009),
    ), place)
    for side in (-1, 1):
        pivot = V(.054, -.004, .165)
        turn = rot(UP, math.radians(45 * p["spread"]))

        def palp(point):
            v = pivot + turn @ (V(point) - pivot)
            return place((side * v.x, v.y, v.z))

        _loft(g, size, [palp(v) for v in ((.051, -.003, .157), (.063, -.005, .174),
                                         (.068, -.007, .196), (.060, -.011, .217))],
              [(.013, .011), (.020, .013), (.017, .010), (.011, .006)])
        _loft(g, size, [palp(v) for v in ((.063, -.008, .193), (.068, -.010, .219),
                                         (.057, -.013, .243), (.035, -.015, .250),
                                         (.019, -.017, .240))],
              [(.012, .008), (.012, .008), (.010, .006), (.006, .005), .0015])
        for i in range(3):
            z = .190 + .009 * i
            x = .054 + .003 * i
            _loft(g, size, [palp((x, -.011, z)), palp((x - .010, -.012, z + .004)),
                            palp((x - .013, -.012, z + .009))], [.004, .003, .0009],
                  sides=10, density=3)


def sea_spider_ovigers(g, p):
    """Female Nymphon natans oviger with ten articles and one terminal claw."""
    g.setup(finish="direct")
    # Staples (2025), SAMA E9438. The published millimetre dimensions are
    # displayed at 10x natural scale. Poses and diameters are inferred.
    size = .010 * p["size"]
    lengths = (.16, .31, .39, 1.12, 1.31, .66, .37, .29, .24, .23)
    headings = (15, -31, -14, 4, -65, -138, -154, -170, -196, -222)
    radii = (.095, .116, .108, .110, .115, .092, .073, .065, .058, .053, .047)
    start = V(0, .08, 0)
    for index, (length, degrees, r0, r1) in enumerate(zip(lengths, headings, radii, radii[1:])):
        angle = math.radians(degrees)
        axis = V(.06, -math.cos(angle), math.sin(angle)).normalized()
        end = start + axis * length
        _loft(g, size, [start, start.lerp(end, .16), start.lerp(end, .76), end],
              [r0 * .70, r0, r1 * .94, r1 * .70], sides=18)
        if index >= 6:
            inward = RIGHT.cross(axis).normalized()
            count = (13, 10, 10, 9)[index - 6]
            for i in range(count):
                t = .13 + .78 * i / (count - 1)
                root = start.lerp(end, t)
                _loft(g, size, [root + inward * r1 * .54,
                                root + inward * r1 * 1.15 + axis * .006,
                                root + inward * r1 * 1.78 + axis * .022],
                      [r1 * .19, r1 * .15, r1 * .055], sides=8, density=2)
        start = end
    _loft(g, size, [start, start + V(0, .042, .026), start + V(-.015, .091, .058),
                    start + V(-.026, .111, .031)], [.043, .033, .022, .0035], sides=14)


def horseshoe_crab_telson_spike(g, p):
    """Rigid Limulus tail with subtriangular section and a single ball-joint root."""
    g.setup(finish="direct")
    # Shaft sections and 251 mm pivot-to-tip length follow the registered
    # Bicknell et al. adult female va.06 CT mesh. The cap fits the posterior seat.
    size = .30 * p["size"]
    rotate = rot(UP, math.radians(p["yaw"])) @ rot(RIGHT, math.radians(p["pitch"]))
    profile = ((0, 1), (.24, .86), (.86, -.34), (1, -.61), (.89, -.74),
               (.50, -.69), (0, -.57), (-.50, -.69), (-.89, -.74), (-1, -.61),
               (-.86, -.34), (-.24, .86))
    rings = []
    for z, w, h, keel, blend in (
        (.050, .006, .005, 0, 0), (.043, .025, .022, 0, 0),
        (.024, .044, .033, 0, .12), (.001, .047, .036, .001, .33),
        (-.029, .043, .039, .003, .80), (-.092, .0345, .037, -.013, 1),
        (-.215, .0267, .0343, -.0154, 1), (-.408, .0236, .0275, -.0186, 1),
        (-.568, .0209, .0241, -.0185, 1), (-.701, .0184, .0202, -.0164, 1),
        (-.751, .0170, .0184, -.0164, 1), (-.791, .013, .015, -.0157, 1),
        (-.811, .0085, .010, -.0135, 1), (-.8363, .001, .002, -.009, 1),
    ):
        ring = []
        for index, (x, y) in enumerate(profile):
            theta = math.tau * index / len(profile)
            section_x = (1 - blend) * math.sin(theta) + blend * x
            section_y = (1 - blend) * math.cos(theta) + blend * y
            ring.append(rotate @ V(section_x * w, keel + section_y * h, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def imbricated_scale_armor(g, p):
    """A staggered trunk-to-tail scale field on an analytic curved host patch."""
    g.setup(finish="direct")
    size = p["size"]
    span = p["wrap"]
    # Theta zero is dorsal. The longitudinal transition narrows to the tail.
    for row in range(10):
        t = row / 9
        count = (11, 10, 11, 10, 9, 8, 7, 6, 5, 4)[row]
        step = 2 * span / count
        for column in range(count):
            theta = (column + .5) * step - span
            rings = []
            for rear, breadth, offset, height in ((-.014, .36, -.009, .007), (0, .77, -.006, .011),
                                                   (.028, 1.10, .001, .013), (.070, 1.05, .010, .013),
                                                   (.102, .74, .015, .010), (.122, .27, .021, .007),
                                                   (.126, .07, .021, .003)):
                progress = min(1., max(0., t + rear * .86))
                taper = 1 - .64 * progress**2.15
                z = .46 - .091 * row - rear
                ring = []
                for i in range(14):
                    angle = math.tau * i / 14
                    beta = theta + .53 * step * breadth * math.cos(angle)
                    shell = offset + height * math.sin(angle)
                    radius_x = .218 * taper + shell
                    radius_y = .187 * taper + shell
                    ring.append(V(radius_x * math.sin(beta), radius_y * math.cos(beta) - .187, z) * size)
                rings.append(ring)
            _closed_rings(g, rings)


def _chiton_frame(z, curl):
    """Rigid transverse valve frame on the curved axial surface."""
    angle = z * curl
    if not curl:
        return V(0, 0, z), rot(RIGHT, 0)
    return V(0, (math.cos(angle) - 1) / curl, math.sin(angle) / curl), rot(RIGHT, angle)


def chiton_valved_dorsum(g, p):
    """Eight transverse valves arranged front-over-back on a low oval girdle bed."""
    g.setup(finish="direct")
    size, curl = p["size"], math.radians(p["curl"])
    for index, (center, width, length, height) in enumerate((
        (.423, .180, .158, .119), (.315, .232, .146, .134), (.197, .255, .151, .145),
        (.077, .270, .152, .153), (-.045, .269, .152, .153), (-.167, .251, .152, .145),
        (-.288, .222, .152, .129), (-.411, .169, .176, .110),
    )):
        root, basis = _chiton_frame(center, curl)
        # End valves are rounded caps. Intermediate valves have an anterior
        # insertion tongue and a broad, elevated posterior overhang.
        rows = (
            ((.52, .04, .30, 0), (.42, .62, .70, .05), (.22, .89, .87, .06),
             (0, 1, 1, .05), (-.24, .97, 1, .05), (-.48, .88, .83, .05), (-.56, .62, .54, .02))
            if index == 0 else
            ((.51, .64, .42, .04), (.37, .91, .62, .10), (.13, 1, .87, .13),
             (-.13, .94, 1, .10), (-.30, .77, .90, .06), (-.47, .42, .65, .03), (-.56, .05, .30, 0))
            if index == 7 else
            ((.55, .40, .51, -.04), (.44, .73, .68, .03), (.28, .93, .85, .09),
             (0, 1, .96, .16), (-.30, .97, 1, .20), (-.51, .90, .93, .22), (-.55, .78, .83, .19))
        )
        rings = []
        for station, span, arch, rake in rows:
            ring = []
            for i in range(32):
                angle = math.tau * i / 32
                lateral = math.cos(angle)
                dome = max(0, (1 - lateral**2))**.73
                v = V(width * span * lateral, .015 + height * arch * dome +
                      math.sin(angle) * .007 * arch, length * (station + rake * lateral**2))
                ring.append((root + basis @ v) * size)
            rings.append(ring)
        _closed_rings(g, rings)


def chiton_pedal_sole(g, p):
    """Continuous shallow sole lying within the pallial groove, with raised ends."""
    g.setup(finish="direct")
    size, width = p["size"], p["width"] * .82
    # Mounting surface remains at the shared chiton body datum (Y=0).
    _station_strip(g, size, (
        (.382, 0, -.033, .014 * width, .009, -.004), (.355, 0, -.052, .074 * width, .025, -.007),
        (.301, 0, -.061, .125 * width, .039, -.012), (.228, 0, -.062, .155 * width, .043, -.006),
        (.120, 0, -.065, .166 * width, .046, 0), (.010, 0, -.066, .167 * width, .045, 0),
        (-.110, 0, -.064, .165 * width, .045, 0), (-.223, 0, -.060, .153 * width, .043, .006),
        (-.321, 0, -.057, .113 * width, .039, .005), (-.373, 0, -.040, .063 * width, .023, .010),
        (-.396, 0, -.025, .014 * width, .009, .002),
    ), lambda v: V(v.x, -.066 + math.copysign(abs(v.y + .066)**.82 * .54, v.y + .066), .875 * v.z - .014))


_PARTS_1 = [
    Part("stomatopod_hammer_limb", "feeding", "Stomatopod second maxilliped with a folded dactyl club.",
         ["mantis shrimp", "stomatopod", "dactyl club"], {"size": SIZE, "extend": UNIT},
         stomatopod_hammer_limb, orient="native", symmetry="pair", mirror=True),
    Part("crustacean_tail_fan", "locomotion", "Keeled telson and paired biramous uropods.",
         ["mantis shrimp", "crustacean", "tail", "uropod", "telson"], {"size": SIZE, "spread": (.0, 1., .36)},
         crustacean_tail_fan, attach="tip", orient="native", symmetry="pair"),
    Part("crustacean_swimmerets", "locomotion", "Five paired biramous abdominal paddles on a series of ventral roots.",
         ["mantis shrimp", "pleopod", "swimming"], {"size": SIZE, "stroke": (0., 1., .28)},
         crustacean_swimmerets, orient="native", symmetry="pair"),
    Part("centipede_forcipules", "feeding", "Paired hooked forcipules joined by a midline coxosternite.",
         ["centipede", "myriapod", "forcipule"], {"size": SIZE, "open": UNIT}, centipede_forcipules,
         orient="native", symmetry="pair"),
    Part("odonate_prehensile_labium", "feeding", "Folding flat larval labium with opposed hooked palps.",
         ["dragonfly", "nymph", "labium", "labial mask"],
         {"size": SIZE, "extend": UNIT, "spread": UNIT}, odonate_prehensile_labium,
         orient="native", symmetry="center"),
    Part("sea_spider_ovigers", "manipulation", "Slender ten-article oviger with terminal grooming spines.",
         ["sea spider", "pycnogonid", "brooding", "oviger"], {"size": SIZE}, sea_spider_ovigers,
         orient="native", symmetry="pair", mirror=True),
    Part("horseshoe_crab_telson_spike", "locomotion", "Single tapered rigid telson spike.",
         ["horseshoe crab", "limulus", "righting", "telson"],
         # A conservative static range for the registered va.06 shield fixture.
         {"size": SIZE, "pitch": (-60., 20., 0.), "yaw": (-28., 28., 0.)}, horseshoe_crab_telson_spike,
         attach="tip", orient="native", symmetry="center"),
    Part("imbricated_scale_armor", "aesthetics", "Curved patch of staggered, overlapping pangolin scales.",
         ["pangolin", "scale", "armor", "imbrication"], {"size": SIZE, "wrap": (.95, 2.10, 1.62)},
         imbricated_scale_armor, orient="native", symmetry="repeated"),
    Part("chiton_valved_dorsum", "aesthetics", "Eight overlapping shell valves with rounded end caps.",
         ["chiton", "polyplacophoran", "valve", "girdle"], {"size": SIZE, "curl": (0., 85., 0.)},
         chiton_valved_dorsum, orient="native", symmetry="repeated"),
    Part("chiton_pedal_sole", "locomotion", "Broad continuous ventral foot with rounded toe and heel margins.",
         ["chiton", "polyplacophoran", "pedal sole", "muscular foot"], {"size": SIZE, "width": (.76, 1.24, 1.)},
         chiton_pedal_sole, orient="native", host="body_plan", symmetry="center"),
]


_TRAITS_1 = {
    "crustacean_tail_fan": {"function": "swim"},
    "crustacean_swimmerets": {"function": "swim"},
    "sea_spider_ovigers": {"function": "grasp"},
    "horseshoe_crab_telson_spike": {"function": "balance"},
    "imbricated_scale_armor": {"function": "protect"},
    "chiton_valved_dorsum": {"function": "protect"},
    "chiton_pedal_sole": {"function": "support"},
}


# --------------------------------------------------------------------------
# Local arthropod anatomy parts in a +Y dorsal, +Z anterior frame
# --------------------------------------------------------------------------

def coiling_siphoning_proboscis(g, p):
    """Joined monarch galeae with a narrowing coil and a closed apex."""
    g.setup(finish="direct")
    size = p["size"]
    uncoil = p["uncoil"]
    count = 137
    step = .40 / (count - 1)
    total_bend = 16.25 * (1 - uncoil)**1.25 + .64 * uncoil
    center = V(0, 0, -.012)
    rings = []
    for index in range(count):
        u = index / (count - 1)
        # The curled distal region has tighter bends than the base. The
        # station distance stays constant while the centerline deploys.
        turn = -.11 + total_bend * (.53 * u + .47 * u**2)
        normal = V(0, math.cos(turn), math.sin(turn))
        taper = (1 - u)**.48
        radius = .00135 + .0046 * taper
        ring = []
        for point in range(20):
            theta = math.tau * point / 20
            across = math.cos(theta)
            depth = math.sin(theta) * (1 - .25 * math.exp(-(across / .24)**2))
            ring.append((center + RIGHT * (radius * across) + normal * (radius * .77 * depth)) * size)
        rings.append(ring)
        mid = u + .5 / (count - 1)
        turn = -.11 + total_bend * (.53 * mid + .47 * mid**2)
        center += V(0, -math.sin(turn), math.cos(turn)) * step
    _closed_rings(g, rings)


def opposed_spined_foreleg(g, p):
    """Mantis coxa, deep spined femur and opposing tibia with a slender tarsus."""
    g.setup(finish="direct")
    size = p["size"]
    knee = V(0, -.121, .292)
    _loft(g, size, ((0, .015, -.022), (0, -.006, .005), (0, -.041, .025),
                    (0, -.084, .056), (0, -.105, .074), (0, -.114, .089)),
          ((.016, .014), (.022, .017), (.022, .018), (.017, .014),
           (.014, .012), (.015, .013)), up=RIGHT)
    _loft(g, size, ((0, -.105, .073), (0, -.112, .094), (0, -.120, .132),
                    (0, -.118, .173), (0, -.115, .219), (0, -.118, .268), knee),
          ((.013, .015), (.018, .022), (.025, .033), (.028, .038),
           (.023, .034), (.016, .023), (.013, .014)), up=RIGHT)
    for side, spine_count, length in ((-1, 9, .021), (1, 6, .028)):
        for i in range(spine_count):
            t = i / (spine_count - 1)
            start = V(side * (.013 - .006 * t), -.146 - .005 * math.sin(math.pi * t), .134 + .132 * t)
            reach = length * (1.04 - .27 * t) * (1 if i % 2 == 0 else .78)
            _loft(g, size, (start, start + V(side * .002, -.5 * reach, .002),
                            start + V(side * .002, -reach, .008)),
                  (.0053 - .0014 * t, .0034 - .0009 * t, .00065), up=RIGHT, sides=12, density=3)

    tilt = rot(RIGHT, -math.radians(4 + p["open"] * 96))

    def tibia(point):
        return knee + tilt @ V(point)

    _loft(g, size, [tibia(v) for v in (
        (0, 0, .007), (.004, -.018, -.013), (.009, -.032, -.05),
        (.012, -.043, -.099), (.018, -.051, -.146), (.022, -.058, -.176),
    )], ((.012, .013), (.015, .014), (.014, .013), (.012, .010),
         (.009, .008), (.006, .007)), up=RIGHT)
    for side, spine_count in ((-1, 11), (1, 8)):
        for i in range(spine_count):
            t = i / (spine_count - 1)
            root = V(.010 + .011 * t + side * .007, -.022 - .030 * t, -.033 - .128 * t)
            _loft(g, size, [tibia(root + v) for v in
                            (V(0, 0, 0), V(side * .002, .008, .002),
                             V(side * .003, .017 - .004 * t, .006))],
                  (.0036, .0024, .00048), up=RIGHT, sides=10, density=3)
    _loft(g, size, [tibia(v) for v in (
        (.022, -.057, -.172), (.022, -.049, -.181), (.022, -.039, -.182),
        (.022, -.030, -.177), (.022, -.028, -.167),
    )], (.0058, .0053, .0038, .0024, .00065), up=RIGHT, sides=12, density=3)
    start = V(.022, -.058, -.173)
    for length, r0 in ((.017, .0056), (.014, .0046), (.011, .0035), (.009, .0026)):
        end = start + V(.002, -.52 * length, -.85 * length)
        _loft(g, size, [tibia(start), tibia(start.lerp(end, .34)), tibia(end)],
              [r0 * .80, r0, r0 * .62], up=RIGHT, sides=12, density=3)
        start = end


def fossorial_tibial_shovel(g, p):
    """Four toothed mole-cricket tibial blade with an offset articulated tarsus."""
    g.setup(finish="direct")
    size = p["size"]
    turn = rot(RIGHT, math.radians(p["pitch"]))
    # Side outline around the single rigid tibial shell. The four teeth are
    # continuous with the shovel and decrease toward the tarsal roots.
    outline = (
        (.028, -.014), (.041, .010), (.050, .068), (.081, .141),
        (.097, .192), (.093, .216), (.078, .231), (.073, .230),
        (.072, .210), (.062, .169), (.049, .176), (.048, .210),
        (.034, .240), (.024, .247), (.018, .243), (.021, .229),
        (.019, .192), (.010, .177), (.002, .182), (.003, .218),
        (-.011, .237), (-.022, .241), (-.028, .236), (-.022, .220),
        (-.022, .188), (-.031, .173), (-.039, .174), (-.046, .207),
        (-.059, .217), (-.066, .216), (-.066, .208), (-.057, .186),
        (-.056, .165), (-.048, .135), (-.044, .102), (-.039, .053),
        (-.034, .012), (-.023, -.012), (-.006, -.021), (.014, -.021),
    )
    rings = []
    for x, factor in ((-.021, .77), (-.012, .98), (.001, 1), (.014, .96), (.021, .73)):
        ring = []
        for y, z in outline:
            depth = x * (1 - .70 * max(0., (z - .15) / .10))
            ring.append(turn @ V(depth, y * factor, .095 + (z - .095) * factor) * size)
        rings.append(ring)
    _closed_rings(g, rings)
    tarsus_root = V(.016, -.046, .137)
    tarsus_turn = rot(RIGHT, math.radians(-10 - 40 * p["tarsus"]))

    def foot(v):
        return turn @ (tarsus_root + tarsus_turn @ V(v))

    for path, radii in (
        (((0, 0, -.012), (.009, -.010, .009), (.014, -.028, .025)),
         ((.011, .012), (.014, .024), (.009, .012))),
        (((.014, -.027, .021), (.021, -.042, .034), (.020, -.056, .042)),
         ((.010, .012), (.010, .019), (.007, .010))),
        (((.020, -.055, .039), (.023, -.068, .047), (.022, -.085, .052)),
         (.007, .006, .0042)),
    ):
        _loft(g, size, [foot(v) for v in path], radii, up=RIGHT, sides=16, density=4)
    for side in (-1, 1):
        _loft(g, size, [foot(v) for v in ((.022 + side * .003, -.083, .051),
                                        (.022 + side * .004, -.094, .060),
                                        (.022 + side * .005, -.093, .070))],
              (.003, .0022, .0006), up=RIGHT, sides=10, density=3)


def clubbed_halter_balance_organ(g, p):
    """Housefly haltere with a bent shaft, basal shoulder and pendant club."""
    g.setup(finish="direct")
    size = p["size"]
    swing = rot(UP, math.radians(p["sweep"]))
    _loft(g, size, [swing @ V(v) for v in (
        (0, 0, -.018), (0, 0, -.008), (0, 0, .003), (.001, .001, .023),
        (.003, .002, .041), (.006, .004, .066), (.009, .003, .093),
        (.014, .000, .111), (.018, -.005, .120), (.024, -.018, .123),
        (.028, -.029, .125), (.031, -.041, .126), (.032, -.047, .126),
    )], ((.009, .008), (.013, .011), (.012, .010), (.007, .006),
         (.005, .005), (.005, .0045), (.0048, .0052), (.0065, .007),
         (.010, .010), (.017, .014), (.019, .016), (.014, .012), (.005, .005)),
          up=RIGHT, sides=24, density=4)


def bipectinate_sensory_antenna(g, p):
    """Silkmoth antennal stem and two arrays of macroscopic flagellar rami."""
    g.setup(finish="direct")
    size = p["size"]
    turn = rot(UP, math.radians(p["yaw"]))
    def stem(t):
        return V(0, .175 * t - .32 * t**2.45, .345 * t)

    stations = (-.05, 0, .09, .22, .37, .60, .81, .95, 1)
    _loft(g, size, [turn @ stem(max(0, t)) + turn @ V(0, 0, min(0, t) * .345)
                    for t in stations],
          ((.009, .008), (.011, .009), (.010, .008), (.008, .007),
           (.0071, .0055), (.005, .0042), (.0032, .0030), (.0022, .002),
           (.0010, .0009)), up=RIGHT)
    for i in range(34):
        u = i / 33
        t = .115 + .858 * u
        root = stem(t) + V(0, -.0015, 0)
        tangent = (stem(t + .0001) - stem(t)).normalized()
        inward = RIGHT.cross(tangent).normalized()
        length = .012 + .102 * math.sin(math.pi * u**.77)**.89
        thick = .0016 + .0017 * (1 - u)
        for side in (-1, 1):
            # The rows enclose a shallow basket beneath the curved stem.
            branch = length * (inward * .866 + RIGHT * (side * .5))
            points = (root, root + branch * .23 + tangent * .004,
                      root + branch * .56 + tangent * .013,
                      root + branch * .84 + tangent * .022,
                      root + branch + tangent * (.018 + .004 * (1 - u)))
            _loft(g, size, [turn @ v for v in points],
                  ((thick, thick * .94), (thick * .9, thick * .92),
                   (thick * .70, thick * .76), (thick * .51, thick * .57), (.00040, .00047)),
                  up=UP, sides=10, density=3)


def hooked_soft_abdominal_proleg(g, p):
    """Hornworm proleg with a soft, retracting planta and a crescent of crochets."""
    g.setup(finish="direct")
    size = p["size"]
    compress = p["compress"]
    depth = 1 - .26 * compress
    spread = 1 + .13 * compress
    _loft(g, size, [(x, y * depth, z) for x, y, z in (
        (0, .027, -.005), (0, .012, -.005), (0, -.008, -.006),
        (.004, -.024, -.004), (.012, -.046, -.002), (.017, -.066, 0),
        (.018, -.081, .001), (.019, -.098, .003), (.019, -.106, .003),
    )], [(.053, .052), (.080, .070), (.084, .074), (.063, .060),
         (.063, .065), (.058, .058), (.050 * spread, .054 * spread),
         (.054 * spread, .058 * spread), (.038 * spread, .046 * spread)], up=RIGHT)
    for index in range(18):
        angle = math.radians(-104 + 208 * index / 17)
        direction = V(math.cos(angle), 0, math.sin(angle))
        y = -.098 * depth
        root = direction * (.047 * spread) + V(.019, y, .003)
        length = .0115 if index % 2 else .014
        down = UP * (-length * (1 - .47 * compress))
        _loft(g, size, (root, root + down * .53 + direction * .002,
                        root + down * .94 - direction * .002,
                        root + down * .86 - direction * .0061),
              (.0028, .0026, .0017, .00055), up=RIGHT, sides=10, density=3)


_PARTS_2 = [
    Part("coiling_siphoning_proboscis", "feeding", "A joined pair of flexible galeae stows in a narrowing ventral coil.",
         ["monarch", "butterfly", "proboscis", "galeae"], {"size": SIZE, "uncoil": UNIT},
         coiling_siphoning_proboscis, orient="native", symmetry="center"),
    Part("opposed_spined_foreleg", "manipulation", "A long coxa carries a mantis femur and opposing spined tibia.",
         ["mantis", "foreleg", "coxal grasp", "raptorial"], {"size": SIZE, "open": (0., 1., .25)},
         opposed_spined_foreleg, orient="native", symmetry="pair"),
    Part("fossorial_tibial_shovel", "locomotion", "A four-tooth tibial shovel articulates beside an inset tarsus.",
         ["mole cricket", "digging", "tibia", "fossorial"],
         {"size": SIZE, "pitch": (-32., 32., 0.), "tarsus": (0., 1., .65)},
         fossorial_tibial_shovel, orient="native", symmetry="pair"),
    Part("clubbed_halter_balance_organ", "sensory", "A reduced fly hindwing has a narrow shaft, bulb and basal swing.",
         ["housefly", "haltere", "balance", "flight sensation"], {"size": SIZE, "sweep": (-32., 32., 0.)},
         clubbed_halter_balance_organ, orient="native", symmetry="pair"),
    Part("bipectinate_sensory_antenna", "sensory", "A silkmoth antennal stem carries tapering lateral rami on both sides.",
         ["silkmoth", "antenna", "pectinate", "rami"], {"size": SIZE, "yaw": (-28., 28., 0.)},
         bipectinate_sensory_antenna, orient="native", symmetry="pair"),
    Part("hooked_soft_abdominal_proleg", "locomotion", "A soft caterpillar proleg carries a crescent of jointless cuticular hooks.",
         ["hornworm", "caterpillar", "proleg", "crochets"], {"size": SIZE, "compress": UNIT},
         hooked_soft_abdominal_proleg, orient="native", symmetry="pair"),
]

_TRAITS_2 = {
    "coiling_siphoning_proboscis": {"function": "feed"},
    "opposed_spined_foreleg": {"function": "grasp"},
    "fossorial_tibial_shovel": {"function": "dig"},
    "clubbed_halter_balance_organ": {"function": "balance"},
    "bipectinate_sensory_antenna": {"function": "sense"},
    "hooked_soft_abdominal_proleg": {"function": "grasp"},
}


# --------------------------------------------------------------------------
# External arthropod anatomy parts with +Y dorsal and +Z anterior
# --------------------------------------------------------------------------

def opposed_terminal_forceps(g, p):
    """Paired male earwig cerci, with a basal expansion and long curved tips."""
    g.setup(finish="direct")
    size = p["size"]
    for side in (-1, 1):
        root = V(.036, 0, 0)
        swivel = rot(UP, -math.radians(25 * p["open"]))

        def place(local):
            value = root + swivel @ V(local)
            return V(value.x * side, value.y, value.z)

        _loft(g, size, [place(v) for v in (
            (0, .002, .028), (.001, .003, .005), (.014, .003, -.020),
            (.035, .005, -.046), (.052, .008, -.081), (.060, .012, -.121),
            (.056, .015, -.159), (.042, .017, -.186), (.022, .019, -.199),
            (-.015, .020, -.197), (-.032, .019, -.186),
        )], ((.012, .009), (.020, .013), (.018, .013), (.014, .011),
             (.012, .010), (.010, .008), (.008, .007), (.006, .0052),
             (.0041, .004), (.0024, .0027), (.0007, .001)),
              up=RIGHT, sides=22)
        # The small medial shoulder lies at the transition from base to curve.
        _loft(g, size, [place(v) for v in ((.015, .002, -.036), (.007, .002, -.038),
                                           (-.002, .004, -.034), (-.006, .006, -.028))],
              ((.010, .008), (.007, .006), (.004, .004), (.0008, .0012)),
              up=UP, sides=14, density=4)


def overhanging_pronotal_crown(g, p):
    """Bocydium pronotal truss with four globes and one long trailing spine."""
    g.setup(finish="direct")
    size = p["size"]
    _loft(g, size, (
        (0, -.032, -.008), (0, -.014, -.009), (0, .001, -.008), (0, .040, .006),
        (0, .082, .012), (0, .105, .013), (0, .114, .010),
    ), ((.037, .024), (.046, .031), (.041, .028), (.030, .019),
        (.018, .015), (.017, .017), (.013, .014)), up=RIGHT)
    for side in (-1, 1):
        for row in (0, 1):
            end_x = .090 - .044 * row
            end_y = .115 + .047 * row
            end_z = .020 + .022 * row
            _loft(g, size, [(side * x, y, z) for x, y, z in (
                (.010, .102 + .003 * row, .010), (.025, .102 + .016 * row, .015),
                (end_x * .79, end_y - .013, end_z - .003), (end_x * .92, end_y - .005, end_z),
                (end_x, end_y, end_z), (end_x * 1.06, end_y + .008, end_z + .002),
                (end_x * 1.08, end_y + .018, end_z + .003),
                (end_x * 1.08, end_y + .026, end_z + .003),
            )], (.010, .009, .007, .0084, .012, .0183, .0158, .007),
                  up=UP, sides=20)
    _loft(g, size, (
        (0, .101, .010), (0, .111, -.027), (0, .107, -.074),
        (0, .093, -.132), (0, .074, -.198), (0, .049, -.259), (0, .031, -.301),
    ), (.013, .014, .012, .0093, .0065, .0036, .0007), up=RIGHT, sides=20)


def rigid_eyestalk_antenna_crown(g, p):
    """One male Teleopsis head projection with its distal lens and antennal seat."""
    g.setup(finish="direct")
    size = p["size"]
    _loft(g, size, (
        (-.028, -.006, -.005), (.005, .004, -.002), (.038, .021, .000),
        (.086, .046, .008), (.155, .073, .012), (.235, .091, .018),
        (.318, .107, .019), (.367, .115, .019), (.405, .122, .019),
    ), ((.022, .025), (.023, .027), (.018, .023), (.012, .018),
        (.008, .014), (.007, .010), (.008, .011), (.013, .016), (.023, .022)), up=UP)
    _loft(g, size, (
        (.387, .119, .020), (.396, .119, .020), (.412, .120, .021),
        (.437, .121, .020), (.455, .121, .019), (.463, .120, .017),
    ), ((.014, .014), (.026, .026), (.033, .031), (.035, .032),
        (.027, .027), (.009, .011)), up=UP, sides=30)
    # The antennal collar sits medial to the eye at the anterior margin.
    rings = []
    for z, radius in ((.026, .008), (.038, .010), (.045, .009), (.047, .006),
                      (.044, .0045), (.040, .0035)):
        rings.append([V(.382 + radius * math.cos(a * math.tau / 18),
                        .115 + radius * .78 * math.sin(a * math.tau / 18), z) * size
                      for a in range(18)])
    _closed_rings(g, rings)


def stiff_to_membranous_forewing(g, p):
    """One hemelytron with an integrated corium, clavus and thin venated tip."""
    g.setup(finish="direct")
    size = p["size"]
    swivel = rot(UP, -math.radians(33 * p["raise"])) @ rot(RIGHT, math.radians(48 * p["raise"]))
    stations = (
        (0, 0, .014), (.05, .008, .024), (.13, .026, .044), (.24, .046, .072),
        (.36, .065, .094), (.51, .082, .106), (.64, .087, .109), (.75, .097, .100),
        (.84, .111, .088), (.92, .121, .075), (.97, .135, .057), (1, .151, .019),
    )
    rings = []
    for index in range(61):
        t = index / 60
        hi = next((i for i, row in enumerate(stations) if row[0] > t), len(stations) - 1)
        t0, center0, width0 = stations[hi - 1]
        t1, center1, width1 = stations[hi]
        alpha = (t - t0) / (t1 - t0)
        center = center0 + (center1 - center0) * alpha
        width = width0 + (width1 - width0) * alpha
        ring = []
        for side in range(48):
            phi = side * math.tau / 48
            lateral = math.cos(phi)
            face = math.sin(phi)
            transition = .62 + .05 * lateral
            thin = min(1., max(0., (t - transition) / .042))
            thickness = .010 * (1 - thin) + .0019 * thin
            bend = .019 * (1 - lateral**2) * (1 - t) + .004 * lateral
            vein = .0014 * thin * math.exp(-(math.sin((lateral + (1 - t)**1.5) * 14) / .32)**2)
            if not thin:
                vein = .0017 * math.exp(-((lateral + .56 + .19 * t) / .09)**2)
            contour = bend + face * (thickness + vein)
            ring.append(swivel @ V(center + lateral * width, contour, .016 - t * .475) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def folding_pleonal_apron(g, p):
    """Broad segmented female crab pleon and short triangular telson."""
    g.setup(finish="direct")
    size = p["size"]
    hinge = rot(RIGHT, math.radians(72 * p["open"]))
    # Seam stations progress from the posterior hinge toward the sternum.
    seams = (
        (-.025, .112, .018), (.031, .151, -.004), (.075, .166, -.017),
        (.119, .170, -.023), (.206, .157, -.026), (.302, .075, -.019),
        (.372, .007, -.005),
    )
    for (z0, width0, y0), (z1, width1, y1) in zip(seams, seams[1:]):
        length = z1 - z0
        rings = []
        for t, bulge, depth in ((-.023, .96, .37), (.08, 1.00, .75),
                                  (.28, 1.02, .98), (.63, 1.02, 1),
                                  (.93, 1.00, .81), (1.019, .96, .38)):
            ring = []
            for index in range(28):
                theta = index * math.tau / 28
                lateral = math.cos(theta)
                width = (width0 + (width1 - width0) * t) * bulge
                y = y0 + (y1 - y0) * t - .017 * (1 - lateral**2)
                y += .010 * depth * math.sin(theta)
                z = z0 + length * t + .013 * lateral**2
                ring.append(hinge @ V(width * lateral, y, z) * size)
            rings.append(ring)
        _closed_rings(g, rings)


_PARTS_3 = [
    Part("opposed_terminal_forceps", "manipulation", "Two separately rooted male earwig cerci curve into a bilateral grip.",
         ["earwig", "forceps", "cerci", "abdomen"], {"size": SIZE, "open": (0., 1., .28)},
         opposed_terminal_forceps, orient="native", symmetry="center"),
    Part("overhanging_pronotal_crown", "aesthetics", "A treehopper pronotal crown holds four stalked globes and a free trailing spine.",
         ["treehopper", "pronotum", "crown", "Bocydium"], {"size": SIZE},
         overhanging_pronotal_crown, orient="native", symmetry="center"),
    Part("rigid_eyestalk_antenna_crown", "sensory", "A rigid side stalk on the head, ending in a knob for an eye with a small socket beside it for an antenna.",
         ["diopsid", "stalk-eyed fly", "compound eye", "antenna"], {"size": SIZE},
         rigid_eyestalk_antenna_crown, orient="native", symmetry="pair"),
    Part("stiff_to_membranous_forewing", "locomotion", "A thick bug forewing plate transitions into a thin rounded membrane.",
         ["hemelytron", "stink bug", "corium", "clavus", "wing membrane"], {"size": SIZE, "raise": UNIT},
         stiff_to_membranous_forewing, orient="native", symmetry="pair"),
    Part("folding_pleonal_apron", "aesthetics", "A broad female crab pleon hinges up beneath the sternum.",
         ["crab", "pleon", "apron", "abdomen", "brood shelter"], {"size": SIZE, "open": UNIT},
         folding_pleonal_apron, orient="native", symmetry="center"),
]

_TRAITS_3 = {
    "opposed_terminal_forceps": {"function": "grasp"},
    "overhanging_pronotal_crown": {"function": "display"},
    "rigid_eyestalk_antenna_crown": {"function": "sense"},
    "stiff_to_membranous_forewing": {"function": "fly"},
    "folding_pleonal_apron": {"function": "protect"},
}


# --------------------------------------------------------------------------
# Isolated arthropod anatomy. Native frames use +Y dorsal and +Z anterior
# --------------------------------------------------------------------------

def split_waterline_compound_eye(g, p):
    """Two independent corneae wrap the dorsal and ventral sides of one seat."""
    g.setup(finish="direct")
    size = p["size"]
    # The cuticle is one continuous backing across the interocular bridge.
    rings = []
    for x, width, height, rake in (
        (-.100, .076, .080, -.009), (-.081, .123, .124, -.017),
        (-.039, .151, .148, -.019), (.010, .147, .148, -.016),
        (.049, .117, .121, -.010), (.071, .079, .083, -.006),
        (.079, .025, .034, 0.),
    ):
        ring = []
        for i in range(44):
            angle = math.tau * i / 44
            y = height * math.sin(angle)
            z = width * math.cos(angle) + rake * math.sin(angle)
            ring.append(V(x, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)
    for center, axes, lower in (
        ((.029, .076, .026), (.075, .088, .112), False),
        ((.038, -.078, -.030), (.113, .090, .130), True),
    ):
        cx, cy, cz = center
        wx, hy, dz = axes
        rings = []
        for step in range(1, 22):
            latitude = math.pi * step / 22
            x = cx - wx * .49 * math.cos(latitude)
            radial = math.sin(latitude)
            ring = []
            for index in range(48):
                angle = math.tau * index / 48
                y = cy + (hy + .012 * math.cos(angle)) * radial * math.cos(angle)
                z = cz + dz * radial * math.sin(angle)
                # Raise the corneal crown away from the interruption by the rim.
                crown = max(0, -math.cos(latitude)) ** 2
                x_shell = x + wx * .50 * crown
                y += (-1 if lower else 1) * hy * .35 * crown
                lobe_side = -1 if lower else 1
                y = lobe_side * max(.024 + .012 * max(0., math.sin(angle)), lobe_side * y)
                # The broad dome carries a low-relief faceted corneal surface.
                ripple = .00155 * crown * radial**2 * math.cos(index * math.tau / 3) * math.cos(step * math.tau / 3)
                ring.append(V(x_shell + ripple, y, z) * size)
            rings.append(ring)
        _closed_rings(g, rings)


def vertical_fang_chelicera(g, p):
    """A swollen basal segment surrounds the fold of a separately hinged fang."""
    g.setup(finish="direct")
    size = p["size"]
    rings = []
    for z, yc, breadth, depth, channel in (
        (-.103, .035, .038, .044, 0), (-.081, .033, .065, .070, .012),
        (-.035, .028, .078, .082, .034), (.029, .020, .081, .092, .046),
        (.093, .005, .074, .084, .049), (.146, -.003, .059, .064, .022),
        (.173, -.006, .040, .043, .002), (.184, -.006, .016, .027, 0),
    ):
        ring = []
        for index in range(40):
            angle = math.tau * index / 40
            v = math.sin(angle)
            x = breadth * math.cos(angle)
            y = yc + depth * v + (channel * (-v)**15 if v < 0 else 0.)
            ring.append(V(x, y, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)
    for side in (-1, 1):
        for i, z in enumerate((-.039, -.019, .002, .024, .046, .069, .093)):
            x = side * (.034 + .006 * math.sin(i * .6))
            y = -.047 - .018 * i / 6
            width = .0074 + .0018 * i / 6
            _loft(g, size, ((x, y + .009, z), (x * 1.05, y, z),
                            (x * .89, y - .008, z - .001)),
                  (width, width * .87, .0017), up=RIGHT, sides=11, density=3)
    pivot = V(0, -.048, .149)
    opening = rot(RIGHT, -math.radians(91 * p["open"]))
    _loft(g, size, [pivot + opening @ V(v) for v in (
        (0, .004, .022), (0, -.014, .010), (0, -.030, -.016),
        (0, -.035, -.050), (0, -.025, -.085), (0, -.007, -.125),
        (0, .009, -.154), (0, .019, -.166),
    )], ((.025, .026), (.026, .025), (.025, .023), (.021, .018),
         (.016, .013), (.010, .008), (.0049, .0038), (.0008, .0007)),
          up=RIGHT)


def sliding_sabre_ovipositor(g, p):
    """A narrow incurved blade has visible longitudinal valvulae on both sides."""
    g.setup(finish="direct")
    size = p["size"]
    _station_strip(g, size, (
        (.024, 0, -.006, .032, .041, 0), (-.009, 0, -.002, .046, .054, .002),
        (-.037, 0, 0, .045, .047, .004), (-.086, 0, .003, .026, .036, .009),
        (-.120, 0, .006, .016, .029, .008),
    ), V)
    levels = (
        (.014, .002, .045, .018), (-.040, -.002, .043, .023),
        (-.124, -.014, .035, .018), (-.233, -.012, .028, .015),
        (-.359, .003, .023, .013), (-.461, .022, .018, .010),
        (-.540, .044, .013, .007), (-.585, .061, .008, .004),
        (-.615, .073, .0015, .0016),
    )
    for side in (-1, 1):
        for valve, (vertical, width, outer) in enumerate((
            (.48, .57, .45), (-.48, .50, .34), (0., .43, .75),
        )):
            slip = (valve - 1) * p["slide"] * .023
            _station_strip(g, size, [
                (z + slip, side * depth * outer, y + height * vertical,
                 depth * width, height * (.61 if valve < 2 else .30), side * .001)
                for z, y, height, depth in levels
            ], V, sides=22)


def lateral_abdominal_display_flaps(g, p):
    """Thin bilateral display membranes unfurl from a rounded abdominal plate."""
    g.setup(finish="direct")
    size = p["size"]
    pitch = rot(RIGHT, math.radians(69))
    _station_strip(g, size, (
        (.030, 0, -.007, .026, .018, 0), (.004, 0, .006, .069, .028, .005),
        (-.044, 0, .016, .104, .036, -.005), (-.110, 0, .015, .117, .038, -.005),
        (-.174, 0, .011, .114, .035, -.004), (-.229, 0, .007, .097, .025, -.002),
        (-.266, 0, .003, .048, .015, -.005), (-.276, 0, .002, .012, .008, -.001),
    ), lambda v: pitch @ v)
    fold = rot(V(0, 0, 1), -math.radians(154 * (1 - p["spread"])))
    for side in (-1, 1):
        root_x = .101
        rings = []
        for x, y, z, chord, thick, curl in (
            (.077, -.006, -.132, .084, .010, -.005),
            (.106, .013, -.130, .109, .010, -.009),
            (.140, .006, -.143, .114, .008, -.008),
            (.171, .001, -.150, .103, .006, -.009),
            (.198, -.005, -.154, .083, .005, -.010),
            (.217, -.012, -.158, .060, .004, -.008),
            (.229, -.015, -.161, .036, .003, -.003),
            (.234, -.016, -.162, .014, .002, -.001),
            (.235, -.016, -.163, .004, .0012, 0),
        ):
            ring = []
            for i in range(32):
                phase = math.tau * i / 32
                point = V(x - root_x, y + thick * math.sin(phase) + curl * math.cos(phase)**2,
                          z + chord * math.cos(phase))
                point = fold @ point + V(root_x, 0, 0)
                ring.append((pitch @ V(side * point.x, point.y, point.z)) * size)
            rings.append(ring)
        _closed_rings(g, rings)


def _aperture_plate(g, size, rim, side, angle):
    center = V(sum(x for x, _, _ in rim) / len(rim),
               sum(y for _, y, _ in rim) / len(rim),
               sum(z for _, _, z in rim) / len(rim))
    hinge = V(max(x for x, _, _ in rim), -.018, 0)
    tilt = rot(V(0, 0, 1), -angle)
    rings = []
    for fraction, crown in ((.10, -.018), (.73, -.015), (.98, -.007), (1., 0),
                            (.94, .009), (.74, .018), (.45, .025), (.10, .029)):
        ring = []
        for coordinate in rim:
            point = center.lerp(V(coordinate), fraction) + V(0, crown, 0)
            point = hinge + tilt @ (point - hinge)
            ring.append(V(side * point.x, point.y, point.z) * size)
        rings.append(ring)
    _closed_rings(g, rings)


def paired_shell_aperture_valves(g, p):
    """Each side of the lid has a large rostral scutum and a hooked tergum."""
    g.setup(finish="direct")
    size = p["size"]
    for side in (-1, 1):
        _loft(g, size, [(side * x, y, z) for x, y, z in (
            (.025, -.034, -.178), (.081, -.036, -.140), (.111, -.038, -.075),
            (.125, -.039, 0), (.111, -.037, .083), (.069, -.034, .153), (.024, -.034, .202),
        )], ((.010, .013), (.016, .018), (.019, .020), (.020, .021),
              (.019, .020), (.016, .018), (.009, .012)), up=UP)
        angle = math.radians(56 * p["open"])
        _aperture_plate(g, size, (
            (.005, .019, .193), (.043, .008, .161), (.083, -.001, .117),
            (.109, -.004, .065), (.124, -.004, .025), (.116, -.004, -.018),
            (.084, .008, -.029), (.061, .011, -.045), (.036, .021, -.030),
            (.005, .027, -.026), (.004, .030, .061), (.004, .029, .136),
        ), side, angle)
        _aperture_plate(g, size, (
            (.005, .027, -.034), (.038, .022, -.038), (.059, .010, -.053),
            (.087, .008, -.038), (.113, -.004, -.026), (.109, -.007, -.063),
            (.090, -.009, -.104), (.067, -.013, -.119), (.055, -.010, -.155),
            (.026, .002, -.181), (.006, .010, -.171), (.005, .018, -.105),
        ), side, angle)


def multicirral_filter_fan(g, p):
    """Six opposing pairs of biramous thoracic limbs form a coarse setose cup."""
    g.setup(finish="direct")
    size, extension = p["size"], p["extend"]
    _loft(g, size, ((0, -.057, -.119), (0, -.024, -.106), (0, -.007, -.038),
                    (0, -.005, .039), (0, -.013, .092)),
          ((.026, .019), (.041, .030), (.049, .034), (.045, .029), (.025, .018)))
    for side in (-1, 1):
        for pair in range(6):
            z = .077 - .032 * pair
            reach = (.091, .117, .163, .267, .311, .345)[pair]
            width = (.022, .022, .018, .015, .014, .012)[pair]
            base = V(side * (.027 + .0022 * pair), -.008, z)
            spread = .28 + .72 * extension
            fork = base + V(side * reach * .18 * spread, reach * .38 * spread, -.010)
            _loft(g, size, [base, base.lerp(fork, .42), fork],
                  (width * .70, width * .82, width * .59), up=RIGHT, sides=14, density=3)
            for branch in (-1, 1):
                def point(t):
                    bend = math.sin(t * math.pi * .63)
                    return fork + V(side * reach * spread * (.30 * bend - .12 * t**3),
                                    reach * (.60 * spread * bend - .12 * t**3),
                                    reach * (.48 * t**2 + branch * .115 * t))
                stations = [point(i / 8) for i in range(9)]
                _loft(g, size, stations, [width * (.57 - .50 * i / 8) for i in range(9)],
                      up=RIGHT, sides=10, density=2)
                for i in range(1, 8):
                    t = i / 8
                    root = point(t)
                    arc = reach * (.21 - .12 * t) * spread
                    _loft(g, size, (root, root + V(-side * arc * .47, .007, arc * .32),
                                    root + V(-side * arc, .005, arc * .83)),
                          (width * .13, width * .081, .00045), up=UP, sides=6, density=1)


def nested_antennal_shovels(g, p):
    """The fourth antennal article seats under a wide free distal plate."""
    g.setup(finish="direct")
    size = p["size"]
    steer = rot(UP, math.radians(p["yaw"]))
    _loft(g, size, [steer @ V(v) for v in (
        (-.010, -.022, -.043), (0, -.015, -.012), (.005, -.005, .024), (.008, 0., .062),
    )], ((.026, .020), (.049, .032), (.055, .031), (.056, .022)))
    for stations in (
        ((.034, .005, -.005, .046, .028, -.012), (.069, .005, .003, .078, .037, -.008),
         (.125, .011, .010, .089, .037, -.016), (.171, .020, .019, .083, .030, -.028),
         (.197, .025, .018, .067, .023, -.031), (.216, .024, .012, .032, .013, -.024)),
        ((.155, .019, .036, .038, .016, -.005), (.183, .020, .044, .060, .025, -.008),
         (.221, .023, .047, .075, .022, -.010), (.258, .018, .041, .083, .017, -.013),
         (.285, .016, .034, .071, .012, -.018), (.300, .008, .032, .047, .008, -.012),
         (.306, -.004, .031, .017, .004, -.003)),
    ):
        _station_strip(g, size, stations, lambda v: steer @ v)
    # The lateral hook belongs to the proximal plate and rises above its edge.
    _loft(g, size, [steer @ V(v) for v in (
        (.078, .010, .098), (.101, .012, .115), (.114, .021, .143),
        (.112, .040, .163), (.100, .054, .174),
    )], ((.028, .018), (.025, .018), (.016, .013), (.009, .009), (.0017, .002)),
          up=UP, sides=17)


_PARTS_4 = [
    Part("split_waterline_compound_eye", "sensory", "A shared head seat separates exposed dorsal and ventral corneae.",
         ["whirligig beetle", "compound eye", "interocular bridge"], {"size": SIZE},
         split_waterline_compound_eye, orient="native", symmetry="pair"),
    Part("vertical_fang_chelicera", "feeding", "A sagittal fang tucks into the groove of a heavy basal chelicera.",
         ["tarantula", "chelicera", "fang", "groove"], {"size": SIZE, "open": (0., 1., .48)},
         vertical_fang_chelicera, orient="native", symmetry="pair"),
    Part("sliding_sabre_ovipositor", "manipulation", "Longitudinal valvulae pack into a narrow curved blade.",
         ["katydid", "ovipositor", "valvulae", "sabre"], {"size": SIZE, "slide": (0., 1., 0.)},
         sliding_sabre_ovipositor, orient="native", symmetry="centre"),
    Part("lateral_abdominal_display_flaps", "aesthetics", "Paired thin flaps wrap a raised abdominal display plate.",
         ["peacock spider", "courtship", "abdominal flaps", "opisthosomal fan"],
         {"size": SIZE, "spread": (0., 1., 1.)}, lateral_abdominal_display_flaps,
         orient="native", symmetry="centre"),
    Part("paired_shell_aperture_valves", "aesthetics", "Two scuta and two terga close along a shared opercular seam.",
         ["barnacle", "operculum", "scutum", "tergum"], {"size": SIZE, "open": (0., 1., .06)},
         paired_shell_aperture_valves, orient="native", symmetry="centre"),
    Part("multicirral_filter_fan", "feeding", "Six mirrored pairs of biramous cirri form a cupped setal fan.",
         ["barnacle", "cirri", "filter feeding", "setae"], {"size": SIZE, "extend": (0., 1., .94)},
         multicirral_filter_fan, orient="native", symmetry="centre"),
    Part("nested_antennal_shovels", "sensory", "Overlapping, flattened antenna articles form one broad shovel.",
         ["slipper lobster", "scyllarid", "antenna", "shovel"], {"size": SIZE, "yaw": (-27., 27., 0.)},
         nested_antennal_shovels, orient="native", symmetry="pair"),
]


# --------------------------------------------------------------------------
# External arthropod parts with +Y dorsal and +Z anterior
# --------------------------------------------------------------------------

def paired_labellar_sponge(g, p):
    """Housefly distal haustellum and two grooved labellar lobes."""
    g.setup(finish="direct")
    size = p["size"]
    _loft(g, size, (
        (0, .018, -.014), (0, 0, -.007), (0, -.030, .004),
        (0, -.061, .013), (0, -.082, .018),
    ), ((.023, .020), (.029, .022), (.023, .019), (.016, .013), (.018, .016)),
          up=RIGHT)
    tilt = rot(BACK, -math.radians(61 * (1 - p["spread"])))
    seat = V(.008, -.079, .017)
    # Sample uniformly across the contact face. Equal angular spacing
    # undersamples its broad middle and turns parallel grooves into moiré.
    dorsal = [a * math.pi / 20 for a in range(20)]
    ventral = [math.tau - math.acos(-1 + 2 * a / 150) for a in range(150)]
    for side in (-1, 1):
        rings = []
        for j in range(26):
            t = j / 25
            width = .013 + .057 * math.sin(math.pi * (.90 * t + .06))**.74
            height = .004 + .015 * math.sin(math.pi * (.94 * t + .03))**.76
            z_center = -.020 * t + .012 * math.sin(math.pi * t)
            ring = []
            for phi in dorsal + ventral:
                surface = math.sin(phi)
                z = z_center + width * math.cos(phi)
                # Grooves following the mouthward arc of the ventral contact face.
                rib_wave = math.sin((z - .016 * t**1.3) * 427)
                groove = max(0., -surface)**1.7 * .0033 * math.exp(-(rib_wave / .64)**2)
                y = height * surface + groove - .003 * t
                pos = seat + tilt @ V(.004 + .092 * t, y, z)
                ring.append(V(side * pos.x, pos.y, pos.z) * size)
            rings.append(ring)
        _closed_rings(g, rings)


def eversible_forked_osmeterium(g, p):
    """Black-swallowtail eversible fork with a common slit and curved tips."""
    g.setup(finish="direct")
    size, deploy = p["size"], p["deploy"]
    length = .063 + .937 * deploy
    spread = .30 + .70 * deploy
    junction = V(0, -.008 + .064 * deploy, .008 * deploy)
    _loft(g, size, ((0, -.019, -.003), (0, -.014, -.002),
                    junction * .65 + V(0, -.009, 0), junction),
          ((.017, .009), (.020, .012), (.017, .012), (.013, .010)), up=RIGHT)
    for side in (-1, 1):
        _loft(g, size, [junction + V(side * x * spread, y * length, z * length) for x, y, z in (
            (.005, -.003, .002), (.023, .025, .003), (.051, .059, .006),
            (.068, .102, .014), (.068, .142, .029), (.052, .170, .040),
            (.046, .173, .042),
        )], (.0118, .0126, .011, .009, .0065, .004, .0018), up=RIGHT,
              sides=20, density=5)


def clustered_articulated_spinnerets(g, p):
    """Three bilateral spinneret pairs clustered on the abdominal underside."""
    g.setup(finish="direct")
    size = p["size"]
    for side in (-1, 1):
        # Lateral front and rear pairs are broad. The medial pair is smaller
        # and nestles between the lateral bases rather than in a straight row.
        for root, reach, radius, bias in (
            ((.051, 0, .028), .083, .025, -.61),
            ((.023, -.004, -.008), .055, .013, .08),
            ((.060, .006, -.056), .088, .027, .50),
        ):
            x, y, z = root
            hinge = V(side * x, y, z)
            turn = rot(RIGHT, bias + .42 * (p["gather"] - .5))

            def place(v):
                a, b, c = v
                return hinge + turn @ V(side * a, reach * b, reach * c)

            _loft(g, size, [place(v) for v in (
                (0, .20, .06), (.004, .026, .00), (.008, -.18, -.053),
                (.010, -.42, -.110), (.008, -.54, -.192),
            )], ((radius * .69, radius * .57), (radius, radius * .88),
                 (radius * .92, radius * .78), (radius * .80, radius * .74),
                 (radius * .62, radius * .61)), up=RIGHT, sides=20)
            _loft(g, size, [place(v) for v in (
                (.008, -.48, -.173), (.007, -.65, -.225), (.003, -.85, -.288),
                (-.003, -.98, -.327), (-.005, -1.021, -.339),
            )], ((radius * .59, radius * .57), (radius * .73, radius * .68),
                 (radius * .69, radius * .64), (radius * .48, radius * .45),
                 (radius * .22, radius * .20)), up=RIGHT, sides=20)


def hinged_book_gill_stack(g, p):
    """Left branchial appendage with an exopod, endopod and layered hemibranch."""
    g.setup(finish="direct")
    size = p["size"]
    hinge = rot(RIGHT, math.radians(39 * p["stroke"]))

    def place(pos):
        return hinge @ V(pos)

    _loft(g, size, [place(v) for v in (
        (.008, 0, .020), (.050, 0, -.012), (.083, -.005, -.054),
        (.134, -.015, -.106), (.169, -.022, -.151), (.184, -.027, -.173),
        (.190, -.030, -.180),
    )], ((.024, .013), (.050, .017), (.088, .018), (.100, .016),
         (.078, .013), (.049, .009), (.015, .005)), up=RIGHT)
    _loft(g, size, [place(v) for v in (
        (.012, .002, .012), (.016, -.007, -.038), (.021, -.016, -.089),
        (.032, -.024, -.138), (.065, -.028, -.174),
    )], ((.022, .011), (.025, .012), (.028, .010), (.024, .009), (.009, .004)),
          up=RIGHT, sides=20)

    for index in range(21):
        t = index / 20
        root = V(.044 + .104 * t, .008 + .005 * t, -.042 - .064 * t)
        scale = .51 + .49 * math.sin(math.pi * (.66 * t + .28))
        # Each free page originates on the plate and bows dorsoposteriorly.
        # Adjacent pages are vertically stepped so that their faces stay separate.
        rings = []
        for z, span, lift, depth, offset in (
            (.004, .013, 0, .0016, .002), (-.015, .044, .009, .0019, .002),
            (-.040, .063, .025, .0019, .005), (-.072, .071, .039, .0017, .010),
            (-.100, .056, .051, .0016, .013), (-.121, .038, .056, .0014, .016),
            (-.131, .017, .060, .0011, .018), (-.134, .004, .061, .0008, .018),
        ):
            rings.append([place(root + V((offset + span * math.cos(a * math.tau / 18)) * scale,
                                         lift + depth * math.sin(a * math.tau / 18) + t * .067,
                                         z * scale)) * size for a in range(18)])
        _closed_rings(g, rings)
        # Narrow elevated web connects the page root to its operculate carrier.
        _loft(g, size, [place(root + v) for v in
                        (V(0, -.015, 0), V(0, t * .033, -.002), V(0, t * .067, 0))],
              (.0052, .0045, .0031), up=RIGHT, sides=10, density=2)


_PARTS_5 = [
    Part("paired_labellar_sponge", "feeding", "Two soft labellar lobes unfold to expose grooved ventral faces.",
         ["housefly", "labella", "sponge", "pseudotracheae"], {"size": SIZE, "spread": (0., 1., .9)},
         paired_labellar_sponge, orient="native", symmetry="center"),
    Part("eversible_forked_osmeterium", "aesthetics", "A soft fork deploys above the larval prothorax.",
         ["swallowtail", "osmeterium", "eversible organ", "caterpillar"], {"size": SIZE, "deploy": (0., 1., .88)},
         eversible_forked_osmeterium, orient="native", symmetry="center"),
    Part("clustered_articulated_spinnerets", "manipulation", "Three paired spinnerets articulate around the abdominal tip.",
         ["orb-weaver", "spider", "spinneret", "silk"], {"size": SIZE, "gather": (0., 1., .5)},
         clustered_articulated_spinnerets, orient="native", symmetry="center"),
    Part("hinged_book_gill_stack", "locomotion", "A broad horseshoe-crab branchial appendage hinges with a dorsal stack of thin pages.",
         ["horseshoe crab", "book gill", "lamella", "branchial appendage"], {"size": SIZE, "stroke": (0., 1., .18)},
         hinged_book_gill_stack, orient="native", symmetry="pair"),
]

_TRAITS_5 = {
    "paired_labellar_sponge": {"function": "feed"},
    "eversible_forked_osmeterium": {"function": "display"},
    "clustered_articulated_spinnerets": {"function": "silk"},
    "hinged_book_gill_stack": {"function": "breathe"},
}


# --------------------------------------------------------------------------
# External arthropod parts with +Y dorsal, +Z anterior and local pose shapers
# --------------------------------------------------------------------------

def radially_folding_hindwing(g, p):
    """Earwig fan with a central rib hub and transverse ring fold."""
    g.setup(finish="direct")
    size, fold = p["size"], p["fold"]
    hub = V(.046, .002, -.120)
    _loft(g, size, ((0, 0, .018), (.011, .001, -.031), (.023, .002, -.087), hub),
          ((.017, .010), (.041, .0075), (.062, .0058), (.055, .0048)),
          up=UP, sides=20)
    ribs = 17
    layers = 9

    def fan_point(t, u):
        angle = math.radians(-91 + 179 * t)
        angle *= 1 - .95 * fold
        ray = V(math.sin(angle), 0, -math.cos(angle))
        rib = t * (ribs - 1)
        radial_corrugation = math.cos(rib * math.pi)
        length = .223 + .097 * math.sin(math.pi * t)**.82 + .027 * t
        length *= 1 - .024 * (1 - math.cos(rib * math.tau))
        crease = .51 + .075 * math.sin(math.pi * t) + .035 * radial_corrugation
        reach = (.013 + min(u, crease) * length) * (1 - .23 * fold)
        turned = max(0., u - crease) * length
        flip = math.radians(160 * fold) * (.87 + .13 * radial_corrugation)
        y = .014 * math.sin(math.pi * u) + .009 * u**2
        y += .016 * fold * radial_corrugation * math.sin(math.pi * u * .88)
        z_shift = (t - .5) * .048 * fold
        return hub + ray * (reach + turned * math.cos(flip)) + V(0, y + turned * math.sin(flip), z_shift)

    rings = []
    for i in range(81):
        t = i / 80
        points = [fan_point(t, j / (layers - 1)) for j in range(layers)]
        rings.append([(point + UP * .00125) * size for point in points]
                     + [(point - UP * .00125) * size for point in reversed(points)])
    _closed_rings(g, rings)
    for i in range(ribs):
        t = i / (ribs - 1)
        edge = [fan_point(t, u) + UP * .00065 for u in (.08, .23, .39, .57, .74, .89, .99)]
        _loft(g, size, edge, (.0035, .0031, .0027, .0030, .0024, .0016, .00045),
              up=RIGHT, sides=10, density=3)
    ring_line = []
    for index in range(25):
        t = index / 24
        around = .51 + .075 * math.sin(math.pi * t) + .035 * math.cos(t * (ribs - 1) * math.pi)
        ring_line.append(fan_point(t, around) + UP * .0011)
    _loft(g, size, ring_line, [.0020] * len(ring_line), up=UP, sides=10, density=2)


def tibial_basket_pollen_press(g, p):
    """Worker honeybee tibial basin, rim setae and opposing basitarsal press."""
    g.setup(finish="direct")
    size = p["size"]
    rim = (
        (.015, .013, .011), (-.008, .018, .010), (-.045, .028, .014),
        (-.099, .041, .017), (-.157, .053, .020), (-.205, .061, .023),
        (-.231, .051, .020), (-.245, .028, .014), (-.252, .011, .009),
    )
    rings = []
    for z, wide, deep in rim:
        cross = []
        for index in range(32):
            a = index * math.tau / 32
            lateral, side = math.cos(a), math.sin(a)
            basin = .64 * side**5 * (min(wide, .047) / .047)**2 if side > 0 else 0.
            chamfer = -.009 * (z / .252)**2 * lateral
            cross.append(V(lateral * wide, deep * (side - basin), z + chamfer) * size)
        rings.append(cross)
    _closed_rings(g, rings)
    for side in (-1, 1):
        for j in range(15):
            t = j / 14
            x = side * (.021 + .037 * t)
            z = -.041 - .172 * t
            height = .014 + .012 * t
            _loft(g, size, ((x * .90, .005, z), (x + side * .005, height * .62, z - .009),
                            (x + side * .012, height, z - .019),
                            (x + side * .010, height * 1.09, z - .027)),
                  (.0022, .0017, .0011, .00033), up=RIGHT, sides=8, density=3)

    pivot = V(0, -.002, -.246)
    turn = rot(RIGHT, math.radians(14 + 68 * p["press"]))

    def basal(v):
        return pivot + turn @ V(v)

    _loft(g, size, [basal(v) for v in (
        (0, 0, .010), (0, .001, -.007), (-.002, .001, -.027),
        (-.004, .002, -.058), (-.004, .002, -.093), (.002, .002, -.116),
    )], ((.016, .014), (.036, .015), (.042, .017), (.039, .014),
         (.027, .010), (.015, .007)), up=RIGHT)
    _loft(g, size, [basal(v) for v in (
        (-.024, .003, -.025), (-.031, .013, -.012), (-.030, .019, .009),
        (-.025, .017, .021), (-.021, .013, .023),
    )], ((.017, .009), (.015, .008), (.013, .006), (.007, .005), (.003, .002)),
          up=RIGHT, sides=18)


def latched_ventral_springfork(g, p):
    """Springtail manubrium, paired dens and distal mucrones with coarse latch."""
    g.setup(finish="direct")
    size = p["size"]
    kick = rot(RIGHT, math.radians(7 + 139 * p["release"]))

    def moving(v):
        return kick @ V(v)

    _loft(g, size, [moving(v) for v in (
        (0, .013, -.019), (0, -.007, .011), (0, -.020, .047),
        (0, -.027, .084), (0, -.025, .107),
    )], ((.029, .016), (.038, .019), (.041, .019), (.044, .015), (.035, .013)),
          up=RIGHT)
    for side in (-1, 1):
        _loft(g, size, [moving((side * x, y, z)) for x, y, z in (
            (.027, -.024, .089), (.034, -.025, .111), (.042, -.027, .142),
            (.050, -.027, .190), (.056, -.024, .229), (.058, -.021, .252),
        )], ((.024, .016), (.025, .014), (.023, .013), (.017, .010),
             (.010, .007), (.007, .005)), up=RIGHT)
        _loft(g, size, [moving((side * x, y, z)) for x, y, z in (
            (.057, -.021, .244), (.061, -.017, .263), (.064, -.004, .282),
            (.064, .006, .298), (.063, .009, .300),
        )], ((.009, .007), (.009, .006), (.007, .004), (.0024, .003), (.0007, .0007)),
              up=RIGHT, sides=16)
        # Low medial locking shoulders on the proximal dens.
        _loft(g, size, [moving((side * x, y, z)) for x, y, z in (
            (.028, -.025, .106), (.020, -.016, .113), (.017, -.010, .124),
        )], ((.013, .009), (.011, .009), (.006, .004)), up=RIGHT, sides=14)
    # The catch is part of the host-side demonstrator and remains stationary.
    _loft(g, size, ((0, .018, .112), (0, .006, .113), (0, -.012, .119),
                    (0, -.022, .125)), ((.022, .012), (.022, .013), (.018, .011), (.011, .007)),
          up=RIGHT)
    for side in (-1, 1):
        _loft(g, size, ((side * .013, -.011, .121), (side * .017, -.022, .125),
                        (side * .022, -.030, .131), (side * .024, -.034, .128)),
              (.008, .006, .004, .0015), up=RIGHT, sides=12)


def folding_rostral_sheath(g, p):
    """Four external stink-bug labial articles with a continuous face groove."""
    g.setup(finish="direct")
    size, bend = p["size"], p["bend"]
    start = V(0, .004, .013)
    for index, (length, width, depth, resting, feeding) in enumerate((
        (.099, .028, .021, -9., -42.), (.093, .022, .018, -9., -121.),
        (.126, .018, .014, 2., -76.), (.106, .013, .010, 1., -68.),
    )):
        basis = rot(RIGHT, math.radians(resting + (feeding - resting) * bend))
        rings = []
        for station, scale in ((-.027, .72), (.08, .95), (.26, 1.), (.52, .95),
                               (.78, .93), (.93, .74), (1.027, .66 if index < 3 else .48)):
            ring = []
            for a in range(28):
                phi = a * math.tau / 28
                lateral, face = math.cos(phi), math.sin(phi)
                depression = math.exp(-(lateral / .21)**2) * .47 * max(0., face)**2
                v = V(width * scale * lateral, depth * scale * (face - depression),
                      -length * station)
                ring.append((start + basis @ v) * size)
            rings.append(ring)
        _closed_rings(g, rings)
        start += basis @ V(0, 0, -length)


_PARTS_6 = [
    Part("radially_folding_hindwing", "locomotion", "An earwig hindwing fan folds across its radial ribs and a transverse crease.",
         ["earwig", "wing", "radial", "crease"], {"size": SIZE, "fold": (0., .93, 0.)},
         radially_folding_hindwing, orient="native", symmetry="pair"),
    Part("tibial_basket_pollen_press", "manipulation", "A worker bee pollen basket meets a hinged basitarsal press.",
         ["bee", "corbicula", "pollen basket", "basitarsus"], {"size": SIZE, "press": (0., 1., .28)},
         tibial_basket_pollen_press, orient="native", symmetry="pair"),
    Part("latched_ventral_springfork", "locomotion", "A paired abdominal springfork swings from a fixed underside catch.",
         ["springtail", "furcula", "retinaculum", "jump"], {"size": SIZE, "release": (0., 1., .0)},
         latched_ventral_springfork, orient="native", symmetry="center"),
    Part("folding_rostral_sheath", "feeding", "A groove follows four folding external labial articles.",
         ["stink bug", "labium", "rostrum", "sheath"], {"size": SIZE, "bend": UNIT},
         folding_rostral_sheath, orient="native", symmetry="center"),
]

_TRAITS_6 = {
    "radially_folding_hindwing": {"function": "fly"},
    "tibial_basket_pollen_press": {"function": "carry"},
    "latched_ventral_springfork": {"function": "jump"},
    "folding_rostral_sheath": {"function": "feed"},
}


# --------------------------------------------------------------------------
# External arthropod parts with +Y dorsal and +Z anterior
# --------------------------------------------------------------------------

def suction_disc_tarsal_palette(g, p):
    """Three expanded protarsal articles and a field of stalked, recessed discs."""
    g.setup(finish="direct")
    size = p["size"]
    lean = rot(RIGHT, math.radians(p["tilt"]))
    _loft(g, size, [lean @ V(v) for v in (
        (0, .006, .021), (0, .002, .003), (.002, -.001, -.037),
        (.003, -.003, -.067),
    )], ((.025, .018), (.032, .019), (.034, .017), (.027, .014)), up=UP)
    for index, (center, breadth, reach) in enumerate((
        (-.054, .080, .051), (-.127, .088, .042), (-.192, .066, .037),
    )):
        rings = []
        for s, width, thickness in ((-.95, .52, .60), (-.74, .83, .88),
                                    (-.36, .98, 1), (.31, 1, .92), (.72, .82, .70), (.99, .56, .45)):
            z = center + reach * s
            rings.append([lean @ V(breadth * width * math.cos(a * math.tau / 28),
                                    -.006 + .017 * thickness * math.sin(a * math.tau / 28) - .006 * index,
                                    z) * size for a in range(28)])
        _closed_rings(g, rings)

    def cup(x, z, radius, y):
        """Recessed face drawn by the last inward and returning rings."""
        rings = []
        for h, width in ((0, .18), (.38, .19), (.63, .51), (.86, .86), (1.03, 1),
                         (.99, .84), (.79, .64), (.66, .39), (.63, .12)):
            ring = []
            for a in range(12):
                angle = a * math.tau / 12
                ring.append(lean @ V(x + radius * width * math.cos(angle),
                                      y - .91 * radius * h,
                                      z + radius * width * math.sin(angle)) * size)
            rings.append(ring)
        _closed_rings(g, rings)

    cup(-.027, -.046, .038, -.017)
    cup(.032, -.088, .033, -.019)
    for row, (z, count, span, y) in enumerate((
        (-.048, 2, .021, -.019), (-.073, 3, .036, -.019), (-.111, 3, .066, -.020),
        (-.134, 5, .132, -.023), (-.153, 6, .132, -.024), (-.172, 6, .117, -.027),
        (-.192, 5, .100, -.027), (-.213, 4, .084, -.028), (-.229, 2, .033, -.026),
    )):
        for i in range(count):
            x = span * (i / (count - 1) - .5)
            # The first few small cups flank the two major ones.
            x += (.037, -.038, -.026)[row] if row < 3 else 0.
            cup(x, z - .0021 * (i % 2), (.0078 + .0011 * math.sin(row + i)), y)
    _loft(g, size, [lean @ V(v) for v in (
        (0, -.015, -.219), (0, -.013, -.245), (0, -.011, -.268),
        (0, -.012, -.286), (0, -.016, -.306),
    )], ((.019, .009), (.015, .008), (.013, .007), (.010, .006), (.006, .004)),
          up=UP, sides=19)


def petalled_pusher_foot(g, p):
    """Four supporting processes surrounding a long Limulus pretarsus."""
    g.setup(finish="direct")
    size, spread = p["size"], p["splay"]
    _loft(g, size, ((0, .012, .020), (0, .005, 0), (0, -.005, -.036),
                    (0, -.010, -.084), (0, -.009, -.116)),
          ((.024, .020), (.031, .024), (.032, .024), (.030, .025), (.026, .021)),
          up=UP)
    _loft(g, size, (
        (0, -.011, -.104), (0, -.015, -.135), (0, -.020, -.168),
        (0, -.024, -.207), (.002, -.029, -.245), (.003, -.032, -.259),
    ), ((.018, .016), (.017, .015), (.015, .013), (.012, .010),
        (.008, .007), (.005, .005)), up=UP)
    claw = rot(RIGHT, math.radians(23 * p["tip"]))
    tip = V(.003, -.030, -.249)
    _loft(g, size, [tip + claw @ V(v) for v in (
        (0, 0, .006), (0, -.001, -.010), (0, -.009, -.026),
        (0, -.018, -.034), (0, -.023, -.033),
    )], ((.0065, .006), (.006, .005), (.0045, .0035), (.0025, .002),
          (.00065, .00085)), up=RIGHT, sides=14)

    for index, lateral in enumerate((38, 119, 210, 295)):
        radial = rot(V(0, 0, 1), math.radians(lateral))
        base = V(0, -.01, -.105) + radial @ V(.024, 0, 0)
        joint = radial @ rot(UP, math.radians(-42 * spread))
        reach = (.153, .166, .147, .135)[index]
        _loft(g, size, [base + joint @ V(v) for v in (
            (-.005, 0, .011), (.004, 0, -.006), (.012, 0, -.032),
            (.021, -.002, -.066), (.023, -.004, -.105), (.018, -.006, -reach + .019),
            (.012, -.006, -reach),
        )], ((.012, .009), (.015, .011), (.023, .010), (.029, .008),
             (.028, .007), (.020, .005), (.0055, .003)), up=radial @ RIGHT, sides=20)


def antenniform_feeling_leg(g, p):
    """A proximal walking-leg linkage transitions into a long flexible distal chain."""
    g.setup(finish="direct")
    size, sweep = p["size"], p["sweep"]
    yaw = rot(UP, math.radians(-25 + 55 * sweep))
    _loft(g, size, [yaw @ V(v) for v in (
        (-.017, .006, -.005), (-.001, .006, -.002), (.029, .006, .003),
        (.049, .005, .012), (.067, .006, .021),
    )], ((.019, .018), (.022, .019), (.024, .020),
         (.019, .016), (.018, .014)), up=UP)
    for start, finish, radius in (
        ((.058, .005, .016), (.084, .003, .039), .016),
        ((.079, .003, .034), (.294, -.013, .100), .012),
        ((.289, -.013, .098), (.320, -.012, .122), .0093),
        ((.313, -.012, .119), (.527, -.014, .203), .0074),
        ((.520, -.014, .199), (.576, -.013, .259), .0059),
    ):
        a, b = V(start), V(finish)
        _loft(g, size, [yaw @ a, yaw @ a.lerp(b, .15), yaw @ a.lerp(b, .85), yaw @ b],
              (radius * .77, radius, radius * .94, radius * .68), up=UP, sides=18)
    # Coarse tarsal articles follow a flexible, unbroken sensory chain.
    root = V(.573, -.013, .255)
    for index in range(27):
        t = index / 26
        extent = .034 - .015 * t
        angle = math.radians(41 + 36 * t - 46 * sweep * t + 14 * math.sin(math.pi * t))
        axis = V(math.cos(angle), -.038 + .09 * t, math.sin(angle))
        end = root + axis * extent
        radius = .0048 - .0036 * t
        _loft(g, size, [yaw @ (root - axis * .00055), yaw @ root.lerp(end, .13),
                        yaw @ root.lerp(end, .84), yaw @ end],
              (radius * .80, radius, radius * .92, radius * .60), up=UP,
              sides=12, density=3)
        root = end


def eversible_ventral_tube_pair(g, p):
    """Sminthurid collophore with two long recurving eversible vesicles."""
    g.setup(finish="direct")
    size, reach = p["size"], p["reach"]
    rings = []
    # Passage is modeled externally as a cylindrical rim and recessed base.
    for y, x, z in (
        (.027, .033, .025), (.001, .040, .028), (-.048, .036, .024),
        (-.088, .031, .022), (-.108, .028, .022), (-.119, .026, .021),
        (-.118, .019, .015), (-.108, .016, .011), (-.091, .013, .010),
    ):
        rings.append([V(x * math.cos(a * math.tau / 24), y,
                        .014 * (1 - y / .027) / 5 + z * math.sin(a * math.tau / 24)) * size
                      for a in range(24)])
    _closed_rings(g, rings)
    center = V(0, -.088, .015)
    extend = .066 + .934 * reach
    for side in (-1, 1):
        stations = (
            (.010, 0, 0), (.018, -.028, .001), (.043, -.045, .003),
            (.091, -.056, .009), (.151, -.060, .016), (.208, -.069, .027),
            (.246, -.089, .035), (.253, -.121, .045), (.236, -.149, .054),
            (.213, -.151, .057),
        )
        _loft(g, size, [center + V(side * x * extend, y * extend, z * extend)
                         for x, y, z in stations],
              tuple(radius * (.44 + .56 * reach) for radius in
                    (.013, .015, .014, .011, .010, .011, .014, .016, .017, .012)),
              up=UP, sides=20)


_PARTS_7 = [
    Part("suction_disc_tarsal_palette", "manipulation", "A beetle protarsal palette carries two large discs and staggered smaller cups.",
         ["diving beetle", "palette", "suction", "tarsus"], {"size": SIZE, "tilt": (-25., 25., 0.)},
         suction_disc_tarsal_palette, orient="native", symmetry="pair"),
    Part("petalled_pusher_foot", "locomotion", "Four deployable processes frame the tip of a horseshoe crab pushing leg.",
         ["horseshoe crab", "pusher", "pretarsus", "flaps"], {"size": SIZE, "splay": (0., 1., .4), "tip": UNIT},
         petalled_pusher_foot, orient="native", symmetry="pair"),
    Part("antenniform_feeling_leg", "sensory", "A short leg linkage carries a long, finely jointed tactile reach.",
         ["whip spider", "tactile leg", "antenniform", "tarsus"], {"size": SIZE, "sweep": (0., 1., .4)},
         antenniform_feeling_leg, orient="native", symmetry="pair"),
    Part("eversible_ventral_tube_pair", "manipulation", "Two recurved soft vesicles deploy from one ventral tube.",
         ["springtail", "collophore", "ventral tube", "vesicles"], {"size": SIZE, "reach": (0., 1., .85)},
         eversible_ventral_tube_pair, orient="native", symmetry="center"),
]

_TRAITS_7 = {
    "suction_disc_tarsal_palette": {"function": "grasp"},
    "petalled_pusher_foot": {"function": "support"},
    "antenniform_feeling_leg": {"function": "sense"},
    "eversible_ventral_tube_pair": {"function": "adhere"},
}


# --------------------------------------------------------------------------
# External arthropod parts with +Y dorsal and +Z anterior
# --------------------------------------------------------------------------

def overlapping_acoustic_tegmina(g, p):
    """Paired cricket tegmina with local file, plectrum, harp and mirror."""
    g.setup(finish="direct")
    size, sweep = p["size"], p["sweep"]
    for side in (-1, 1):
        offset = V(side * .071, .014 if side == 1 else -.009, 0)
        swing = rot(UP, math.radians(-side * 27 * sweep))
        pitch = rot(RIGHT, math.radians(22 * p["raise"]))

        def place(x, y, z):
            return offset + pitch @ (swing @ V(side * x, y, z))

        rings = []
        for z, xc, width, camber, depth in (
            (.018, -.006, .027, .003, .008), (0, -.008, .036, .005, .009),
            (-.028, -.005, .061, .013, .008), (-.069, -.004, .085, .017, .009),
            (-.109, .000, .091, .021, .007), (-.158, .009, .088, .020, .006),
            (-.215, .014, .073, .014, .005), (-.268, .014, .050, .011, .0035),
            (-.323, .007, .033, .007, .003), (-.352, .000, .012, .002, .0016),
        ):
            rings.append([place(xc + width * math.cos(a * math.tau / 28),
                                camber * math.sin(a * math.tau / 28)**2
                                + depth * math.sin(a * math.tau / 28), z) * size for a in range(28)])
        _closed_rings(g, rings)
        for path in (
            ((-.064, .018, -.056), (-.025, .030, -.075), (.026, .027, -.096),
             (.006, .033, -.142), (-.030, .029, -.157), (-.064, .018, -.056)),
            ((-.044, .027, -.092), (-.009, .035, -.113), (.010, .032, -.125)),
            ((-.036, .028, -.115), (-.015, .035, -.127), (.003, .033, -.137)),
            ((.007, .031, -.156), (.049, .024, -.151), (.064, .018, -.183),
             (.054, .018, -.218), (.025, .023, -.228), (.007, .026, -.215),
             (.007, .030, -.157)),
        ):
            _loft(g, size, [place(*v) for v in path], [.0024] * len(path), up=UP, sides=10, density=3)
        if side == 1:
            for i in range(19):
                t = i / 18
                x, z = -.075 + .142 * t, -.074 - .030 * t
                _loft(g, size, [place(x, y, z + shift) for y, shift in
                                ((.003, -.006), (-.004, -.002), (-.007, .003), (-.004, .006))],
                      (.0030, .0036, .0027, .001), up=UP, sides=8, density=2)
        else:
            _loft(g, size, [place(*v) for v in [
                (-.072, .000, -.064), (-.080, .010, -.081), (-.089, .013, -.097),
                (-.086, .008, -.117), (-.083, .003, -.122),
            ]], ((.008, .004), (.009, .005), (.009, .007), (.006, .005),
                  (.002, .002)), up=UP, sides=14)


def rolling_overlap_tergite_row(g, p):
    """Three arched woodlouse tergites with backward lips and lateral epimera."""
    g.setup(finish="direct")
    size, bend = p["size"], 6.7 * p["curl"]
    for index in range(3):
        s = .018 + .088 * index
        angle = s * bend
        hinge = rot(RIGHT, -angle)
        root = V(0, (math.cos(angle) - 1) / bend, -math.sin(angle) / bend) if bend else V(0, 0, -s)
        rings = []
        for z, width, height, edge, depth in (
            (.061, .94, .94, .000, .0035), (.045, .99, 1, -.004, .007),
            (.018, 1.00, 1, -.007, .011), (-.016, 1.02, 1.02, -.018, .012),
            (-.046, 1.02, .99, -.028, .010), (-.061, .99, .96, -.039, .0045),
        ):
            edges = []
            for sample in range(30):
                theta = math.radians(-109 + 218 * sample / 29)
                lateral = math.sin(theta)
                dome = math.cos(theta)
                x = .162 * width * lateral * (1 - .027 * index)
                y = .140 * height * dome - .062 + edge * abs(lateral)**4
                edges.append((x, y, z + .026 * abs(lateral)**2, lateral, dome))
            ring = []
            for rim in (edges, list(reversed(edges))):
                thickness = depth if rim is edges else 0.
                for x, y, axial, lateral, dome in rim:
                    v = V(x + thickness * lateral, y + thickness * dome, axial)
                    ring.append((root + hinge @ v) * size)
            rings.append(ring)
        _closed_rings(g, rings)


def paired_antennal_breathing_tube(g, p):
    """Two opposed, setose Corystes antennae with a basal respiratory channel."""
    g.setup(finish="direct")
    size, separation = p["size"], p["separate"]
    for side in (-1, 1):
        seat = V(.019, 0, .012)
        turn = rot(UP, math.radians(30 * separation))

        def place(pos):
            v = seat + turn @ V(pos)
            return V(side * v.x, v.y, v.z)

        _loft(g, size, [place(v) for v in (
            (.009, .003, -.027), (.012, .004, -.007), (.014, .004, .022),
            (.012, .005, .051), (.008, .006, .079),
        )], ((.017, .019), (.020, .022), (.016, .019), (.014, .017),
              (.013, .014)), up=UP)
        rings = []
        for i in range(41):
            t = i / 40
            z = .059 + .297 * t
            yc = .006 + .028 * t**1.8
            radius = .022 - .013 * t
            seam = 1 - (.12 if i % 4 == 0 else 0)
            rows = []
            for outer in (True, False):
                angles = range(15) if outer else range(14, -1, -1)
                r = radius * seam * (1.18 if outer else .83)
                for a in angles:
                    theta = math.radians(-88 + 176 * a / 14)
                    rows.append(place((.002 + r * math.cos(theta), yc + r * math.sin(theta), z)) * size)
            rings.append(rows)
        _closed_rings(g, rings)
        for upper in (-1, 1):
            for i in range(24):
                t = i / 23
                z = .067 + .282 * t
                root = V(.003, .006 + .028 * t**1.8 + upper * (.022 - .013 * t), z)
                length = .024 - .008 * t
                _loft(g, size, [place(root + v) for v in (
                    V(.001, 0, -.003), V(-.45 * length, upper * .002, .002),
                    V(-length, upper * .002, .007),
                )], (.00215, .0014, .00042), up=UP, sides=8, density=2)


def subchelate_palm_fold(g, p):
    """Oval amphipod propodus and feeding-side folding dactyl."""
    g.setup(finish="direct")
    size = p["size"]
    _loft(g, size, ((0, .039, -.061), (0, .020, -.039), (0, 0, -.019), (0, -.008, .013)),
          ((.020, .026), (.027, .034), (.033, .036), (.034, .032)), up=RIGHT)
    _loft(g, size, ((0, -.009, -.005), (0, -.018, .014), (0, -.026, .044),
                    (0, -.036, .080), (0, -.037, .114), (0, -.024, .153),
                    (0, -.003, .174), (0, .015, .180)),
          ((.024, .024), (.039, .045), (.061, .061), (.071, .072),
           (.064, .066), (.040, .054), (.024, .034), (.014, .016)), up=RIGHT)
    pivot = V(.009, .008, .168)
    hinge = rot(RIGHT, -math.radians(86 * p["open"]))

    def point(v):
        return pivot + hinge @ V(v)

    _loft(g, size, [point(v) for v in (
        (-.001, -.013, -.004), (.002, -.023, .016), (.002, -.051, .019),
        (.001, -.082, .004), (0, -.104, -.022), (-.001, -.109, -.054),
        (-.002, -.104, -.080), (-.004, -.095, -.087),
    )], ((.011, .012), (.015, .015), (.014, .014), (.012, .011),
          (.009, .008), (.007, .006), (.004, .003), (.0008, .0012)), up=RIGHT, sides=20)
    _loft(g, size, ((.007, -.075, .039), (.008, -.097, .057), (.007, -.102, .074),
                    (.006, -.087, .090)), ((.017, .012), (.019, .013),
                    (.014, .011), (.009, .008)), up=RIGHT, sides=17)


def asymmetric_shell_holdfast(g, p):
    """Right-coiling Pagurus abdominal tip with unequal rasp-bearing uropods."""
    g.setup(finish="direct")
    size, curl = p["size"], p["curl"]
    turn = rot(UP, math.radians(22 + 42 * curl))
    anchor = V(.074, -.022, -.168)
    _loft(g, size, ((-.009, .011, .024), (0, .005, -.006), (.008, -.003, -.054),
                    (.019, -.010, -.104), (.045, -.017, -.145), anchor),
          ((.047, .035), (.053, .043), (.051, .041), (.042, .031),
           (.036, .026), (.027, .021)), up=UP)
    _loft(g, size, [anchor + turn @ V(v) for v in (
        (-.005, 0, .020), (.006, -.005, -.003), (.025, -.007, -.029),
        (.037, -.008, -.052),
    )], ((.027, .017), (.030, .019), (.026, .015), (.010, .008)), up=UP)
    for side, scale in ((-1, 1.), (1, .67)):
        for outer in (True, False):
            length = .096 * scale * (1.0 if outer else .65)
            x = .020 if outer else .013
            root = anchor + turn @ V(side * x, -.005 + (.005 if outer else -.003), -.021)

            def place(v):
                a, b, c = v
                return root + turn @ V(side * a * scale, b, c * length)

            _loft(g, size, [place(v) for v in (
                (-.005, 0, .08), (.009, -.004, -.13), (.028, -.009, -.33),
                (.044, -.010, -.56), (.050, -.004, -.82), (.045, .009, -.97),
                (.039, .014, -1.02),
            )], [(r * scale, d) for r, d in
                  ((.010, .009), (.016, .010), (.026, .014), (.032, .013),
                   (.031, .010), (.018, .008), (.005, .004))], up=UP, sides=20)
            # Seat each rasp on the underside of its own curved lobe. Fixed
            # heights bury the inner rows as the thickness and width change.
            vertices = g.current.prims[-1].v
            rows = 4 if outer else 3
            columns = 6 if outer else 4
            for column in range(columns):
                station = round(10 + 13 * column / (columns - 1))
                ring = vertices[20 * station:20 * (station + 1)]
                bottom = min(range(20), key=lambda j: ring[j].y)
                for row in range(rows):
                    j = (bottom + row - rows // 2) % 20
                    point = ring[j]
                    along = (vertices[20 * (station + 1) + j] - point).normalized()
                    across = ring[(j + 1) % 20] - ring[(j - 1) % 20]
                    normal = across.cross(along).normalized()
                    if normal.dot(point - ring[(j + 10) % 20]) < 0:
                        normal.negate()
                    unit = size * scale
                    g.loft([point - normal * (.002 * unit),
                            point + (normal * .0025 + along * .0016) * unit,
                            point + (normal * .0044 + along * .0048) * unit],
                           [r * unit for r in (.0032, .0023, .0007)], sides=8, density=2)


_PARTS_8 = [
    Part("overlapping_acoustic_tegmina", "aesthetics", "Two raised cricket forewings seat a file and an opposing scraper beside acoustic panels.",
         ["field cricket", "stridulation", "tegmen", "file", "plectrum"],
         {"size": SIZE, "sweep": (0., 1., .25), "raise": (0., 1., .35)},
         overlapping_acoustic_tegmina, orient="native", symmetry="center"),
    Part("rolling_overlap_tergite_row", "aesthetics", "Three overlapping arch plates curl with the trunk joints of a pill woodlouse.",
         ["woodlouse", "pillbug", "tergite", "conglobation"], {"size": SIZE, "curl": (0., 1., .36)},
         rolling_overlap_tergite_row, orient="native", symmetry="center"),
    Part("paired_antennal_breathing_tube", "sensory", "Two opposed hairy antennae close into a breathing channel.",
         ["masked crab", "antenna", "respiration", "sand"], {"size": SIZE, "separate": (0., 1., 0.)},
         paired_antennal_breathing_tube, orient="native", symmetry="center"),
    Part("subchelate_palm_fold", "manipulation", "An amphipod dactyl folds along the short convex rim of a large palm.",
         ["amphipod", "beachflea", "gnathopod", "subchelate"], {"size": SIZE, "open": (0., 1., .24)},
         subchelate_palm_fold, orient="native", symmetry="pair"),
    Part("asymmetric_shell_holdfast", "manipulation", "Unequal rasp-bearing uropods seat at the curled end of a hermit crab abdomen.",
         ["hermit", "uropod", "holdfast", "rasp"], {"size": SIZE, "curl": (0., 1., .4)},
         asymmetric_shell_holdfast, orient="native", symmetry="center"),
]

_TRAITS_8 = {
    "overlapping_acoustic_tegmina": {"function": "sound"},
    "rolling_overlap_tergite_row": {"function": "protect"},
    "paired_antennal_breathing_tube": {"function": "breathe"},
    "subchelate_palm_fold": {"function": "grasp"},
    "asymmetric_shell_holdfast": {"function": "anchor"},
}


# --------------------------------------------------------------------------
# External arthropod parts with +Y dorsal and +Z anterior
# --------------------------------------------------------------------------

def folding_fringe_swimming_oar(g, p):
    """Corixid distal hindleg with two tarsomeres and a directional setal fringe."""
    g.setup(finish="direct")
    size, spread = p["size"], p["spread"]
    tip_hinge = V(.003, -.020, -.132)
    swing = rot(RIGHT, math.radians(-14 + 28 * p["pitch"]))

    def distal(v):
        return tip_hinge + swing @ V(v)

    _loft(g, size, ((0, .004, .017), (0, .002, -.004), (.001, -.006, -.040),
                    (.003, -.016, -.095), tip_hinge),
          ((.017, .010), (.021, .011), (.020, .009), (.017, .008),
           (.014, .006)), up=UP)
    for path, radii in (
        (((0, 0, .005), (.002, -.001, -.021), (.004, -.002, -.073),
          (.005, -.002, -.135), (.008, -.004, -.169)),
         ((.015, .005), (.022, .006), (.026, .005), (.024, .0046), (.016, .0036))),
        (((.008, -.004, -.164), (.008, -.004, -.190), (.012, -.006, -.225),
          (.017, -.009, -.247), (.019, -.011, -.256)),
         ((.013, .004), (.019, .004), (.017, .004), (.010, .003), (.004, .002))),
    ):
        _loft(g, size, [distal(v) for v in path], radii, up=UP)
    for side in (-1, 1):
        for index in range(25):
            t = index / 24
            z = -.022 - .218 * t
            x = (.020 + .006 * math.sin(math.pi * t) - .008 * t**4) * side + .012 * t
            y = -.001 - .005 * t
            length = (.028 + .048 * math.sin(math.pi * t)**.72) * (1 if side < 0 else .81)
            root = V(x - .002 * side, y, z)
            flight = V(side * (.15 + .73 * spread), .16 * (1 - spread), -.93 + .45 * spread) * length
            _loft(g, size, [distal(root + v) for v in (
                V(0, 0, 0), .31 * flight,
                .67 * flight + V(0, .002, -.003), flight + V(0, .002, -.005),
            )], (.00175, .00150, .00102, .00029), up=UP, sides=8, density=3)
            if index % 2 == 0:
                inner = root - V(side * .008, -.0022, .002)
                _loft(g, size, [distal(inner), distal(inner + flight * .30),
                                distal(inner + flight * .76)],
                      (.00115, .00102, .00027), up=UP, sides=8, density=2)


def eversible_palpal_adhesive_pad(g, p):
    """Solifuge distal palp rim and eversible oval contact face."""
    g.setup(finish="direct")
    size, extend = p["size"], p["extend"]
    rings = []
    for z, w, h in (
        (-.025, .021, .022), (-.005, .026, .025), (.030, .026, .025),
        (.066, .027, .025), (.103, .035, .028), (.126, .039, .028),
        (.137, .034, .025), (.135, .027, .017), (.125, .023, .014),
        (.111, .018, .011), (.107, .009, .006),
    ):
        rings.append([V(w * math.cos(i * math.tau / 30),
                        h * math.sin(i * math.tau / 30), z) * size for i in range(30)])
    _closed_rings(g, rings)
    for side in (-1, 1):
        lip_height = .014 + .013 * extend
        _loft(g, size, ((0, side * .016, .106), (0, side * lip_height, .125),
                        (.001, side * (lip_height - .002), .140),
                        (.001, side * (lip_height - .004), .146)),
              ((.020, .006), (.032, .007), (.026, .005), (.012, .002)),
              up=UP, sides=22)
    _loft(g, size, (
        (0, -.003, .107), (0, -.003, .113 + .020 * extend),
        (0, -.001, .119 + .038 * extend), (0, .001, .120 + .053 * extend),
        (0, .001, .121 + .055 * extend),
    ), ((.013, .010), (.019 + .012 * extend, .013 + .007 * extend),
        (.019 + .019 * extend, .013 + .012 * extend),
        (.014 + .017 * extend, .010 + .012 * extend),
        (.007 + .011 * extend, .005 + .006 * extend)), up=UP, sides=26)


def setal_antennal_capture_scoop(g, p):
    """A strongly curved Emerita feeding antenna with two plumose margins."""
    g.setup(finish="direct")
    size, fold = p["size"], p["fold"]
    hinge = rot(RIGHT, math.radians(74 * fold))
    seat = V(.003, -.013, -.003)
    _loft(g, size, ((0, .013, -.020), (0, .000, -.007), (.002, -.011, .003),
                    (.004, -.015, .019)),
          ((.016, .014), (.014, .012), (.013, .012), (.013, .011)), up=RIGHT)

    def flag(t):
        angle = math.radians(134 * t)
        local = V(.023 * t, .134 * (1 - math.cos(angle)), .148 * math.sin(angle))
        return seat + hinge @ local

    nodes = [flag(i / 34) for i in range(35)]
    _loft(g, size, nodes, [.0125 * (1 - i / 35)**.70 + .0011 for i in range(35)],
          up=RIGHT, sides=16, density=2)
    for row in (-1, 1):
        for i in range(21):
            t = .14 + .83 * i / 20
            angular = math.radians(134 * t)
            tangent = hinge @ V(.07, math.sin(angular), math.cos(angular))
            interior = tangent.cross(RIGHT).normalized()
            root = flag(t) + V(row * (.006 - .002 * t), 0, 0)
            length = (.013 + .052 * math.sin(math.pi * t)**.79) * (1 - .29 * fold)
            ray = interior * length + RIGHT * (row * .014 * (1 - t))
            middle = root + .54 * ray + tangent * .013
            end = root + ray + tangent * .021
            _loft(g, size, (root, middle, end), (.00165, .00112, .00029),
                  up=RIGHT, sides=8, density=2)
            for factor in (-1, 1):
                _loft(g, size, (middle, middle.lerp(end, .58) + tangent * (factor * .004),
                                middle.lerp(end, .87) + tangent * (factor * .006)),
                      (.00075, .00054, .00024), up=RIGHT, sides=7, density=2)


_PARTS_9 = [
    Part("folding_fringe_swimming_oar", "locomotion", "A flattened corixid hind tarsus spreads a directional fringe into a swimming paddle.",
         ["water boatman", "corixid", "swimming oar", "setal fringe"],
         {"size": SIZE, "spread": (0., 1., .87), "pitch": (0., 1., .5)},
         folding_fringe_swimming_oar, orient="native", symmetry="pair"),
    Part("eversible_palpal_adhesive_pad", "manipulation", "A solifuge palp extends a fitting pad from its paired terminal lips.",
         ["solifuge", "pedipalp", "adhesion", "eversible pad"], {"size": SIZE, "extend": (0., 1., .81)},
         eversible_palpal_adhesive_pad, orient="native", symmetry="pair"),
    Part("setal_antennal_capture_scoop", "feeding", "A curved mole crab antenna supports two facing rows of coarse plumose setae.",
         ["mole crab", "antenna", "suspension", "filter-feeding"], {"size": SIZE, "fold": UNIT},
         setal_antennal_capture_scoop, orient="native", symmetry="pair"),
]

_TRAITS_9 = {
    "folding_fringe_swimming_oar": {"function": "swim"},
    "eversible_palpal_adhesive_pad": {"function": "adhere"},
    "setal_antennal_capture_scoop": {"function": "feed"},
}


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
    **_TRAITS_5,
    **_TRAITS_6,
    **_TRAITS_7,
    **_TRAITS_8,
    **_TRAITS_9,
}
