"""Soft-bodied and other invertebrate drafts.

Draft parts are hidden from the palette, search and automatic selection. They
remain available by explicit ID for inspection and qualification.
"""
from collections import Counter
from math import atan2, cos, exp, pi, radians, sin, tau
import math

from scipy.interpolate import PchipInterpolator

from .. import Part
from ...kit import BACK, RIGHT, UP, V, lerp, rot, smoothstep
from ..research_feeding import _closed_sections
from ..research_locomotion import _closed_rings


# --------------------------------------------------------------------------
# Draft echinoderm and suspension-feeding anatomy in the +Y-up part frame
# --------------------------------------------------------------------------

def _radial(angle):
    return V(math.cos(angle), 0., math.sin(angle))


def _sized(sculpt):
    def build(g, p):
        g.setup(finish="direct")
        sculpt(g, p)
        for primitive in g.current.prims:
            primitive.v = [vertex * p["size"] for vertex in primitive.v]
    return build


# Five broadly based rays. Each station is (angle from a ray axis, radius).
_STAR_ANGLES = (0., 1.3, 2.7, 5., 10., 19., 28., 36.)
_STAR_RADIUS = (.520, .518, .506, .452, .342, .229, .174, .154)
_STAR_OUTLINE = PchipInterpolator(
    tuple(-angle for angle in reversed(_STAR_ANGLES[1:])) + _STAR_ANGLES,
    _STAR_RADIUS[:0:-1] + _STAR_RADIUS,
)
# Allocate angular samples near the ray axis for the tip and ambulacral relief.
_STAR_SAMPLES = (0., 1.3, 2.7, 4.2, 6., 8.2, 10.8, 14., 17.5, 21.6, 26.1, 31., 36.)
_STAR_SECTOR = tuple(-angle for angle in reversed(_STAR_SAMPLES[1:])) + _STAR_SAMPLES[:-1]


def _star_height(point, radius, ray_angle, fraction, upper):
    envelope = max(0., 1. - fraction ** 4.5) ** .54
    lateral = abs(radius * math.sin(math.radians(ray_angle)))
    along = radius * math.cos(math.radians(ray_angle))
    if upper:
        sieve_radius = ((point.x - .070) / .018) ** 2 + ((point.z - .052) / .014) ** 2
        sieve = .014 * math.exp(-sieve_radius ** 2)
        return (.057 - .034 * smoothstep(.08, .52, radius) + sieve) * envelope
    groove_width = lerp(.023, .012, smoothstep(.17, .51, along))
    groove = .021 * math.exp(-((lateral / groove_width) ** 4)) * smoothstep(.046, .088, along)
    mouth = .024 * math.exp(-(radius / .028) ** 6)
    mouth_lip = -.0068 * math.exp(-((radius - .034) / .008) ** 2)
    margin = -.008 * math.exp(-((lateral - groove_width * 1.38) / .009) ** 2) * smoothstep(.055, .105, along)
    return (-.038 + .011 * smoothstep(.12, .52, radius) + groove + mouth + mouth_lip + margin) * envelope


def _star_relief(primitive, spans):
    """Replace selected shell quads with integrated blunt ossicle relief."""
    columns = len(_STAR_SECTOR)
    sides = 5 * columns
    far_ring = 2 * spans - 2
    patches = {}
    for ray in range(5):
        offset = ray * columns
        for row in (2, 5, 8, 11, 14, 17, 20, 23, 26):
            for column in (6, 8, 11, 14, 17):
                stagger = (row + column + ray) % 2
                patches[(row + stagger) * sides + offset + column] = .0095
        for row in (6, 9, 12, 15, 18, 21, 24):
            for column in (8, 15):
                patches[(far_ring - row - 1) * sides + offset + column] = -.009
    vertices = primitive.v
    faces = []
    for index, face in enumerate(primitive.f):
        lift = patches.get(index)
        if lift is None:
            faces.append(face)
            continue
        corners = [vertices[corner] for corner in face]
        center = sum(corners, V(0, 0, 0)) / len(corners)
        along = ((corners[1] - corners[0]) + (corners[2] - corners[3])) / 2
        across = ((corners[3] - corners[0]) + (corners[2] - corners[1])) / 2
        breadth = min(along.length, across.length) / 2
        u, v = along.normalized() * breadth, across.normalized() * breadth
        roof = (-u - v, u - v, u + v, -u + v)
        lift *= min(1., breadth / .004)
        outer = face
        for radius, height in ((.65, .32), (.29, .78)):
            inner = tuple(range(len(vertices), len(vertices) + 4))
            vertices.extend(center + corner * radius + UP * lift * height for corner in roof)
            for edge in range(4):
                following = (edge + 1) % 4
                faces.append((outer[edge], outer[following], inner[following], inner[edge]))
            outer = inner
        tip = len(vertices)
        vertices.append(center + UP * lift)
        faces.extend((outer[edge], outer[(edge + 1) % 4], tip) for edge in range(4))
    primitive.f = faces


def sea_star_rayed_core(g, p):
    g.slot("skin")
    rings = []
    spans = 31
    for upper, sections in ((True, range(1, spans + 1)), (False, range(spans - 1, 0, -1))):
        for step in sections:
            fraction = math.sin(math.pi * step / (2 * spans))
            ring = []
            for ray in range(5):
                axis = math.pi / 2 - math.tau * ray / 5
                tangent = UP.cross(_radial(axis))
                for ray_angle in _STAR_SECTOR:
                    direction = _radial(axis - math.radians(ray_angle))
                    extent = lerp(.154, float(_STAR_OUTLINE(ray_angle)), p["reach"])
                    radius = extent * fraction
                    skew = .018 * math.sin(2.4 * ray + .7) * smoothstep(.15, .52, radius)
                    point = direction * radius + tangent * skew
                    point.y = _star_height(point, radius, ray_angle, fraction, upper)
                    ring.append(point)
            rings.append(ring)
    _closed_sections(g, rings, (0, .057, 0), (0, -.014, 0))
    _star_relief(g.current.prims[-1], spans)


def ambulacral_tube_feet(g, p):
    # This is an oral groove segment. Two rows lie either side of its midline.
    # +Z follows the arm distally; retraction changes travel below the root plane.
    for row, x in enumerate((-.035, -.012, .012, .035)):
        for step in range(7):
            z = -.134 + step * .040 + (row % 2) * .018
            root = V(x * (1.0 - .18 * z / .134), 0, z)
            length = p["extension"] * (.086 + .011 * math.sin(step * 2.064 + row))
            reach = V(math.copysign(.14 * length, x), -length,
                      .14 * length * math.sin(step * 1.63 + row))
            # One connected column with a flattened flaring end, including its contact face.
            g.loft([root + UP * .006, root + reach * .21, root + reach * .66,
                    root + reach * .90, root + reach * .96, root + reach],
                   [.0067, .0057, .0044, .0040, .0089, .0091],
                   sides=14, up=RIGHT, density=3)
            # Flatten the loft cap into the contact face.
            g.current.prims[-1].v[-1] = root + reach * 1.003


def asteroid_pedicellaria(g, p):
    # The crossed type forms the wreath. The larger, scattered straight type
    # is a separate skeletal shape. One spine, whose insertion is at origin,
    # can be placed inside this wreath by the host.
    for index in range(10):
        direction = _radial(math.tau * index / 10)
        tangent = UP.cross(direction)
        root = direction * (.020 + .0016 * math.cos(index * 1.89))
        stem = UP * (.010 + .003 * math.sin(index * 2.06)) + direction * .006
        g.loft([root - UP * .004, root + stem * .44, root + stem],
               [.0025, .0022, .0027], sides=10, up=RIGHT, density=2)
        hinge = root + stem
        for side in (-1., 1.):
            # Cross the blades in projection, with each valve on its own
            # radial side of the hinge. Both distal hooks turn toward the gap.
            points = [
                hinge + tangent * (-side * .003) + direction * (side * .0021) - UP * .002,
                hinge + tangent * (side * .0024) + direction * (side * .0023) + UP * .0026,
                hinge + tangent * (side * .0072 * p["gape"]) + UP * .0067,
                hinge + tangent * (side * .0067 * p["gape"]) + UP * .0107,
                hinge + tangent * (side * .0041 * p["gape"]) + UP * .0122,
            ]
            g.loft([hinge + .70 * (point - hinge) for point in points],
                   [(.0014, .0011), (.0016, .0011), (.0017, .00085),
                    (.0010, .00057), (.00032, .00028)], sides=10, up=direction, density=3)


# This truncated profile describes the wall of the empty Arbacia test. It
# starts beside the aboral aperture and ends on the margin of the peristome.
_TEST_MERIDIAN = (
    (.054, .256), (.096, .255), (.161, .238), (.235, .205), (.305, .146),
    (.357, .066), (.378, -.016), (.366, -.094), (.327, -.156),
    (.289, -.179), (.251, -.198), (.212, -.196),
)
_TEST_PROFILE = PchipInterpolator(tuple(range(len(_TEST_MERIDIAN))), _TEST_MERIDIAN)
_TEST_TANGENT = _TEST_PROFILE.derivative()


def _test_position(angle, t, height):
    radius, y = _TEST_PROFILE(t * (len(_TEST_MERIDIAN) - 1))
    lobe_phase = 5 * angle
    radius *= 1.0 - .020 * math.cos(lobe_phase)
    radius += .015 * smoothstep(.86, 1., t) * (math.cos(lobe_phase) + .28 * math.cos(2 * lobe_phase))
    apical_rim = 1.0 - smoothstep(0., .085, t)
    radius *= 1.0 + apical_rim * (.09 * math.cos(2 * angle) - .055 * math.sin(3 * angle))
    direction = _radial(angle)
    point = direction * float(radius)
    point.y = float(y) * height
    dr, dy = _TEST_TANGENT(t * (len(_TEST_MERIDIAN) - 1))
    normal = (direction * float(-dy) + UP * float(dr / height)).normalized()
    return point, normal


_TEST_COLUMNS = 80
_TEST_ROWS = 52
_BOSS_ROWS = tuple(range(8, 49, 5))


def _test_bosses(rows):
    sector_width = _TEST_COLUMNS // 5
    for sector in range(5):
        for column in (-6, -3, 3, 6):
            for row in rows:
                yield (row + (column % 2), sector * sector_width + sector_width // 2 + column)


# Two narrow pore channels and four raised spine seats per sector. The
# wider cells between the bands reserve geometry for individually sculpted bosses.
_TEST_SECTOR_ANGLES = (0., 3.65, 4.75, 6.1, 11.9, 17.5, 27.5, 34.2, 37.8,
                       44.5, 54.5, 60.1, 65.9, 67.25, 68.35)
_TEST_BOSS_SECTORS = (3, 5, 9, 11)
_TEST_PORE_SECTORS = (1, 13)
_TEST_PORE_COUNT = 42


def _test_rows():
    dense = [0.]
    suture = [0.]
    interval = .871 / _TEST_PORE_COUNT
    for index in range(_TEST_PORE_COUNT):
        center = .083 + (index + .5) * interval
        dense.extend((center - .18 * interval, center + .18 * interval))
        suture.append(center)
    dense.append(1.)
    suture.append(1.)
    coarse = [0., .036, .074, .10]
    tubercle_cells = {}
    for row in _BOSS_ROWS:
        center = (row + .5) / _TEST_ROWS
        coarse.append(center - .033)
        tubercle_cells[len(coarse) - 1] = row
        coarse.append(center + .033)
    coarse.extend((.972, 1.))
    return dense, suture, coarse, tubercle_cells


def _test_boss(vertices, faces, panel, center, normal, high):
    a, b, c, d = (vertices[index] for index in panel)
    across = ((b - a) + (c - d)) * .5
    along = ((d - a) + (c - b)) * .5
    width = min(across.length * .43, along.length * .31, .0165)
    sideways = (across - normal * normal.dot(across)).normalized()
    meridional = normal.cross(sideways).normalized()
    rise = width * (.72 if high else .52) + .003
    ring = len(vertices)
    crown_segments = 8 if high else 4
    levels = ((8, 1., .21), (crown_segments, .64, .93))
    for count, radius, elevation in levels:
        for step in range(count):
            angle = math.pi * 1.25 + math.tau * step / count
            direction = sideways * math.cos(angle) + meridional * math.sin(angle)
            vertices.append(center + direction * (width * radius) + normal * (rise * elevation))
    cap = len(vertices)
    vertices.append(center + normal * rise)
    inner = ring + 8
    for step, corner in enumerate(panel):
        next_corner = panel[(step + 1) % 4]
        left, middle, right = (ring + (2 * step + offset) % 8 for offset in range(3))
        faces.extend(((corner, next_corner, middle), (corner, middle, left),
                      (next_corner, right, middle)))
    if high:
        for step in range(8):
            following = (step + 1) % 8
            faces.append((ring + step, ring + following, inner + following, inner + step))
    else:
        for step in range(4):
            following = (step + 1) % 4
            left, middle, right = (ring + (2 * step + offset) % 8 for offset in range(3))
            faces.extend(((left, middle, inner + step), (middle, right, inner + following),
                          (middle, inner + following, inner + step)))
    for step in range(crown_segments):
        following = (step + 1) % crown_segments
        faces.append((inner + step, inner + following, cap))


def urchin_test(g, p):
    g.slot("skin")
    dense, suture, coarse, tubercle_cells = _test_rows()
    sector_width = len(_TEST_SECTOR_ANGLES)
    columns = 5 * sector_width
    collar_columns = {column + offset for column in _TEST_PORE_SECTORS for offset in (0, 1)}
    stations = []
    for column in range(columns):
        sector, local_index = divmod(column, sector_width)
        local = _TEST_SECTOR_ANGLES[local_index]
        meridian = dense if local_index in collar_columns else suture if not local_index else coarse
        stations.append((sector * 72. + local, local, meridian))
    vertices = []
    lines = []
    for inside in (False, True):
        for bearing, local, meridian in stations:
            if not inside:
                lines.append(len(vertices))
            for row, progress in enumerate(meridian):
                # The alternating height of the two podial rows is a small
                # fraction of one pore spacing. Keep both end rims unshifted.
                phase = (.005 * (math.exp(-((local - 4.2) / 3.5) ** 2)
                                 - math.exp(-((local - 67.8) / 3.5) ** 2)))
                t = progress + phase * math.sin(math.pi * progress) ** .45
                point, normal = _test_position(math.radians(bearing), t, p["height"])
                if inside:
                    point -= normal * lerp(.014, .008, smoothstep(.84, 1., t))
                else:
                    axis = min(local, 72. - local)
                    channel = math.exp(-((axis - 4.2) / 2.3) ** 2)
                    relief = .0038 * channel - .0009 * math.exp(-(axis / 1.75) ** 2)
                    relief *= smoothstep(.045, .14, t) * (1. - smoothstep(.94, 1., t))
                    seam = .0013 if axis > 6. and (row in tubercle_cells or row - 1 in tubercle_cells) else 0.
                    point += normal * (relief - seam)
                vertices.append(point)
    wall_size = len(vertices) // 2
    faces = []
    for column, (_, local, left) in enumerate(stations):
        next_column = (column + 1) % columns
        _, next_local, right = stations[next_column]
        first, second = lines[column], lines[next_column]
        local_index = column % sector_width
        faces.append((second, first, first + wall_size, second + wall_size))
        i = j = 0
        while i + 1 < len(left) or j + 1 < len(right):
            u = left[i + 1] if i + 1 < len(left) else math.inf
            v = right[j + 1] if j + 1 < len(right) else math.inf
            a, b = first + i, second + j
            row = i
            if u == v:
                i, j = i + 1, j + 1
                panel = (a, b, second + j, first + i)
            elif u < v:
                i += 1
                panel = (a, b, first + i)
            else:
                j += 1
                panel = (a, b, second + j)
            if local_index in _TEST_PORE_SECTORS and row % 2:
                for step, edge in enumerate(panel):
                    following = panel[(step + 1) % len(panel)]
                    faces.append((edge, following, following + wall_size, edge + wall_size))
                continue

            faces.append(tuple(index + wall_size for index in reversed(panel)))
            if local_index in _TEST_BOSS_SECTORS and row in tubercle_cells:
                sector = column // sector_width
                bearing = math.radians(sector * 72. + .5 * (local + next_local))
                anchor_row = tubercle_cells[row] + (local_index in (5, 9))
                center, normal = _test_position(bearing, anchor_row / _TEST_ROWS, p["height"])
                _test_boss(vertices, faces, panel, center, normal, local_index in (3, 11))
            else:
                faces.append(panel)
        a, b = first + i, second + j
        faces.append((a, b, b + wall_size, a + wall_size))
    g._add(vertices, faces)


def urchin_radial_spines(g, p):
    g.slot("spines")
    # The larger primary spines seat on the raised interambulacral tubercles.
    # Each lower oral row is shorter, rounder-tipped and biased outward.
    for row, column in _test_bosses(_BOSS_ROWS):
        angle = math.tau * column / _TEST_COLUMNS
        t = row / _TEST_ROWS
        seat, normal = _test_position(angle, t, p["height"])
        radial = _radial(angle)
        tangent = UP.cross(radial)
        direction = (normal + tangent * (.17 * math.sin(column * .77 + row))
                     + radial * (.38 * smoothstep(.69, .86, t))).normalized()
        primary = 1.0 - .65 * smoothstep(.62, .86, t)
        if (row - column % 2 - _BOSS_ROWS[0]) % 10 == 0:
            primary *= .56 + .11 * math.sin(column * 2.07 + row) ** 2
        length = (.403 + .11 * math.sin(column * 1.17 + row) ** 2) * primary * p["length"]
        width = .0115 * primary ** .35
        oral = smoothstep(.73, .86, t)
        start = seat + normal * .0045
        bend = tangent * (.038 * math.sin(column + row) * length)
        g.loft([start, start + direction * .012, start + direction * .029,
                start + direction * (length * .41), start + direction * (length * .78) + bend,
                start + direction * length + bend],
               [width * .67, width, width * .77, width * .65,
                (width * .38, width * (.38 + .23 * oral)),
                (width * (.06 + .12 * oral), width * (.06 + .42 * oral))],
               sides=9, up=tangent, density=1)


def echinoid_oral_teeth(g, p):
    g.slot("teeth")
    # Oral-facing wedges converge at the lumen; the internal lantern
    # pyramids and the roots of the long teeth are inside the host.
    tip_radius = .009 + .015 * p["gape"]
    for index in range(5):
        angle = math.tau * index / 5
        radial = _radial(angle)
        points = [radial * r + UP * y for r, y in (
            (.074, .025), (.060, .010), (.043, -.007),
            (tip_radius + .009, -.021), (tip_radius, -.023))]
        g.loft(points, [(.016, .006), (.018, .007), (.015, .0058),
                        (.009, .0038), (.007, .0018)],
               sides=16, up=UP, exponent=.67, density=4)


def _collar(g, sections):
    """Closed annular collar whose bore remains open through both ends."""
    sides = 48
    vertices = [(_radial(math.tau * i / sides) * radius) + UP * y
                for radius, y in sections for i in range(sides)]
    faces = []
    for row in range(len(sections)):
        link = (row + 1) % len(sections)
        for i in range(sides):
            j = (i + 1) % sides
            faces.append((row * sides + i, link * sides + i, link * sides + j, row * sides + j))
    g._add(vertices, faces)


def zooid_lophophore_crown(g, p):
    _collar(g, ((.029, -.017), (.039, -.004), (.046, .011), (.040, .021),
                (.031, .019), (.025, .009), (.023, -.015)))
    g.slot("tentacles")
    for index in range(12):
        angle = math.tau * index / 12
        radial = _radial(angle)
        tangent = UP.cross(radial)
        bow = p["flare"] * (1. + .04 * math.sin(index * 3.14 / 6))
        reach = .192 + .009 * math.sin(index * 1.17)
        points = [radial * (.039 + radius * bow) + UP * (y * reach)
                  + tangent * (.005 * y * y * math.sin(index + .65))
                  for radius, y in ((0, .05), (.013, .25), (.042, .52),
                                    (.080, .80), (.108, .94), (.119, 1.))]
        g.loft(points, [.0062, .0060, .0053, .0047, .0033, .0016],
               sides=12, up=radial, density=4)


def _pinnule(g, seat, bend, tip, up):
    # Seven vertices describe a short curved branch: two triangular
    # sections and a point. Smooth shading keeps the tiny taper legible.
    axis = (tip - seat).normalized()
    side = up.cross(axis).normalized()
    up = axis.cross(side)
    vertices = []
    for point, radius in ((seat, .00175), (bend, .00115)):
        for step in range(3):
            angle = math.tau * step / 3
            vertices.append(point + radius * (side * math.cos(angle) + up * math.sin(angle)))
    faces = [(2, 1, 0)]
    for index in range(3):
        next_index = (index + 1) % 3
        faces.extend(((index, next_index, next_index + 3, index + 3),
                      (index + 3, next_index + 3, 6)))
    g._add([*vertices, tip], faces)


def _branchial_lobe(g, p, start, sweep, inner):
    count = 17 if inner else 29
    roots = []
    for index in range(count):
        t = index / (count - 1)
        angle = start + sweep * t
        root_radius = lerp(.048, .024, t) if not inner else .035
        root = _radial(angle) * root_radius
        roots.append(root - UP * .005)
        reach = (.250 + .025 * math.sin(math.pi * t)) * (1. if inner else 1.17)
        spread = p["spread"] * (.152 if inner else lerp(.224, .116, t))

        def along(s):
            turn = (.26 if inner else .39) * s * s
            radial = _radial(angle + turn)
            return radial * (root_radius + spread * s ** 1.13) + UP * (
                reach * math.sin(math.pi * s * .62) + .010 * s)

        g.slot("radioles")
        heights = (0., .15, .31, .48, .65, .82, .94, 1.)
        g.loft([along(s) for s in heights], [.0052 * (1. - .87 * s) for s in heights],
               sides=6, up=_radial(angle), density=1)
        g.slot("pinnules")
        for branch in range(15):
            s = .17 + .052 * branch
            seat = along(s)
            distal = (along(s + .055) - seat).normalized()
            side_axis = distal.cross(_radial(angle)).normalized()
            inward = side_axis.cross(distal).normalized()
            length = (.035 if inner else .043) * math.sin(math.pi * s) ** .85
            for side in (-1., 1.):
                wing = side_axis * side * length
                bend = inward * (.60 * length) + distal * (.55 * length)
                _pinnule(g, seat, seat + .53 * wing + .25 * bend, seat + wing + bend, inward)
    g.slot("base")
    g.loft(roots, [.0065] * count, sides=6, up=UP, density=1)


def sabellid_radiolar_crown(g, p):
    # A Sabella spallanzanii-style asymmetrical crown. One lateral support
    # follows a deep spiral; the other stays a single short arc.
    _branchial_lobe(g, p, math.pi * .1, -math.pi * .91, True)
    _branchial_lobe(g, p, math.pi * .13, math.pi * 2.58, False)


_SIZE = {"size": (.6, 1.6, 1.)}
_PARTS_1 = [
    Part("sea_star_rayed_core", "locomotion", "Continuous five-rayed sea star core with oral grooves.",
         ["asterias", "echinoderm", "radial", "sea star"], {**_SIZE, "reach": (.85, 1.15, 1.)},
         _sized(sea_star_rayed_core), attach="core", orient="native", symmetry="radial"),
    Part("ambulacral_tube_feet", "locomotion", "Four staggered rows of padded tube feet for an oral groove.",
         ["asterias", "podium", "ambulacrum"], {**_SIZE, "extension": (.38, 1.12, 1.)},
         _sized(ambulacral_tube_feet), orient="native", symmetry="center", host="body"),
    Part("asteroid_pedicellaria", "manipulation", "Wreath of crossed-valve pedicellariae around a sea star spine.",
         ["asterias", "forceps", "wreath"], {**_SIZE, "gape": (.67, 1.15, 1.)},
         _sized(asteroid_pedicellaria), orient="native", host="body"),
    Part("urchin_test", "aesthetics", "Hollow sea urchin test with openings, foot pores, and skeletal tubercles.",
         ["arbacia", "echinoderm", "test"], {**_SIZE, "height": (.77, 1.08, .89)},
         _sized(urchin_test), attach="core", orient="native", symmetry="radial"),
    Part("urchin_radial_spines", "locomotion", "Tapered spine field for an oblate sea urchin test.",
         ["arbacia", "echinoderm", "spine"], {**_SIZE, "height": (.77, 1.08, .89), "length": (.74, 1.14, 1.)},
         _sized(urchin_radial_spines), orient="native", symmetry="radial", host="body"),
    Part("echinoid_oral_teeth", "feeding", "Five exposed tooth tips surrounding the sea urchin oral lumen.",
         ["arbacia", "echinoderm", "aristotle's lantern"], {**_SIZE, "gape": (.24, 1.0, .42)},
         _sized(echinoid_oral_teeth), orient="native", symmetry="radial", host="body"),
    Part("zooid_lophophore_crown", "feeding", "Single funnel of ciliated feeding tentacles on an oral collar.",
         ["hypophorella", "bryozoan", "zooid"], {**_SIZE, "flare": (.68, 1.17, 1.)},
         _sized(zooid_lophophore_crown), orient="native", symmetry="radial", host="body"),
    Part("sabellid_radiolar_crown", "feeding", "Paired fan-worm lobes with pinnulated and spirally arranged radioles.",
         ["sabellidae", "sabellid", "feather duster worm"], {**_SIZE, "spread": (.71, 1.12, 1.)},
         _sized(sabellid_radiolar_crown), orient="native", symmetry="radial", host="body"),
]


_TRAITS_1 = {
    "sea_star_rayed_core": {"shape": "five continuous tapered rays around a flattened disc",
                           "construction": "deformable", "regions": {"skin": "deformable"}},
    "ambulacral_tube_feet": {"shape": "four staggered rows of padded extensible podia",
                             "construction": "deformable", "regions": {"base": "deformable"}},
    "asteroid_pedicellaria": {"shape": "wreath of tiny crossed valves around one aboral spine",
                             "function": "protect"},
    "urchin_test": {"shape": "oblate plated enclosure with paired meridional pore rows",
                    "function": "protect", "regions": {"skin": "rigid"}},
    "urchin_radial_spines": {"shape": "radial field with stout pivot bases and shorter oral spines",
                             "regions": {"spines": "rigid"}},
    "echinoid_oral_teeth": {"shape": "five scraping tips around an oral aperture",
                            "regions": {"teeth": "rigid"}},
    "zooid_lophophore_crown": {"shape": "one open funnel of 12 simple tentacles around an oral collar",
                               "construction": "deformable"},
    "sabellid_radiolar_crown": {"shape": "two unequal lobes of curved, pinnulated radioles",
                                "construction": "deformable"},
}


# --------------------------------------------------------------------------
# Isolated invertebrate anatomy in metres, with +Y dorsal and +Z distal
# --------------------------------------------------------------------------

def _cup(g, x, y, z, radius):
    rings = []
    for thickness, height in ((.67, -.24), (.91, .18), (1., .44), (.76, .53), (.55, .27), (.28, .20)):
        rings.append([
            V(x + radius * thickness * cos(tau * i / 12), y + radius * height,
              z + radius * thickness * sin(tau * i / 12))
            for i in range(12)
        ])
    _closed_rings(g, rings)


_CLUB_STATIONS = (
    (-.004, .0030, .0031), (.025, .0030, .0032), (.052, .0028, .0032),
    (.072, .0032, .0029), (.079, .0061, .0024), (.088, .0080, .0026),
    (.105, .0070, .0025), (.113, .0046, .0022), (.121, .0034, .0019),
    (.135, .0027, .0016), (.144, .0018, .0014), (.149, .0006, .0006),
)
_CLUB_WIDTH = PchipInterpolator([z for z, _, _ in _CLUB_STATIONS], [x for _, x, _ in _CLUB_STATIONS])
_CLUB_DEPTH = PchipInterpolator([z for z, _, _ in _CLUB_STATIONS], [y for _, _, y in _CLUB_STATIONS])


def _club_height(z):
    return .004 * max(0., (z - .100) / .049) ** 2


def distal_tentacle_club(g, p):
    g.slot("club")
    g.loft([V(0, _club_height(z), z) for z, _, _ in _CLUB_STATIONS],
           [(x * p["breadth"], y) for _, x, y in _CLUB_STATIONS],
           sides=24, density=4, exponent=.79)
    g.slot("suckers")
    for index, column in enumerate((-.72, -.24, .24, .72)):
        for row in range(13):
            z = .083 + row * .0048 + index * .0005
            radial = float(_CLUB_WIDTH(z))
            taper = min(1., radial / .006)
            radius = taper * (.00185 if abs(column) < .5 else .00087)
            dorsal = float(_CLUB_DEPTH(z)) * (1 - abs(column) ** (2 / .79)) ** (.79 / 2)
            x = radial * column * p["breadth"]
            _cup(g, x, _club_height(z) + dorsal - .00017, z, radius)


def mantle_ribbon_fin(g, p):
    # +X is the free edge and -X embeds under the host flank.
    rings = []
    for row in range(51):
        t = row / 50
        envelope = max(.012, sin(pi * t) ** .69) * (1.07 - .20 * t)
        width = .035 * envelope * p["breadth"]
        stiffness = .00185 * envelope + .0004
        phase = tau * (2.15 * t - p["phase"])
        ring = []
        for step in range(20):
            theta = tau * step / 20
            across = .5 + .5 * cos(theta)
            x = -.004 + (width + .004) * across
            y = across ** 1.6 * envelope * .015 * sin(phase)
            y += stiffness * (1.17 - .54 * across) * sin(theta)
            ring.append(V(x, y, lerp(-.109, .110, t)))
        rings.append(ring)
    g.slot("ribbon")
    _closed_rings(g, rings)


# A hinge-centered outline of one great scallop valve. The two auricles
# project laterally from the umbo before the rounded ventral fan.
_VALVE_EDGE = (
    (-.023, -.001), (0, -.004), (.018, -.001), (.026, .000), (.027, .013),
    (.023, .017), (.039, .025), (.048, .037), (.054, .053), (.049, .070),
    (.037, .083), (.018, .092), (0, .095), (-.018, .091), (-.036, .082),
    (-.049, .068), (-.053, .053), (-.048, .038), (-.039, .025), (-.025, .016),
    (-.027, .012), (-.026, .001),
)
_VALVE_PLAN = PchipInterpolator(range(len(_VALVE_EDGE) + 1), _VALVE_EDGE + _VALVE_EDGE[:1])


def _valve(g, p, side, depth):
    opening = rot(RIGHT, radians(-side * p["gape"] / 2))
    rings = []
    for exterior, stations in ((True, range(1, 19)), (False, range(18, 0, -1))):
        for station in stations:
            t = sin(pi * station / 36)
            ring = []
            for edge in range(110):
                x, z = _VALVE_PLAN(edge / 5)
                z = float(lerp(.045, z, t))
                x = float(x) * t
                phase = 32.0 * atan2(x, max(.010, z))
                rib = .0019 * (.5 + .5 * cos(phase)) * t ** 1.6 * min(1., max(0., (z - .015) / .027))
                y = .0009 + depth * (1 - t * t) ** .86 + rib
                y += .00064 if exterior else -.00064
                ring.append(opening @ V(x, side * y, z + .005) - V(0, 0, .005))
            rings.append(ring)
    _closed_rings(g, rings)


def hinged_bivalve_valves(g, p):
    for side, depth, slot in ((1, .006, "flat_valve"), (-1, .019, "cupped_valve")):
        g.slot(slot)
        _valve(g, p, side, depth)


def _bridge(faces, a, b):
    for i in range(len(a)):
        j = (i + 1) % len(a)
        faces.append((a[i], a[j], b[j], b[i]))


def fused_double_siphon(g, p):
    # The annular lip of each half attaches to a shared midline. Internal
    # channels are only modeled to a short recess behind the visible openings.
    outer = []
    vertices = []
    faces = []
    arc = 20
    length = .186 * p["extension"]

    def ring(points):
        start = len(vertices)
        vertices.extend(points)
        return tuple(range(start, len(vertices)))

    for section in range(31):
        t = section / 30
        width = .022 * lerp(1., .80, t) * (1 + .036 * sin(tau * t * 7.4))
        height = .014 * lerp(1.05, .93, t) * (1 + .050 * sin(tau * t * 7.4 + .35))
        x = p["bend"] * t * t * .038
        z = lerp(-.006, length, t)
        outer.append(ring(V(x + width * sin(pi * i / arc), height * cos(pi * i / arc), z)
                          for i in range(2 * arc)))
    faces.append(tuple(reversed(outer[0])))
    for base, tip in zip(outer, outer[1:]):
        _bridge(faces, base, tip)
    upper, lower = (vertices[outer[-1][i]] for i in (0, arc))
    midline = ring(lower.lerp(upper, (i + 1) / 9) for i in range(8))
    for side in (1, -1):
        if side > 0:
            lip = outer[-1][:arc + 1] + midline
        else:
            lip = outer[-1][arc:] + outer[-1][:1] + tuple(reversed(midline))
        radius = .0067 if side > 0 else .0054
        socket = V(upper.x + side * .00825, 0, length)
        base = lip
        for shrink, depth in ((1.08, .0011), (.96, .00035), (.89, -.0027), (.83, -.016)):
            points = []
            for edge in lip:
                direction = (vertices[edge] - socket).normalized()
                points.append(socket + V(radius * shrink * direction.x,
                                         radius * shrink * 1.36 * direction.y, depth))
            inner = ring(points)
            _bridge(faces, base, inner)
            base = inner
        faces.append(base)
    # The outer loop proceeds clockwise when viewed from its openings.
    g.slot("sheath")
    g._add(vertices, [tuple(reversed(face)) for face in faces])


def _vertical_ring(y, radius, offset=0., tilt=0., sides=24):
    points = []
    for i in range(sides):
        angle = tau * i / sides
        x = radius * cos(angle)
        points.append(V(x, y + x * tilt, offset + radius * sin(angle) * .92))
    return points


def retractile_lamellate_rhinophore(g, p):
    g.slot("sheath")
    _closed_rings(g, [_vertical_ring(y, radius) for y, radius in (
        (-.004, .0087), (-.001, .0089), (.003, .0074), (.006, .0062),
        (.007, .0053), (.0059, .0047), (-.001, .00455), (-.003, .0021),
    )])
    deploy = p["extension"]
    g.slot("rhinophore")
    rings = [_vertical_ring(-.005, .0030)]
    rings.append(_vertical_ring(.005 * deploy - .006, .00305))
    for lamella in range(20):
        t = lamella / 20
        scale = (1.0 - .69 * t) * (.94 + .06 * cos(pi * t))
        for step, radius in ((.03, .0029), (.28, .00431), (.49, .00446), (.80, .00325)):
            y = .004 + .026 * (lamella + step) / 20
            y = (y + .006) * deploy - .006
            rings.append(_vertical_ring(y, radius * scale, offset=.0008 * t * t,
                                        tilt=.12 * deploy))
    rings.append(_vertical_ring(.037 * deploy - .006, .00115, offset=.00083))
    _closed_rings(g, rings)


def biramous_chaetal_parapodium(g, p):
    spread = p["spread"]
    for side in (1, -1):
        y = .010 * side * spread
        outer = .044 if side > 0 else .038
        g.slot("rami")
        g.loft([V(-.004, side * .002, 0), V(.012, y * .61, .0015),
                V(.031, y, .0028), V(outer, y * .96, .005)],
               [(.009, .0054), (.008, .006), (.006, .0040), (.0021, .0022)], sides=16)
        g.loft([V(.012, y * .69, -.004), V(.028, y * 1.40, -.003),
                V(outer * 1.24, y * 1.66, -.006)],
               [(.003, .0027), (.0032, .0035), (.00055, .00056)], sides=12)
        g.slot("chaetae")
        for index in range(10):
            s = index / 9
            seat = V(outer - .006 + .001 * s, y + side * .0017 * (s - .55), .001 + .008 * s)
            tip = seat + V(.016 + .010 * sin(pi * s), side * (.008 * s - .001), .014 * (s - .42))
            mid = seat.lerp(tip, .57) + UP * side * .0014
            g.loft([seat, mid, tip], [.00060, .00046, .00015], sides=8, density=2)


_SIZE_2 = {"size": (.65, 1.50, 1.)}
_PARTS_2 = [
    Part("distal_tentacle_club", "feeding", "Squid strike stalk with a broadened distal sucker club.",
         ["squid", "cephalopod", "tentacle", "club", "suckers"], {**_SIZE_2, "breadth": (.84, 1.22, 1.)},
         _sized(distal_tentacle_club), orient="native", host="body"),
    Part("mantle_ribbon_fin", "locomotion", "Cuttlefish lateral mantle ribbon with a continuous root and traveling wave.",
         ["cuttlefish", "cephalopod", "mantle", "fin", "wave"], {**_SIZE_2, "breadth": (.74, 1.28, 1.), "phase": (0., 1., .20)},
         _sized(mantle_ribbon_fin), orient="native", host="body"),
    Part("hinged_bivalve_valves", "aesthetics", "Paired scallop valves with a shared hinge, auricles and unequal depth.",
         ["scallop", "bivalve", "shell", "hinge", "valve"], {**_SIZE_2, "gape": (0., 95., 15.)},
         _sized(hinged_bivalve_valves), orient="native", host="body", symmetry="center"),
    Part("fused_double_siphon", "feeding", "Fused bivalve siphon ending in two separate ports and a shared bridge.",
         ["geoduck", "bivalve", "siphon", "intake", "excurrent"], {**_SIZE_2, "extension": (.56, 1.25, 1.), "bend": (-.65, .85, .26)},
         _sized(fused_double_siphon), orient="native", host="body", symmetry="center"),
    Part("retractile_lamellate_rhinophore", "sensory", "Retractile lamellate nudibranch sensory stalk in a raised sheath.",
         ["nudibranch", "rhinophore", "dorid", "lamellae", "sheath"], {**_SIZE_2, "extension": (.32, 1., 1.)},
         _sized(retractile_lamellate_rhinophore), orient="native", host="body"),
    Part("biramous_chaetal_parapodium", "locomotion", "Divided ragworm parapodium with two rami and separate chaetal fans.",
         ["annelid", "ragworm", "parapodium", "chaetae", "biramous"], {**_SIZE_2, "spread": (.78, 1.26, 1.)},
         _sized(biramous_chaetal_parapodium), orient="native", host="body"),
]


_TRAITS_2 = {
    "distal_tentacle_club": {
        "shape": "narrow strike stalk broadening into a flattened distal club",
        "construction": "deformable",
    },
    "mantle_ribbon_fin": {
        "shape": "long tapering mantle ribbon with a continuous lateral seam",
        "function": "swim",
        "construction": "deformable",
    },
    "hinged_bivalve_valves": {
        "shape": "opposed auriculate fan shells with an unequal bowl depth",
        "function": "protect",
    },
    "fused_double_siphon": {
        "shape": "shared muscular sheath with two recessed openings",
        "construction": "deformable",
    },
    "retractile_lamellate_rhinophore": {
        "shape": "tapered pleated sensory stem seated inside a round sheath",
        "construction": "deformable",
    },
    "biramous_chaetal_parapodium": {
        "shape": "two fleshy rami with separate terminal bristle fans",
        "function": "support",
        "construction": "deformable",
    },
}


# --------------------------------------------------------------------------
# Perforated shell, annelid fittings and exposed aquatic invertebrate surfaces
# --------------------------------------------------------------------------

def _thick_surface(g, upper, lower, surface_faces):
    """Connect opposed face sheets along their exposed outline and any holes."""
    count = len(upper)
    edge_uses = Counter(tuple(sorted((a, b))) for face in surface_faces
                        for a, b in zip(face, face[1:] + face[:1]))
    faces = list(surface_faces)
    faces.extend(tuple(count + index for index in reversed(face)) for face in surface_faces)
    for face in surface_faces:
        for a, b in zip(face, face[1:] + face[:1]):
            if edge_uses[tuple(sorted((a, b)))] == 1:
                faces.append((b, a, a + count, b + count))
    vertices = upper + lower
    volume = sum(vertices[a].dot(vertices[b].cross(vertices[c]))
                 for a, *tail in faces for b, c in zip(tail, tail[1:]))
    if volume < 0:
        faces = [tuple(reversed(face)) for face in faces]
    g._add(vertices, faces)


def perforated_shell_vent_row(g, p):
    vertices = []
    lower = []
    faces = []
    seen = {}
    # Build both shell skins around the same pore loops. Tile edges coincide
    # exactly so the vent section is a solid boundary with four through-holes.
    def vertex(x, z, lift=0.):
        key = (round(x, 9), round(z, 9))
        if key not in seen:
            seen[key] = len(vertices)
            curve = -p["curvature"] * (.26 * x + 3.5 * x * x + 1.3 * z * z)
            vertices.append(V(x, curve + lift, z))
            lower.append(V(x, curve - .0022 + .33 * lift, z))
        return seen[key]

    for pore, (start, end) in enumerate(zip((-.056, -.035, -.010, .017, .041, .061),
                                            (-.035, -.010, .017, .041, .061, .078))):
        center = (start + end) / 2
        base = None
        for radial, lift in ((1., 0.), (.76, .00055), (.48, .0024), (.36, .0017)):
            current = []
            for index in range(32):
                side, step = divmod(index, 8)
                t = step / 8
                edge_x, edge_z = ((1., lerp(-1., 1., t)), (lerp(1., -1., t), 1.),
                                  (-1., lerp(1., -1., t)), (lerp(-1., 1., t), -1.))[side]
                denominator = (edge_x**2 + edge_z**2) ** .5
                smoothing = 1. - smoothstep(.48, 1., radial)
                x = lerp(edge_x, edge_x / denominator, smoothing) * radial * .018
                z = center + lerp(edge_z, edge_z / denominator, smoothing) * radial * (end - start) / 2
                x += .002 * sin(18 * z) * (1 - radial)
                relief = lift * (1. if pore < 4 else .27)
                current.append(vertex(x, z, relief))
            if base is not None:
                faces.extend((base[i], base[(i + 1) % 32], current[(i + 1) % 32], current[i])
                             for i in range(32))
            base = current
        if pore > 3:
            faces.append(tuple(base))
    g.slot("shell")
    _thick_surface(g, vertices, lower, faces)


def stalked_tube_operculum(g, p):
    height = .016 * p["extension"]
    base = V(.0035 * p["extension"], height, 0)
    g.slot("peduncle")
    g.loft([V(0, -.002, 0), V(-.0015, height * .34, .0004), base],
           [.00105, .00093, .00135], sides=18)
    g.slot("stopper")
    rings = []
    for y, radius, relief in ((-.001, .0011, 0.), (0., .0016, 0.), (.0011, .0028, .06),
                              (.0023, .0045, .09), (.0034, .0057, .16), (.004, .0059, .21),
                              (.0040, .0055, .18), (.00335, .00455, .20), (.00245, .0032, .16),
                              (.00165, .00155, .06), (.00163, .00055, 0.)):
        ring = []
        for column in range(144):
            angle = tau * column / 144
            serration = (.5 + .5 * cos(36 * angle)) ** 1.25
            r = radius * p["rim"] * (1. - relief * .19 + relief * .24 * serration)
            ring.append(base + V(r * cos(angle), y + relief * .0018 * serration, r * sin(angle)))
        rings.append(ring)
    _closed_rings(g, rings)


def bifid_proboscis_gutter(g, p):
    upper = []
    lower = []
    index_by_station = {}
    faces = []
    split = 23
    for side in (1, -1):
        grid = []
        for station in range(43):
            t = station / 42
            row = []
            for column in range(15):
                across = column / 14
                seam = station <= split and column == 0
                key = (station, column, 0 if seam else side)
                if key not in index_by_station:
                    index_by_station[key] = len(upper)
                    z = lerp(-.006, .169, t)
                    crest = smoothstep(.45, .69, t)
                    flare = crest * (.013 + .020 * sin(pi * max(0., (t - .45) / .55)))
                    split_extent = .031 * smoothstep(split / 42, .83, t) * p["splay"]
                    width = lerp(.005, flare, crest) * (1. - .96 * smoothstep(.83, 1., t))
                    x = side * (split_extent + width * across)
                    z -= .019 * (split_extent / .031) ** 1.4
                    base_y = .010 * t**2 + .006 * crest * across**2
                    wall = .0012 + .0016 * (1 - across**2) * (1. - .76 * crest)
                    gutter_line = lerp(.87, .51, crest)
                    trough = .0016 * exp(-((across - gutter_line) / .18) ** 2) * (1 - .83 * smoothstep(.92, 1., t))
                    upper.append(V(x, base_y + wall, z))
                    lower.append(V(x, base_y - wall + trough, z))
                row.append(index_by_station[key])
            grid.append(row)
        for base, tip in zip(grid, grid[1:]):
            for column in range(14):
                face = (base[column], tip[column], tip[column + 1], base[column + 1])
                faces.append(face if side > 0 else tuple(reversed(face)))
    g.slot("proboscis")
    _thick_surface(g, upper, lower, faces)


def septate_coral_polyp_cup(g, p):
    rings = []
    sections = (
        (.008, -.002, 0.), (.011, 0., 0.), (.012, .003, 0.), (.011, .006, 0.),
        (.015, .011, 0.), (.019, .018, 0.), (.021, .023, 0.), (.0213, .025, 0.),
        (.0201, .0253, .0003), (.0189, .0257, .0027), (.0181, .0247, .0056),
        (.0173, .0220, .0120), (.0160, .0169, .0110), (.0133, .011, .0093),
        (.0086, .0067, .0068), (.0046, .0065, .0020), (.0019, .0088, .0004),
    )
    for radius, height, reach in sections:
        ring = []
        for index in range(288):
            theta = tau * index / 288
            stripe = (.5 + .5 * cos(48 * theta)) ** 8
            cycle = .68 + .21 * cos(24 * theta) + .10 * cos(12 * theta)
            outside = 1. - smoothstep(.0001, .001, reach)
            r = radius * (1. + .019 * cos(48 * theta) * outside)
            r -= p["septa"] * reach * cycle * stripe
            y = height + .00035 * cos(3 * theta) + .00064 * stripe * smoothstep(.002, .007, reach)
            ring.append(V(1.10 * r * cos(theta), y, r * sin(theta)))
        rings.append(ring)
    g.slot("corallite")
    _closed_rings(g, rings)


def sheathed_tentacle_with_tentilla(g, p):
    rings = []
    for z, radius in ((-.004, .0034), (-.0027, .0037), (0., .0033), (.0014, .0026),
                      (.0017, .0017), (.0011, .00125), (-.0027, .00105), (-.003, .00072)):
        rings.append([V(radius * cos(a), radius * .86 * sin(a), z)
                      for a in (tau * i / 24 for i in range(24))])
    g.slot("sheath_margin")
    _closed_rings(g, rings)

    out = p["extension"]

    def center(t):
        return V(.022 * (1 - cos(.85 * pi * t)) + .012 * t, .013 * sin(pi * t), lerp(-.002, .153, t) * out)

    g.slot("tentacle")
    steps = [i / 12 for i in range(13)]
    g.loft([center(t) for t in steps],
           [lerp(.0010, .00017, t) for t in steps], sides=12, density=2)
    g.slot("tentilla")
    for row in range(23):
        t = .115 + .036 * row
        seat = center(t)
        tangent = (center(t + .02) - seat).normalized()
        seat += tangent * .00025
        length = out * (.005 + .026 * sin(pi * t) ** 1.2)
        reach = V(.48, -.82, 0) * length
        base = seat.lerp(center(t - .015), .15)
        g.loft([base, seat + .48 * reach, seat + reach + tangent * (.35 * length)],
               [.00044 * (1. - .58 * t), .00030 * (1. - .55 * t), .00010],
               sides=8, up=RIGHT, density=3)


_PARTS_3 = [
    Part("perforated_shell_vent_row", "aesthetics", "Curved abalone shell sector with a line of open and sealed vent collars.",
         ["abalone", "shell", "gill", "vent", "aperture"], {**_SIZE_2, "curvature": (.65, 1.45, 1.)},
         _sized(perforated_shell_vent_row), orient="native", host="body"),
    Part("stalked_tube_operculum", "aesthetics", "Stalk-borne serrated funnel that seats against a tubeworm tube opening.",
         ["serpulid", "tubeworm", "operculum", "closure", "peduncle"], {**_SIZE_2, "extension": (.43, 1.13, 1.), "rim": (.80, 1.24, 1.)},
         _sized(stalked_tube_operculum), orient="native", host="body"),
    Part("bifid_proboscis_gutter", "feeding", "Spoon-worm proboscis with a forked distal ribbon and surface particle grooves.",
         ["spoon worm", "echiurid", "bonellia", "proboscis", "gutter"], {**_SIZE_2, "splay": (.70, 1.32, 1.)},
         _sized(bifid_proboscis_gutter), orient="native", host="body", symmetry="center"),
    Part("septate_coral_polyp_cup", "aesthetics", "Cup coral skeleton with a thick wall and inward radial septa.",
         ["coral", "corallite", "septa", "polyp", "cup"], {**_SIZE_2, "septa": (.68, 1.18, 1.)},
         _sized(septate_coral_polyp_cup), orient="native", host="body", symmetry="center"),
    Part("sheathed_tentacle_with_tentilla", "feeding", "Comb jelly sheath outlet supporting a fine filament with a row of tentilla.",
         ["ctenophore", "comb jelly", "sea gooseberry", "sheath", "tentilla"], {**_SIZE_2, "extension": (.60, 1.25, 1.)},
         _sized(sheathed_tentacle_with_tentilla), orient="native", host="body"),
]

_TRAITS_3 = {
    "perforated_shell_vent_row": {"shape": "curved shell band with capped and open raised pores", "function": "breathe"},
    "stalked_tube_operculum": {"shape": "annulated funnel plug carried on a curved peduncle", "function": "protect",
                              "regions": {"peduncle": "deformable", "stopper": "rigid"}},
    "bifid_proboscis_gutter": {"shape": "forked ribbon with marginal feeding grooves", "construction": "deformable"},
    "septate_coral_polyp_cup": {"shape": "deep cup with inward radial septa on an attachment base", "function": "protect"},
    "sheathed_tentacle_with_tentilla": {"shape": "threadlike tentacle with lateral branches emerging from a sheath collar",
                                      "construction": "deformable"},
}


# --------------------------------------------------------------------------
# Swimming, suspension-feeding and support parts for marine invertebrates
# --------------------------------------------------------------------------

def pedal_swimming_wings(g, p):
    # Authored starboard, with the stroke moving about the short +Z root axis.
    rotation = rot(BACK, radians(p["stroke"]))
    sections = (
        (-.003, -.002, .0065, .0027), (0., -.002, .0080, .0025),
        (.004, -.002, .0102, .0015), (.009, -.003, .0128, .0011),
        (.015, -.004, .0118, .00092), (.021, -.005, .0090, .00073),
        (.027, -.006, .0053, .00054), (.031, -.005, .0014, .00040),
        (.032, -.005, .0004, .00025),
    )
    rings = []
    for x, center, chord, thickness in sections:
        ratio = max(0., x / .032)
        local_pitch = rot(RIGHT, radians(24 * ratio * p["twist"]))
        ring = []
        for index in range(28):
            theta = tau * index / 28
            z = chord * cos(theta)
            y = thickness * sin(theta) + .15 * chord * sin(theta)**2
            cross = local_pitch @ V(0, y, z)
            point = V(x, ratio**2 * .005 * p["twist"], center) + cross
            ring.append(rotation @ point)
        rings.append(ring)
    g.slot("paddle")
    _closed_rings(g, rings)


def dendritic_oral_collecting_tentacle(g, p):
    spread = p["spread"]
    curl = 1 - spread

    def stem(t):
        return V(.031 * curl * t**2, lerp(-.006, .086, t) - .034 * curl * t**2, .009 * t**2)

    g.slot("stem")
    stations = (0., .15, .36, .60, .80, 1.)
    g.loft([stem(t) for t in stations],
           [.0046, .0042, .0037, .0032, .0022, .0011], sides=18, up=RIGHT)

    g.slot("branches")
    for index in range(11):
        t = .39 + .055 * index
        seat = stem(t)
        theta = index * 2.399
        radial = V(cos(theta), 0., sin(theta))
        tangent = UP.cross(radial)
        radius = (.023 + .019 * sin(pi * (index + .60) / 12) ** .85) * (.38 + .62 * spread)
        reach = radial * radius + UP * (.013 + .031 * curl)
        center = seat + .52 * reach
        tip = seat + reach + tangent * .0031
        g.loft([seat, center, tip], [.0020, .00155, .00053], sides=10, up=UP, density=3)
        for leaflet in range(5):
            amount = .30 + .135 * leaflet
            root = seat.lerp(tip, amount) - tangent * .0007
            side = 1 if leaflet % 2 else -1
            fork = tangent * (.009 + .005 * sin(pi * amount)) * spread * side
            fork += UP * (.010 + .005 * curl) + radial * .004
            g.loft([root, root + fork * .53, root + fork],
                   [.00104, .00074, .00038], sides=8, up=radial, density=2)
            for terminal in (-1, 1):
                joint = root + fork * (.58 if terminal > 0 else .72)
                twig = UP * .005 + radial * (.0025 * terminal) + fork * .22
                g.loft([joint, joint + twig * .55, joint + twig],
                       [.00048, .00038, .00025], sides=6, up=radial, density=2)


def crinoid_pinnulate_arm(g, p):
    def center(t):
        turn = p["curl"] * t * t
        return V(.028 * turn, .054 * turn, -.004 + .153 * t - .052 * turn)

    g.slot("arm")
    rings = []
    for station in range(85):
        t = station / 84
        point = center(t)
        vertical = (center(t + .002) - point).normalized().cross(RIGHT)
        width = lerp(.0069, .0030, t) - .00042 * cos(tau * 14 * t)
        depth = lerp(.0057, .0024, t)
        ring = []
        for index in range(36):
            angle = tau * index / 36
            groove = .0016 * max(0., cos(angle)) ** 42 * (1. - .60 * t)
            ring.append(point + RIGHT * (width * sin(angle)) + vertical * (depth * cos(angle) - groove))
        rings.append(ring)
    _closed_rings(g, rings)

    g.slot("pinnules")
    for index in range(18):
        t = .09 + .045 * index
        side = -1 if index % 2 else 1
        root = center(t) + V(side * lerp(.0051, .0023, t), .0017, 0)
        tangent = (center(t + .015) - center(t)).normalized()
        extent = lerp(.034, .017, t) * (.76 + .24 * sin(pi * t))
        lateral = V(side * extent, .14 * extent, 0)
        along = tangent * (extent * (.42 + .23 * p["curl"]))
        positions = [root + (lateral * s + along * s * s) for s in (0., .15, .32, .53, .74, 1.)]
        g.loft(positions, [.00185, .00162, .00134, .00109, .00074, .00024],
               sides=12, up=UP, density=2)


def ophiuroid_jointed_arm(g, p):
    turn = radians(p["bend"])
    length = .152

    def center(t):
        angle = turn * t
        if abs(turn) < 1e-6:
            return V(0, .002 * t**2, length * t - .004)
        return V(length * (1 - cos(angle)) / turn, .002 * t**2, length * sin(angle) / turn - .004)

    g.slot("joint_tissue")
    g.loft([center(i / 15) for i in range(16)],
           [(.0053 - .0031 * i / 15, .0048 - .0029 * i / 15) for i in range(16)],
           sides=20, up=UP, density=2)
    for index in range(15):
        t = (index + .40) / 15
        station = center(t)
        advance = (center(t + .03) - station).normalized()
        lateral = UP.cross(advance)
        thickness = lerp(.0062, .0028, t)
        g.slot("plates")
        g.loft([center(t - .025), station + UP * (.25 * thickness), center(t + .027)],
               [(thickness * .73, thickness * .76), (thickness * .85, thickness * .88),
                (thickness * .68, thickness * .71)], sides=14, up=UP, density=2)
        for side in (1, -1):
            wall = station + lateral * (side * thickness * .59)
            g.loft([wall - advance * .0034, wall, wall + advance * .0037],
                   [(thickness * .26, thickness * .50), (thickness * .35, thickness * .67),
                    (thickness * .23, thickness * .49)], sides=10, up=UP, density=2)
            g.slot("spines")
            for row in range(5):
                theta = radians(-28 + row * 19)
                span = thickness * lerp(1.07, 2.17, row / 4)
                root = wall + lateral * (side * thickness * .28) + UP * (thickness * (-.5 + .245 * row))
                ray = side * cos(theta) * lateral + sin(theta) * UP + advance * .55
                g.loft([root, root + ray * span * .53, root + ray * span],
                       [thickness * .095, thickness * .071, thickness * .029],
                       sides=8, up=UP, density=1)
            g.slot("plates")


_FLOAT_SECTIONS = (
    (-.109, .002, .002, .004, 0.), (-.099, .011, .009, .007, .002),
    (-.083, .022, .017, .007, .014), (-.052, .028, .025, .007, .030),
    (-.012, .031, .030, .008, .039), (.035, .029, .032, .008, .040),
    (.076, .024, .028, .011, .034), (.102, .014, .018, .013, .023),
    (.115, .006, .009, .013, .007), (.120, .001, .003, .013, 0.),
)
_FLOAT_PROFILE = PchipInterpolator([s[0] for s in _FLOAT_SECTIONS], [s[1:] for s in _FLOAT_SECTIONS])


def surface_float_sail(g, p):
    rings = []
    for row in range(71):
        z = lerp(-.109, .120, row / 70)
        width, height, lift, sail = _FLOAT_PROFILE(z)
        ring = []
        for index in range(56):
            a = -pi + tau * index / 56
            sail_ridge = exp(-(a / .25) ** 2) * sail * p["rise"]
            lateral = .016 * p["lean"] * (sail_ridge / .040)
            pleat = 1 + .068 * sin(226 * z) + .036 * sin(443 * z + .5)
            y = float(lift + height * cos(a) + sail_ridge * pleat)
            x = float(width * sin(a) + lateral)
            ring.append(V(x, y, z))
        rings.append(ring)
    g.slot("float")
    _closed_rings(g, rings)


_PARTS_4 = [
    Part("pedal_swimming_wings", "locomotion", "A sea-angel pedal wing with a fleshy root and twistable paddle.",
         ["sea angel", "clione", "pteropod", "parapodium", "paddle"], {**_SIZE_2, "stroke": (-54., 54., 13.), "twist": (-1., 1., .34)},
         _sized(pedal_swimming_wings), orient="native", host="body"),
    Part("dendritic_oral_collecting_tentacle", "feeding", "A sea cucumber oral collecting tentacle with branching distal fronds.",
         ["sea cucumber", "cucumaria", "oral", "dendritic", "collector"], {**_SIZE_2, "spread": (.27, 1., 1.)},
         _sized(dendritic_oral_collecting_tentacle), orient="native", host="body"),
    Part("crinoid_pinnulate_arm", "feeding", "A crinoid arm segment with alternating pinnules and a shallow open food groove.",
         ["crinoid", "feather star", "pinnule", "ambulacral groove"], {**_SIZE_2, "curl": (0., 1., .36)},
         _sized(crinoid_pinnulate_arm), orient="native", host="body"),
    Part("ophiuroid_jointed_arm", "locomotion", "A brittle star arm with repeating plates and lateral spine combs.",
         ["brittle star", "ophiuroid", "spined arm", "skeletal segments"], {**_SIZE_2, "bend": (-98., 98., 29.)},
         _sized(ophiuroid_jointed_arm), orient="native", host="body"),
    Part("surface_float_sail", "locomotion", "A man o' war float with an elongated buoyant envelope and integrated crest.",
         ["siphonophore", "physalia", "float", "sail", "pneumatophore"], {**_SIZE_2, "rise": (.50, 1.24, 1.), "lean": (-1., 1., .35)},
         _sized(surface_float_sail), orient="native", host="body", symmetry="center"),
]

_TRAITS_4 = {
    "pedal_swimming_wings": {"shape": "soft distal paddle with a short fleshy root", "function": "swim", "construction": "deformable"},
    "dendritic_oral_collecting_tentacle": {"shape": "soft stalk with a dendritic bouquet of collecting fronds", "construction": "deformable"},
    "crinoid_pinnulate_arm": {"shape": "segmented open-groove feeding arm with alternate pinnules", "construction": "deformable"},
    "ophiuroid_jointed_arm": {"shape": "lateral spine combs on short skeletal sections", "function": "support",
                              "regions": {"joint_tissue": "deformable", "plates": "rigid", "spines": "rigid"}},
    "surface_float_sail": {"shape": "elongated buoyant envelope with a longitudinal dorsal sail", "construction": "deformable"},
}


# --------------------------------------------------------------------------
# Invertebrate anchor, closure, aperture and sensory-margin anatomy
# --------------------------------------------------------------------------

def _closed_band(g, rings):
    """Join a closed sequence of circular sections without capping the bore."""
    count = len(rings)
    sides = len(rings[0])
    vertices = [vertex for ring in rings for vertex in ring]
    faces = [(i * sides + j, i * sides + (j + 1) % sides, (i + 1) % count * sides + (j + 1) % sides,
              (i + 1) % count * sides + j) for i in range(count) for j in range(sides)]
    volume = sum(vertices[a].dot(vertices[b].cross(vertices[c]) + vertices[c].cross(vertices[d]))
                 for a, b, c, d in faces)
    if volume < 0:
        faces = [tuple(reversed(face)) for face in faces]
    g._add(vertices, faces)


def expandable_burrowing_foot_wedge(g, p):
    extension, dilation = p["extension"], p["dilation"]
    sections = (
        (-.005, .0036, .0067, 0., 0.), (0., .0042, .0071, 0., 0.),
        (.012, .0039, .0074, .0006, 0.), (.029, .0039, .0066, .0013, .03),
        (.048, .0039, .0072, .0017, .18), (.062, .0040, .0080, .0027, .70),
        (.073, .0038, .0070, .0032, 1.), (.081, .0030, .0046, .0027, .74),
        (.085, .0013, .0016, .0021, .25), (.086, .0006, .0008, .0019, .09),
    )
    rings = []
    for z, width, height, rise, swell in sections:
        z = min(z, 0) + max(z, 0) * extension
        shape_x = width + .0064 * dilation * swell
        shape_y = height + .0102 * dilation * swell
        ring = []
        for index in range(28):
            angle = tau * index / 28
            y = rise + shape_y * sin(angle)
            x = shape_x * cos(angle) * (1 - .12 * sin(angle))
            ring.append(V(x, y, z + .0039 * swell * sin(angle)))
        rings.append(ring)
    g.slot("foot")
    _closed_rings(g, rings)


def foot_carried_shell_operculum(g, p):
    # The convex outer face points along +Y. A shallow off-axis spiral on
    # the otherwise flatter side represents growth of the opercular plate.
    tilt = rot(RIGHT, radians(p["withdrawal"] * -41))
    offset = V(0, -.0022 * p["withdrawal"], -.005 * p["withdrawal"])
    rings = []
    for outer, steps in ((False, range(1, 18)), (True, range(17, 0, -1))):
        for step in steps:
            radius = sin(pi * step / 34)
            ring = []
            for index in range(72):
                angle = tau * index / 72
                x = radius * .019 * sin(angle) * (1 + .12 * cos(angle))
                z = radius * .024 * cos(angle) - .0032 * radius * sin(angle)**2
                crown = .0078 * (1 - radius**2) ** .81
                spiral = .00038 * sin(13 * pi * radius - angle) * radius * (1 - radius)
                y = (.0011 + crown if outer else -.0011 - .0005 * (1 - radius) + spiral)
                ring.append(offset + tilt @ V(x, y, z))
            rings.append(ring)
    g.slot("calcified_plate")
    _closed_rings(g, rings)

    g.slot("soft_seat")
    g.loft([V(0, -.006, -.011), V(0, -.0036, -.004), offset + tilt @ V(0, -.0016, 0)],
           [(.0054, .0017), (.0092, .0018), (.0114, .0010)], sides=24,
           up=UP, density=3)


def segmented_grasping_cirrus(g, p):
    start = V(0, 0, -.002)
    advance = .050
    turn = radians(lerp(44, 258, p["grip"]))

    def position(t):
        theta = turn * t
        return start + V(.0028 * sin(pi * t), -advance * (1 - cos(theta)) / turn, advance * sin(theta) / turn)

    g.slot("joints")
    steps = [i / 24 for i in range(25)]
    g.loft([position(t) for t in steps], [lerp(.00115, .00052, t) for t in steps],
           sides=12, up=RIGHT, density=1)
    g.slot("ossicles")
    for i in range(20):
        t = (i + .50) / 21.5
        waist = lerp(.00185, .00090, t)
        g.loft([position(t - .020), position(t), position(t + .020)],
               [(waist * .82, waist * .83), (waist, waist), (waist * .83, waist * .78)],
               sides=12, up=RIGHT, density=2)

    g.slot("contact")
    root = position(.925)
    tangent = (position(.965) - root).normalized()
    inward = tangent.cross(RIGHT).normalized()
    g.loft([root, position(.97), position(1.012) - inward * .0019,
            position(1.016) - inward * .0041],
           [.00105, .00104, .00074, .00018], sides=12, up=inward, density=4)
    g.loft([position(.892), position(.908) - inward * .0015,
            position(.918) - inward * .00225],
           [.00064, .00052, .00014], sides=10, up=RIGHT, density=3)


def subumbrella_velarial_shelf(g, p):
    rings = []
    contraction, bias = p["contraction"], p["bias"]
    for section, y_offset in ((0, .006), (.12, .003), (.34, .0015), (.61, .0011), (.87, .00065),
                              (1., .00035), (1., -.0005), (.86, -.00062), (.55, -.001), (.20, -.0016),
                              (0, -.0027), (0, .0010)):
        ring = []
        for i in range(120):
            angle = tau * i / 120
            x, z = cos(angle), sin(angle)
            box = .036 / (abs(x)**6 + abs(z)**6) ** (1 / 6)
            sector = 1 + .060 * cos(4 * angle) + .15 * bias * contraction * cos(angle - pi / 4)
            inner = lerp(.026, .014, contraction) * sector
            rim_radius = lerp(box, inner, section)
            lateral = bias * contraction * .0074 * section
            rib = .0037 * max(0., cos(4 * angle)) ** 13 * sin(pi * section)
            y = y_offset - (.001 + .008 * contraction) * section**1.8 + rib
            ring.append(V(x * rim_radius + lateral, y, z * rim_radius + lateral * .67))
        rings.append(ring)
    g.slot("shelf")
    _closed_band(g, rings)


def folded_anterior_pseudotentacles(g, p):
    rings = []
    for row in range(77):
        transverse = lerp(-1., 1., row / 76)
        x = .026 * transverse
        span = .026 * (1 - .94 * abs(transverse)**4)
        peaks = exp(-((x + .0109) / .0034) ** 2) + exp(-((x - .0106) / .0032) ** 2)
        fold = .015 * p["rise"] * peaks
        ring = []
        for column in range(48):
            angle = tau * column / 48
            edge = max(0., cos(angle)) ** 6
            z = -.006 + span * cos(angle) + .11 * fold * edge
            y = .00175 * sin(angle) * (1 - .81 * abs(transverse)**6)
            y += fold * edge
            ring.append(V(x, y, z))
        rings.append(ring)
    g.slot("folded_sheet")
    _closed_rings(g, rings)


def barrel_osculum_funnel(g, p):
    # Annular top collar exposing the tapered cavity, cut off at a local
    # transverse seat below the lip. The complete sponge body is out of scope.
    rings = []
    sections = (
        (.122, -.087, 1.0), (.133, -.064, 1.0), (.139, -.046, 1.0), (.142, -.025, 1.0),
        (.141, -.010, 1.0), (.138, -.001, .94), (.132, .008, .80), (.125, .010, .63),
        (.118, .006, .34), (.111, -.005, .14), (.107, -.024, .10), (.101, -.043, .07),
        (.088, -.067, .04), (.077, -.086, .02), (.089, -.089, .19), (.109, -.089, .48),
    )
    for radius, height, relief in sections:
        ring = []
        for i in range(128):
            angle = tau * i / 128
            drift = .050 * cos(3 * angle + .7) + .038 * sin(2 * angle - .45)
            texture = .0032 * cos(20 * angle + 13 * height) + .0023 * sin(27 * angle - 44 * height)
            web = (1 - relief) * (p["bore"] - 1) * .085
            r = radius * (1 + drift) + relief * texture + web
            y = height + (.0036 * sin(7 * angle) + .0034 * cos(4 * angle + .45)) * smoothstep(-.088, -.009, height)
            ring.append(V(r * cos(angle), y, r * sin(angle) * .90))
        rings.append(ring)
    g.slot("osculum_wall")
    _closed_band(g, rings)


_PARTS_5 = [
    Part("expandable_burrowing_foot_wedge", "locomotion", "Razor clam foot with a narrow root and a dilatable terminal anchor.",
         ["bivalve", "razor clam", "burrowing", "foot", "anchor"], {**_SIZE_2, "extension": (.52, 1.18, 1.), "dilation": (0., 1., .55)},
         _sized(expandable_burrowing_foot_wedge), orient="native", host="body", symmetry="center"),
    Part("foot_carried_shell_operculum", "aesthetics", "A convex gastropod closure plate seated on a flexible local foot pad.",
         ["gastropod", "turban snail", "operculum", "shell", "closure"], {**_SIZE_2, "withdrawal": (0., 1., .32)},
         _sized(foot_carried_shell_operculum), orient="native", host="body", symmetry="center"),
    Part("segmented_grasping_cirrus", "manipulation", "A crinoid cirrus with a short ossicle chain and a terminal contact hook.",
         ["feather star", "crinoid", "cirrus", "cirral", "hook", "grasp"], {**_SIZE_2, "grip": (0., 1., .58)},
         _sized(segmented_grasping_cirrus), orient="native", host="body"),
    Part("subumbrella_velarial_shelf", "locomotion", "Box jellyfish velarium with a four-cornered seat and deformable central aperture.",
         ["box jellyfish", "cubomedusa", "velarium", "bell", "jet"], {**_SIZE_2, "contraction": (0., 1., .46), "bias": (-1., 1., .3)},
         _sized(subumbrella_velarial_shelf), orient="native", host="body", symmetry="center"),
    Part("folded_anterior_pseudotentacles", "sensory", "Two sensory points raised from one continuous flatworm margin.",
         ["flatworm", "polyclad", "pseudotentacle", "fold", "sheet"], {**_SIZE_2, "rise": (.53, 1.24, 1.)},
         _sized(folded_anterior_pseudotentacles), orient="native", host="body", symmetry="center"),
    Part("barrel_osculum_funnel", "aesthetics", "A sponge's uneven terminal rim and open thick-walled osculum sector.",
         ["sponge", "poriferan", "barrel sponge", "osculum", "cavity"], {**_SIZE_2, "bore": (.84, 1.14, 1.)},
         _sized(barrel_osculum_funnel), orient="native", host="body", symmetry="center"),
]

_TRAITS_5 = {
    "expandable_burrowing_foot_wedge": {"shape": "narrow pedal wedge with a distally swollen sediment anchor", "construction": "deformable"},
    "foot_carried_shell_operculum": {"shape": "convex oval plate carried on a soft foot seat", "function": "protect",
                                    "regions": {"soft_seat": "deformable", "calcified_plate": "rigid"}},
    "segmented_grasping_cirrus": {"shape": "serial short segments with an opposed terminal hooking pair",
                                  "regions": {"joints": "deformable", "ossicles": "rigid", "contact": "rigid"}},
    "subumbrella_velarial_shelf": {"shape": "inward bell shelf with a steerable aperture", "function": "swim", "construction": "deformable"},
    "folded_anterior_pseudotentacles": {"shape": "two triangular raised folds on a continuous sheet margin", "construction": "deformable"},
    "barrel_osculum_funnel": {"shape": "wide irregular terminal rim around a tapered shallow cavity", "construction": "deformable"},
}


# --------------------------------------------------------------------------
# Local branching and external attachment anatomy in +Y-up part coordinates
# --------------------------------------------------------------------------

def recursive_basket_arm_fork(g, p):
    vertices = []
    faces = []
    sides = 24
    half = sides // 2

    def indexed(points):
        start = len(vertices)
        vertices.extend(points)
        return tuple(range(start, len(vertices)))

    def bridge(before, after):
        for j in range(sides):
            k = (j + 1) % sides
            faces.append((before[j], before[k], after[k], after[j]))

    def section(center, yaw, radius):
        side = V(cos(yaw), 0, -sin(yaw))
        return indexed(center + radius * (side * sin(tau * j / sides) + UP * .83 * cos(tau * j / sides))
                       for j in range(sides))

    def axial(center, yaw, length, radius, depth, before):
        # The first two generations branch at a real shared seam. Radius
        # rolls over each arm station to show the unit boundaries along it.
        for station in range(1, 18):
            t = station / 17
            bearing = yaw + p["curl"] * t * t * (.92 if depth == 0 else .30)
            direction = V(sin(yaw + (bearing - yaw) * .5), .25 * p["curl"] * t, cos(yaw + (bearing - yaw) * .5))
            point = center + length * t * direction
            taper = lerp(1., .32 if depth == 0 else .87, t)
            width = radius * taper * (1 + .055 * cos(tau * 5 * t))
            after = section(point, bearing, width)
            bridge(before, after)
            before = after
        if depth == 0:
            faces.append(before)
            return
        middle = indexed(vertices[before[half]].lerp(vertices[before[0]], i / half) for i in range(1, half))
        lips = (before[:half + 1] + middle, before[:1] + tuple(reversed(middle)) + before[half:])
        for sign, rim in zip((1, -1), lips):
            daughter_yaw = bearing + sign * p["spread"] * lerp(.85, .59, depth / 2)
            axis = V(sin(daughter_yaw), 0, cos(daughter_yaw))
            sideways = V(cos(bearing), 0, -sin(bearing))
            daughter_root = point + sign * sideways * width * .52
            daughter_r = width * .58
            child = daughter_root + axis * (.94 * width)
            first = section(child, daughter_yaw, daughter_r)
            bridge(rim, first)
            axial(child, daughter_yaw, length * (.90 if sign > 0 else 1.03),
                  daughter_r, depth - 1, first)

    root = V(0, .001, -.005)
    first = section(root, 0., .0058)
    faces.append(tuple(reversed(first)))
    axial(root, 0., .041, .0058, 2, first)
    g.slot("arm_network")
    # The cross-sections were authored clockwise looking from a branch tip.
    g._add(vertices, [tuple(reversed(face)) for face in faces])


def byssal_tether_fan(g, p):
    g.slot("root_bundle")
    g.oval(V(0, .001, 0), (.0073, .0053, .0045), segs=20, rings=12)
    for index in range(19):
        fraction = index / 18
        angle = lerp(-1.27, 1.69, fraction)
        radial = V(sin(angle), 0, cos(angle))
        tangent = UP.cross(radial)
        length = (.041 + .022 * (.5 + .5 * sin(index * 2.16))) * p["spread"]
        root = radial * (.0025 + .0010 * sin(index * 1.75)) + UP * .0013
        tip = radial * length - UP * (.025 + .0038 * sin(index * 1.49))
        tip += tangent * (.006 * sin(2.02 * index))
        mid = root.lerp(tip, .61)
        mid -= UP * min(.0094, .81 * (mid.y - tip.y)) * p["slack"]
        mid += tangent * (.005 * sin(index * 2.11) * p["slack"])
        g.slot("threads")
        g.loft([root, root.lerp(mid, .42), mid, tip + UP * .00042],
               [.00085, .00065, .00052, .00061], sides=10, up=UP, density=3)
        g.slot("plaques")
        g.oval(tip, (.0036, .00052, .0028), segs=16, rings=8)


def stalked_dorsal_elytral_scale(g, p):
    g.slot("stalk")
    attachment = .0055 + p["vault"] * .00605
    g.loft([V(0, -.006, 0), V(.0005, 0, -.0006), V(.0013, .0048, -.0017),
            V(.0014, attachment, -.0018)],
           [(.0038, .0031), (.0031, .0028), (.0043, .0034), (.0034, .0026)],
           sides=18, up=RIGHT, density=3)
    g.slot("scale")
    rings = []
    for above, levels in ((False, range(1, 19)), (True, range(18, 0, -1))):
        for level in levels:
            radius = sin(pi * level / 36)
            ring = []
            for index in range(100):
                theta = tau * index / 100
                uneven = 1. + .078 * cos(theta) + .062 * sin(3 * theta + .2)
                notch = .91 + .09 * (1 - exp(-((cos(theta) - .20) / .18) ** 2))
                x = .010 + .027 * radius * uneven * sin(theta) * notch
                z = -.005 + .028 * radius * uneven * cos(theta) * (1 - .13 * sin(theta))
                y = .0063 - .002 * radius**2 + p["vault"] * .007 * (1 - radius**2)
                y += (.00076 if above else -.00064)
                if above:
                    relief = .00041 * max(0., cos(23 * theta + 3 * radius)) ** 5
                    y += relief * sin(39 * radius)**2 * radius * (1 - radius**3)
                ring.append(V(x, y, z))
            rings.append(ring)
    _closed_rings(g, rings)


def cubomedusan_tentacle_pedalium(g, p):
    g.slot("palm")
    g.loft([V(0, 0, -.003), V(.0011, 0, .003), V(.0027, -.0008, .009),
            V(.007, -.0017, .014), V(.010, -.0028, .016)],
           [(.0034, .0016), (.0048, .0017), (.0049, .00135),
            (.0034, .00110), (.0022, .00079)], sides=22, up=UP, density=4)
    g.slot("pedal_fingers")
    for i in range(7):
        s = i / 6
        root = V(.0025 + .006 * s, -.0008 - .0015 * s, .0057 + .0080 * s)
        cross = p["spread"] * (.0037 + .0080 * sin(pi * s) ** .82)
        side = 1 if i % 2 else -1
        middle = root + V(side * cross * .56, -.0006, .0035 + .0015 * s)
        tip = root + V(side * cross, -.0012, .006 + .0014 * (1 - s))
        g.loft([root, middle, tip, tip + V(.00025 * side, -.0002, .0015)],
               [(.00160, .0010), (.00137, .00078), (.00106, .00063), (.00068, .00054)],
               sides=14, up=UP, density=3)


def valve_foramen_pedicle(g, p):
    g.slot("incomplete_foramen")
    rings = []
    for i in range(61):
        angle = lerp(.60, tau - .60, i / 60)
        cut_ends = .58 + .42 * sin(pi * i / 60)**.35
        corrugation = .00024 * cos(21 * angle)
        normal = V(sin(angle), cos(angle), 0)
        center = .0075 * normal + V(0, 0, -.00060 * cos(angle))
        ring = []
        for j in range(20):
            r = tau * j / 20
            width = (.0030 + corrugation) * cut_ends
            ring.append(center + normal * width * cos(r) + V(0, 0, (.0014 + .00018 * cos(angle)) * sin(r)))
        rings.append(ring)
    _closed_rings(g, rings)
    g.slot("pedicle")
    b = p["bend"]
    g.loft([V(0, 0, -.006), V(0, 0, .002), V(.0036 * b, .0011, .008),
            V(.0084 * b, .0022, .013), V(.012 * b, .0032, .017), V(.014 * b, .0037, .0181)],
           [(.0032, .0032), (.0035, .0034), (.0030, .0029),
            (.0025, .00247), (.0031, .0028), (.0036, .0034)], sides=22, up=UP, density=3)


_PARTS_6 = [
    Part("recursive_basket_arm_fork", "feeding", "One basket-star arm with shared skeletal bifurcations and four curling ends.",
         ["basket star", "ophiuroid", "arm fork", "bifurcation"], {**_SIZE_2, "spread": (.82, 1.43, 1.), "curl": (0., 1., .38)},
         _sized(recursive_basket_arm_fork), orient="native", host="body"),
    Part("byssal_tether_fan", "locomotion", "Separate soft byssal tethers leave one root and end in substrate plaques.",
         ["mussel", "byssus", "anchor", "threads", "plaques"], {**_SIZE_2, "spread": (.74, 1.30, 1.), "slack": (0., 1., .32)},
         _sized(byssal_tether_fan), orient="native", host="body"),
    Part("stalked_dorsal_elytral_scale", "aesthetics", "Wide flattened scale mounted eccentrically on a short dorsal stalk.",
         ["scale worm", "elytron", "elytrophore", "polychaete"], {**_SIZE_2, "vault": (.60, 1.22, 1.)},
         _sized(stalked_dorsal_elytral_scale), orient="native", host="body"),
    Part("cubomedusan_tentacle_pedalium", "feeding", "Box jellyfish corner appendage, with a flattened palm supporting several distal seats.",
         ["box jellyfish", "cubomedusa", "pedalium", "tentacle roots"], {**_SIZE_2, "spread": (.74, 1.33, 1.)},
         _sized(cubomedusan_tentacle_pedalium), orient="native", host="body"),
    Part("valve_foramen_pedicle", "locomotion", "Brachiopod pedicle passing through a notched valve seat.",
         ["brachiopod", "lamp shell", "pedicle", "foramen", "tether"], {**_SIZE_2, "bend": (-1., 1., .35)},
         _sized(valve_foramen_pedicle), orient="native", host="body", symmetry="center"),
]

_TRAITS_6 = {
    "recursive_basket_arm_fork": {"shape": "repeated Y-shaped arm bifurcations with independent free ends", "construction": "deformable"},
    "byssal_tether_fan": {"shape": "splayed anchoring threads with individual flat contact plaques", "function": "support", "construction": "deformable"},
    "stalked_dorsal_elytral_scale": {"shape": "eccentrically rooted overlapping scale cover", "function": "protect", "construction": "deformable"},
    "cubomedusan_tentacle_pedalium": {"shape": "flattened branching corner fitting for seven distal tentacle seats", "construction": "deformable"},
    "valve_foramen_pedicle": {"shape": "narrow flexible anchor through an incomplete rigid foramen", "function": "support",
                              "regions": {"incomplete_foramen": "rigid", "pedicle": "deformable"}},
}


# --------------------------------------------------------------------------
# Isolated molluscan, cnidarian and tunicate exterior anatomy
# --------------------------------------------------------------------------

def retractile_circumanal_gill_wreath(g, p):
    g.slot("common_pocket")
    rings = []
    for radius, y in ((.022, -.006), (.0228, -.003), (.0222, .0000), (.0204, .0034),
                      (.0185, .0038), (.0174, .0021), (.0165, -.0031), (.0124, -.0048),
                      (.0091, -.0049), (.0069, -.0051), (.0067, -.0067),
                      (.0135, -.0070), (.0210, -.0069)):
        ring = []
        for i in range(56):
            angle = tau * i / 56
            r = radius * (1 + .039 * sin(3 * angle + .1) + .025 * cos(5 * angle))
            ring.append(V(r * cos(angle), y + .00055 * cos(4 * angle), .91 * r * sin(angle)))
        rings.append(ring)
    _closed_band(g, rings)

    g.slot("plumes")
    extension = p["extension"]
    for index in range(9):
        angle = tau * index / 9
        radial = V(cos(angle), 0, sin(angle))
        cross = UP.cross(radial)
        height = (.030 + .006 * sin(index * 1.71)) * extension

        def axis(t):
            root = .0085 + extension * (.011 * sin(pi * t * .86) + .0006 * t)
            return radial * root + UP * (-.005 + height * t) + cross * (.003 * extension * t * t)

        stages = (0., .22, .46, .68, .86, 1.)
        g.loft([axis(t) for t in stages],
               [lerp(.00168, .00038, t) for t in stages], sides=10, up=radial, density=2)
        for step in range(6):
            t = .22 + .117 * step
            base = axis(t)
            width = extension * .009 * sin(pi * t)**.75
            for side in (1, -1):
                reach = cross * (side * width) + UP * (width * .47) + radial * (width * .34)
                mid = base + reach * .48
                end = base + reach
                g.loft([base, mid, end], [.00071, .00045, .00015],
                       sides=8, up=radial, density=2)
                for s in (.52, .74):
                    start = base.lerp(end, s)
                    tip = start + .30 * width * UP + .12 * reach
                    g.loft([start, tip], [.00026, .00010], sides=6, up=radial, density=2)


def open_ended_tusk_shell(g, p):
    rings = []
    rows = range(63)
    for inner, stations in ((False, rows), (True, reversed(rows))):
        for row in stations:
            t = row / 62
            axis_z = -.004 + .103 * t
            x = p["curvature"] * .021 * t**2
            turn = V(1, 0, -.42 * p["curvature"] * t).normalized()
            radius = lerp(.0081, .00155, t) * (1 - .17 * t * (1 - t))
            ridge = lerp(.00059, .00017, t)
            thickness = lerp(.00082, .00037, t)
            ring = []
            for index in range(72):
                angle = tau * index / 72
                rib = ((.5 + .5 * cos(angle * 12 + .17 * t)) ** 3) * ridge
                r = radius - thickness if inner else radius + rib
                local = turn * cos(angle) + UP * sin(angle) * .96
                ring.append(V(x, 0, axis_z) + local * r)
            rings.append(ring)
    g.slot("shell")
    _closed_band(g, rings)


def stalked_jet_nectophore(g, p):
    g.slot("seat")
    g.loft([V(-.0006, 0, -.0016), V(-.0005, .00016, -.0007), V(0, .00025, .00025)],
           [(.00067, .00034), (.00075, .00043), (.00071, .00043)],
           sides=16, up=UP, density=3)
    g.slot("bell_wall")
    rings = []
    for z, width, height, mix in (
        (-.00086, .00074, .00064, 0.), (-.00042, .00105, .00090, 0.),
        (.00015, .00166, .00133, .03), (.00079, .00182, .00143, .12),
        (.00135, .00152, .00124, .33), (.00189, .00128, .00105, .62),
        (.00212, .00103, .00092, .82), (.00224, .00083, .00077, 1.),
        (.00218, .00061, .00061, 1.), (.00197, .00056, .00056, 1.),
        (.00161, .00091, .00081, .84), (.00111, .00104, .00079, .47),
        (.00055, .00092, .00065, .12), (.00017, .00040, .00027, 0.),
    ):
        turn = rot(RIGHT, radians(32 * p["bias"] * mix))
        collar = 1 - p["constriction"] * .49 * max(0., (mix - .45) / .55)
        ring = []
        for i in range(48):
            angle = tau * i / 48
            narrower = 1 - .09 * cos(angle)
            ridge = .000075 * max(0., cos(4 * angle + .62))**10 * (1 - mix)
            rim = turn @ V((width * collar + ridge) * cos(angle) * narrower,
                            (height * collar + ridge) * sin(angle), 0)
            ring.append(rim + V(.00016 * mix, -.00059 * mix + .00029 * p["bias"] * mix, z))
        rings.append(ring)
    _closed_rings(g, rings)


def basal_pedal_attachment_disc(g, p):
    rings = []
    for radius, y, lip in (
        (.0040, -.0218, 0.), (.0137, -.0218, .20), (.0222, -.0217, .74),
        (.0285, -.0215, .97), (.0299, -.02056, 1.), (.0288, -.01731, .95),
        (.0251, -.0142, .77), (.0204, -.0136, .40), (.0153, -.0092, .10),
        (.0122, -.0037, 0.), (.0123, .0008, 0.), (.0116, .0030, 0.),
    ):
        ring = []
        for index in range(88):
            angle = tau * index / 88
            asymmetry = .091 * sin(3 * angle + .7) + .042 * sin(7 * angle + .4)
            r = radius * (1 + asymmetry * lip) * lerp(1., p["spread"], lip)
            raised = p["peel"] * .012 * max(0., cos(angle - .22))**5 * lip**1.9
            ring.append(V(r * cos(angle), y + raised, r * sin(angle) * .91))
        rings.append(ring)
    g.slot("pedal_flange")
    _closed_rings(g, rings)


def _external_port(g, center, tilt, radius, height, opening, folds):
    rotation = rot(RIGHT, radians(tilt))
    rings = []
    for y, width, lobes in (
        (-.18, 1.21, 0.), (.05, 1.20, .10), (.37, 1.17, .34), (.76, 1.04, .80),
        (1.0, 1.0, 1.), (.98, .86, .97), (.88, .57 * opening, .86),
        (.71, .51 * opening, .58), (.36, .48 * opening, .2), (.15, .25 * opening, 0.),
    ):
        ring = []
        for i in range(32):
            angle = tau * i / 32
            crease = cos(folds * angle + .4)
            r = radius * width * (1 + .13 * lobes * crease)
            top_relief = lobes * .122 * crease
            ring.append(center + rotation @ V(r * cos(angle), height * (y + top_relief), .91 * r * sin(angle)))
        rings.append(ring)
    _closed_rings(g, rings)


def staggered_ascidian_siphon_pair(g, p):
    g.slot("tunic_seat")
    g.oval(V(0, -.005, 0), (.021, .0082, .026), segs=36, rings=20)
    g.slot("oral")
    _external_port(g, V(.0049, .0013, .0117), 15., .0080, .0084, p["oral_open"], 4)
    g.slot("atrial")
    _external_port(g, V(-.0058, .0018, -.0088), -11., .0067, .0064, p["atrial_open"], 4)


def shared_colonial_cloacal_rim(g, p):
    g.slot("common_tunic")
    g.oval(V(0, -.0015, 0), (.0235, .0024, .0225), segs=40, rings=18)
    g.slot("common_outlet")
    _external_port(g, V(0, 0, 0), 0., .0056, .0035, p["excurrent"], 6)
    g.slot("zooid_rims")
    for index in range(9):
        a = tau * index / 9
        radial = V(cos(a), 0, sin(a))
        bulge = .00052 * sin(index * 1.91)
        start = radial * .0075 + UP * (bulge + .001)
        middle = radial * .0125 + UP * (bulge + .0013)
        end = radial * .0180 + UP * (bulge + .0014)
        g.loft([start, middle, end],
               [(.00145, .00079), (.00242, .00157), (.00151, .00128)], sides=14, up=UP, density=3)
        _external_port(g, end + UP * .00062, 0., .00145, .00215, 1., 5)


_PARTS_7 = [
    Part("retractile_circumanal_gill_wreath", "locomotion", "Gill plume wreath opening from a common posterior mantle pocket.",
         ["nudibranch", "dorid", "respiration", "gill", "plume"], {**_SIZE_2, "extension": (.12, 1., 1.)},
         _sized(retractile_circumanal_gill_wreath), orient="native", host="body", symmetry="center"),
    Part("open_ended_tusk_shell", "aesthetics", "A curved longitudinally ribbed scaphopod shell with two open ends.",
         ["scaphopod", "dentalium", "tusk shell", "aperture"], {**_SIZE_2, "curvature": (.60, 1.35, 1.)},
         _sized(open_ended_tusk_shell), orient="native", host="body", symmetry="center"),
    Part("stalked_jet_nectophore", "locomotion", "A lateral colonial swimming bell with a short seat and adjustable outlet.",
         ["siphonophore", "nanomia", "swim", "nectophore", "velum"], {**_SIZE_2, "bias": (-1., 1., .18), "constriction": (0., 1., .32)},
         _sized(stalked_jet_nectophore), orient="native", host="body"),
    Part("basal_pedal_attachment_disc", "locomotion", "A sea anemone's uneven broad pedal flange continuous with the base of its column.",
         ["sea anemone", "metridium", "pedal disk", "basal adhesion"], {**_SIZE_2, "spread": (.72, 1.25, 1.), "peel": (0., 1., .08)},
         _sized(basal_pedal_attachment_disc), orient="native", host="body", symmetry="center"),
    Part("staggered_ascidian_siphon_pair", "feeding", "Two staggered four-lobed ascidian siphons on a common tunic patch.",
         ["ascidian", "tunicate", "styela", "oral siphon", "atrial siphon"], {**_SIZE_2, "oral_open": (.30, 1.15, 1.), "atrial_open": (.30, 1.15, .83)},
         _sized(staggered_ascidian_siphon_pair), orient="native", host="body", symmetry="center"),
    Part("shared_colonial_cloacal_rim", "feeding", "Common excurrent aperture ringed by individual exterior zooid openings.",
         ["colonial ascidian", "botryllus", "zooid", "cloacal opening"], {**_SIZE_2, "excurrent": (.60, 1.30, 1.)},
         _sized(shared_colonial_cloacal_rim), orient="native", host="body", symmetry="center"),
]

_TRAITS_7 = {
    "retractile_circumanal_gill_wreath": {"shape": "radial pinnate gill plumes seated within one retractile pocket", "function": "breathe", "construction": "deformable"},
    "open_ended_tusk_shell": {"shape": "curved tapering ribbed rigid tube with an open lumen", "function": "protect"},
    "stalked_jet_nectophore": {"shape": "offset muscular bell with a directional circumferential outlet", "function": "swim", "construction": "deformable"},
    "basal_pedal_attachment_disc": {"shape": "wide low soft flange continuous with a column base", "function": "support", "construction": "deformable"},
    "staggered_ascidian_siphon_pair": {"shape": "two separate short four-lobed mouths on a single tunic patch", "construction": "deformable"},
    "shared_colonial_cloacal_rim": {"shape": "single central outlet enclosed by independently seated intake rims", "construction": "deformable"},
}


# --------------------------------------------------------------------------
# Local external fields, tissue folds, and apertures from marine invertebrates
# --------------------------------------------------------------------------

def ceratal_field(g, p):
    g.slot("flank")
    g.oval(V(0, -.004, 0), (.029, .008, .049), segs=32, rings=18)
    g.slot("cerata")
    for fascicle in range(2):
        for row in range(4):
            for column in range(5):
                w = column / 4
                cycle = 2.16 * (1 + fascicle * 7 + row * 5 + column)
                x = lerp(-.013, .019, w)
                z = -.030 + .009 * row + .036 * fascicle + .0042 * sin(pi * w)
                base = V(x, .001 - .004 * (abs(x) / .025)**2 - .0017 * (z / .037)**2, z)
                reach = (.016 + .014 * sin(pi * (.23 + .69 * w))) * (.91 + .09 * sin(cycle))
                curl = p["splay"] * reach
                tail = V(curl * lerp(-.22, .38, w), reach, -.37 * curl + .002 * cos(cycle))
                shoulder = tail * .69 + V(.0019 * cos(cycle), .0011, .0027)
                thickness = .0022 + .00036 * cos(cycle + .77)
                g.loft([base, base + tail * .30, base + shoulder, base + tail],
                       [thickness * .69, thickness, thickness * .71, thickness * .13],
                       sides=12, up=RIGHT, density=3)


def sediment_lunule_test_sector(g, p):
    rings = []
    for fraction, height, lip in (
        (1., -.0037, 0.), (1., .0026, 0.), (.88, .0041, .0), (.69, .0050, .10),
        (.36, .0042, .38), (.18, .0032, .81), (0., .0026, 1.), (0., -.0004, 1.),
        (.09, -.0022, .65), (.34, -.0034, .35), (.67, -.0035, 0.),
    ):
        ring = []
        for j in range(108):
            angle = tau * j / 108
            c, s = cos(angle), sin(angle)
            outside = (abs(c)**4 + abs(s)**4)**.25
            x = lerp(.0092 * p["width"] * c * (1. - .24 * s), .040 * c / outside, fraction)
            z = lerp(.031 * s, .048 * s / outside, fraction)
            aboral = smoothstep(-.0003, .0025, height)
            fade = .80 + .20 * aboral
            x *= lerp(fade, 1., fraction)
            relief = .00040 * cos(25 * angle) * (1 - lip) * aboral
            relief *= max(0., sin(pi * fraction))
            y = height + relief - .0017 * (z / .050) - .0011 * (x / .040)**2
            ring.append(V(x, y, z))
        rings.append(ring)
    g.slot("test_sector")
    _closed_band(g, rings)


def perianal_tooth_ring(g, p):
    g.slot("soft_rim")
    rings = []
    for depth, radius, lips in (
        (-.006, .0133, .09), (-.0025, .0145, .10), (.0014, .0154, .37),
        (.0031, .0135, .45), (.0038, .0102, .71), (.0031, .0073, .86),
        (.0018, .0067, 1.), (-.0025, .0061, .65), (-.006, .0065, .06),
        (-.007, .0095, 0.),
    ):
        ring = []
        for i in range(80):
            angle = tau * i / 80
            scallop = .0016 * lips * cos(5 * angle)
            r = radius + scallop + lips * .0032 * p["opening"]
            ring.append(V(r * cos(angle), r * sin(angle) * .90, depth + .00041 * cos(5 * angle)))
        rings.append(ring)
    _closed_band(g, rings)

    g.slot("tooth_plates")
    for i in range(5):
        a = tau * i / 5
        direction = V(cos(a), sin(a) * .90, 0)
        tangent = V(-sin(a), cos(a), 0)
        root = direction * (.0119 + .0016 * p["opening"])
        g.loft([root + V(0, 0, .0005), root + V(0, 0, .0030),
                direction * (.0071 + .0037 * p["opening"]) + V(0, 0, .0060),
                direction * (.0048 + .0049 * p["opening"]) + V(0, 0, .0055)],
               [(.0027, .0023), (.00245, .00213), (.00148, .00109), (.00072, .00048)],
               sides=16, up=tangent, density=3)


def everting_jaw_crown(g, p):
    g.slot("everted_cuff")
    length = .055 * p["extension"]
    rings = []
    for t, radius, relief in (
        (-.12, .0088, 0.), (0., .0100, 0.), (.10, .0117, .26), (.22, .0139, .64),
        (.43, .0150, .81), (.60, .0144, 1.), (.77, .0124, .92), (.92, .0103, .74),
        (.99, .0098, .38), (1., .0086, 0.), (.96, .0065, 0.), (.89, .0058, 0.),
        (.82, .0045, 0.),
    ):
        ring = []
        for i in range(64):
            a = tau * i / 64
            r = radius + relief * .00031 * cos(21 * a + 4 * t) * sin(19 * t)
            ring.append(V(r * cos(a), r * sin(a) * .86, length * t))
        rings.append(ring)
    _closed_rings(g, rings)

    g.slot("jaw_tips")
    for i in range(4):
        a = tau * (i + .50) / 4
        normal = V(cos(a), sin(a) * .86, 0)
        tangent = V(-sin(a), cos(a), 0)
        radius = p["gape"] * .003
        g.loft([normal * .0074 + V(0, 0, length - .0027),
                normal * (.0110 + radius) + V(0, 0, length + .0035),
                normal * (.0103 + radius) + V(0, 0, length + .0086),
                normal * (.0050 + radius) + V(0, 0, length + .0094)],
               [(.00155, .00125), (.00165, .00122), (.00119, .00086), (.00019, .00022)],
               sides=12, up=tangent, density=4)


def pinnate_polyp_bearing_leaf(g, p):
    rings = []
    for x, base, width, rise in (
        (-.004, -.004, .0070, 0.), (.001, -.003, .0105, 0.),
        (.008, -.002, .0141, .0009), (.016, -.001, .0157, .0018),
        (.025, -.002, .0136, .0033), (.035, -.004, .0091, .0054),
        (.041, -.008, .0058, .0061), (.046, -.012, .0027, .0068), (.048, -.015, .0007, .0074),
    ):
        ring = []
        for i in range(32):
            a = tau * i / 32
            ruffle = max(0., cos(a)) * .0013 * sin(x * 420)
            y = rise + .00145 * sin(a) + ruffle
            z = base + width * cos(a) + ruffle
            ring.append(V(x, y, z))
        rings.append(ring)
    g.slot("leaf")
    _closed_rings(g, rings)
    g.slot("polyp_seats")
    for i, (x, y, z) in enumerate((
        (.005, .0015, .009), (.010, .0021, .012), (.016, .0027, .014),
        (.022, .0031, .0133), (.028, .0040, .010), (.034, .0052, .0054),
        (.040, .0057, -.0006), (.044, .0065, -.0070),
    )):
        center = V(x, y, z)
        stalk = .0060 * p["expansion"] * (1 - .12 * cos(i * 2.1))
        rings = []
        for h, width in ((-.001, .00111), (.0015, .00144), (stalk, .00187),
                          (stalk + .0011, .00194), (stalk + .0014, .00155),
                          (stalk + .00062, .00110), (stalk - .0005, .00062)):
            ring = []
            for col in range(24):
                a = tau * col / 24
                scallop = .00029 * cos(8 * a) * smoothstep(.0009, stalk + .0011, h)
                ring.append(center + V(width * cos(a), h + scallop, width * sin(a) + h * .35))
            rings.append(ring)
        _closed_rings(g, rings)


def eversible_scalid_introvert(g, p):
    g.slot("introvert")
    length = .037 * p["protrusion"]
    rings = []
    for t, radius in ((-.12, .0105), (0., .0117), (.084, .0121), (.17, .0116), (.28, .0101),
                      (.47, .0097), (.64, .0095), (.80, .0082), (.91, .0072), (.98, .0075),
                      (1., .0066), (.98, .0051), (.93, .0045), (.87, .0031)):
        ring = []
        for col in range(80):
            angle = tau * col / 80
            ripple = .0005 * cos(5 * angle + .35) * smoothstep(.75, 1., t)
            r = radius + ripple
            ring.append(V(r * cos(angle), r * sin(angle), length * t))
        rings.append(ring)
    _closed_rings(g, rings)

    g.slot("scalids")
    for row in range(5):
        phase = tau * .025 * (row % 2) / 25
        for i in range(25):
            a = tau * i / 25 + phase
            radial = V(cos(a), sin(a), 0)
            t = .25 + .125 * row
            r = (.0101 if row < 4 else .0087) - .00025 * row
            root = radial * r + V(0, 0, length * t)
            reach = (.00152 + .00012 * row) * (.52 + .48 * p["protrusion"])
            g.loft([root, root + radial * reach * .78 + V(0, 0, -.0003),
                    root + radial * reach * .87 + V(0, 0, -.0010)],
                   [.00043, .00034, .00012], sides=8, up=RIGHT, density=2)


_PARTS_8 = [
    Part("ceratal_field", "aesthetics", "Two staggered fields of tapering separate cerata attached to one nudibranch flank.",
         ["nudibranch", "aeolid", "cerata", "dorsal papillae", "flank"], {**_SIZE_2, "splay": (.54, 1.28, 1.)},
         _sized(ceratal_field), orient="native", host="body"),
    Part("sediment_lunule_test_sector", "aesthetics", "A flattened rigid sand dollar test sector around one fully open lunule.",
         ["sand dollar", "echinoid", "test", "lunule", "sediment"], {**_SIZE_2, "width": (.72, 1.28, 1.)},
         _sized(sediment_lunule_test_sector), orient="native", host="body", symmetry="center"),
    Part("perianal_tooth_ring", "aesthetics", "Five low projecting tooth plates encircling a sea cucumber's terminal opening.",
         ["sea cucumber", "holothurian", "anal teeth", "aperture"], {**_SIZE_2, "opening": (0., 1., .55)},
         _sized(perianal_tooth_ring), orient="native", host="body", symmetry="center"),
    Part("everting_jaw_crown", "feeding", "External bloodworm pharynx cuff ending in four radial curved jaw tips.",
         ["annelid", "bloodworm", "glycerid", "everted proboscis", "jaws"], {**_SIZE_2, "extension": (.35, 1., 1.), "gape": (.15, 1., .55)},
         _sized(everting_jaw_crown), orient="native", host="body", symmetry="center"),
    Part("pinnate_polyp_bearing_leaf", "feeding", "One triangular tapered sea pen leaf with repeated marginal polyp seats.",
         ["sea pen", "pennatulacean", "polyp", "rachis", "leaf"], {**_SIZE_2, "expansion": (.36, 1.22, 1.)},
         _sized(pinnate_polyp_bearing_leaf), orient="native", host="body"),
    Part("eversible_scalid_introvert", "locomotion", "Macroscopic priapulid introvert with several transverse rows of shallow projecting scalids.",
         ["priapulid", "introvert", "scalid", "sleeve", "worm"], {**_SIZE_2, "protrusion": (.31, 1., 1.)},
         _sized(eversible_scalid_introvert), orient="native", host="body", symmetry="center"),
]

_TRAITS_8 = {
    "ceratal_field": {"shape": "staggered rows of independent tapered mantle outgrowths", "function": "breathe", "construction": "deformable"},
    "sediment_lunule_test_sector": {"shape": "elongate aperture with unequal face contours through a rigid test plate"},
    "perianal_tooth_ring": {"shape": "five rigid flanges surrounding a soft terminal aperture", "function": "protect",
                            "regions": {"soft_rim": "deformable", "tooth_plates": "rigid"}},
    "everting_jaw_crown": {"shape": "soft tapered sleeve with four curved tips on its exposed leading face",
                          "regions": {"everted_cuff": "deformable", "jaw_tips": "rigid"}},
    "pinnate_polyp_bearing_leaf": {"shape": "soft lateral leaf with a row of independent scalloped polyp seats", "construction": "deformable"},
    "eversible_scalid_introvert": {"shape": "stretchable sleeve exposing repeated circumferential rows of scalids",
                                  "function": "support", "construction": "deformable"},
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
}
