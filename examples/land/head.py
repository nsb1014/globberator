"""Standing Beagle head, traced in the profile photograph's image plane.

Coordinates in the landmark tables are pixels in BlueIllusions' 800 × 589
Dog_side_view.jpg. Widths perpendicular to the photograph are inferred.
Private runtime location: globberator/parts/beagle_head.py.
"""
from math import cos, exp, pi, sin

import numpy as np
from scipy.interpolate import PchipInterpolator

from ..kit import V
from . import Part


HEIGHT = 323.7


def frame(x, y, width):
    """Rightward image x is rearward, downward image y is ventral."""
    # The first matched render put the stop-to-nose span 0.017H under
    # target. Recover three pixels gradually across the blunt distal muzzle.
    distal = min(1,max(0,(140-x)/46))
    x -= 3*distal*distal*(3-2*distal)
    return V(width / HEIGHT, (155 - y) / HEIGHT, (220 - x) / HEIGHT)


# Image x, crown/bridge contour y, mandibular contour y, half-breadth.
SECTIONS = [
    (95, 135, 143, 2), (97, 124, 150, 10), (101, 120, 158, 17),
    (109, 118, 166, 23), (121, 118, 174, 25), (133, 118, 177, 22),
    (142, 116, 180, 25), (151, 110, 184, 35), (163, 105, 190, 42),
    (181, 102, 196, 43), (197, 103, 198, 43), (212, 107, 197, 41),
    (226, 115, 194, 36), (237, 127, 190, 29), (247, 144, 186, 22),
    (254, 159, 182, 14), (258, 169, 179, 5),
]
SECTIONS = np.array(SECTIONS, dtype=float)
CROSS = PchipInterpolator(SECTIONS[:, 0], SECTIONS[:, 1:], axis=0)
MOUTH = PchipInterpolator([94, 101, 113, 127, 137, 148, 160, 180],
                          [149, 155, 165, 170, 170, 168, 169, 176])


def breadth(x, y):
    top, bottom, width = CROSS(x)
    h = np.clip((2 * y - top - bottom) / (bottom - top), -1, 1)
    # The muzzle is broad and blunt. The crown and occiput have rounder sections.
    power = 2 + .4 * exp(-((x - 110) / 33) ** 2)
    b = width * max(0, 1 - abs(h) ** power) ** (1 / power)
    # Orbital hollow, supraorbital shelf, cheek and the rolling upper lip.
    b -= 1.6 * exp(-((x - 147) / 8.5) ** 2 - ((y - 135) / 5.4) ** 2)
    b += 2.6 * exp(-((x - 149) / 11) ** 2 - ((y - 127) / 3.8) ** 2)
    b += 2.6 * exp(-((x - 161) / 14) ** 2 - ((y - 153) / 12) ** 2)
    if x < 180:
        crease = y - MOUTH(x)
        weight = exp(-((x - 125) / 33) ** 4)
        b += weight * (1.3 * exp(-((crease + 5) / 5) ** 2)
                       - 1.9 * exp(-(crease / 2.6) ** 2))
    return max(0, float(b))


def ring_mesh(g, rings):
    """Closed surface with ordered rings and flat end caps."""
    sides = len(rings[0])
    verts = [p for ring in rings for p in ring]
    faces = []
    for j in range(len(rings) - 1):
        for i in range(sides):
            a = j * sides + i
            b = j * sides + (i + 1) % sides
            faces.append((a, b, b + sides, a + sides))
    faces.extend([tuple(reversed(range(sides))), tuple(range(len(verts)-sides, len(verts)))])
    # Ensure positive signed volume on both sides of bilateral anatomy.
    vol = sum(verts[f[0]].dot(verts[f[i]].cross(verts[f[i+1]]))
              for f in faces for i in range(1, len(f)-1))
    if vol < 0:
        faces = [tuple(reversed(f)) for f in faces]
    g._add(verts, faces)


def skull(g):
    rings = []
    for x in np.linspace(SECTIONS[0, 0], SECTIONS[-1, 0], 92):
        top, bottom, _ = CROSS(x)
        ring = []
        for a in np.arange(80) * (2*pi / 80):
            y = (top + bottom + (bottom - top) * sin(a)) / 2
            w = (1 if cos(a) >= 0 else -1) * breadth(x, y)
            # Paired whisker pads round the front of the upper lip. Recess the
            # philtrum and roll the lip over a narrower, separate chin profile.
            pushback = exp(-((x-98)/15)**2) * (1.4 + 1.1*exp(-(w/4.2)**2))
            # The lip line climbs toward the midpoint of the philtrum and
            # falls over each lip pad before returning to the commissure.
            lip = 151 + 4.7 * (1 - exp(-(w/9)**2)) + .43*(x-98)
            pushback += 2.4*exp(-((x-103)/17)**2-((y-lip)/3.1)**2)
            pushback -= 1.75*exp(-((x-105)/12)**2 - ((abs(w)-10)/6.5)**2 - ((y-144)/8.0)**2)
            ring.append(frame(x + pushback, y, w))
        rings.append(ring)
    ring_mesh(g, rings)


def ear(g, side):
    # Each level describes the front and rear borders, distance from midline,
    # and thickness. The leading fold rolls outward, the trailing flap curls in.
    data = np.array([
        (129, 177, 205, 24, 1.2), (139, 171, 214, 31, 3), (146, 168, 219, 36, 4.4),
        (159, 170, 224, 42, 5.5), (177, 165, 224, 46, 5),
        (196, 153, 221, 46, 4), (212, 142, 218, 46, 3.6),
        (230, 135, 212, 46, 3.0), (244, 133, 205, 45, 2.5),
        (254, 138, 197, 44, 2.4), (260, 145, 181, 43, 2.0),
        (262, 151, 165, 43, 1), (262.6, 154, 160, 43, .6),
    ])
    profile = PchipInterpolator(data[:, 0], data[:, 1:], axis=0)
    rings = []
    for y in np.unique(np.r_[np.linspace(129, 262.6, 49), 259.0, 261.0, 261.8, 262.35]):
        front, rear, width, thick = profile(y)
        ring = []
        for a in np.arange(48) * (2*pi/48):
            t = .5 + .5 * cos(a)
            fold = (6.4 * exp(-((t - .20) / .22)**2)
                    - 6 * exp(-((t - .79) / .16)**2)) * sin(pi*(y-128)/154)
            x = front + (rear-front) * t
            # Twist around the vertical so that the forward rim rolls back
            # onto the cheek. Fade the twist at the rounded free end.
            flare = sin(pi*min(1,(y-129)/141)) ** .55
            inset = (7 + 5*t)*max(0,(y-168)/95)**1.15
            turn = (8*t + 9*t*t) * min(1,(rear-front)/38)
            billow = 6.0 * sin(pi*min(1,max(0,(y-151)/112)))**1.6 * (1-t)**1.5
            w = width + fold + thick*sin(a) - inset - turn*flare + billow
            ring.append(frame(x, y, side*w))
        rings.append(ring)
    ring_mesh(g, rings)


def eye(g, side):
    # Narrow, tilted palpebral opening; offset is measured normal to the
    # interpolated cheek surface, so the inner and outer canthi sit flush.
    xs = np.linspace(137.5, 157.4, 25)
    upper, lower, rings = [], [], []
    for i, x in enumerate(xs):
        t = i / (len(xs)-1)
        edge = max(.018, sin(pi*t)) ** .72
        center = 133.4 + 3.0*t
        top = center - 6.05*edge
        bottom = center + 5.25*edge
        for path, y in [(upper, top), (lower, bottom)]:
            path.append(frame(x, y, side*(breadth(x, y)+.42)))
        ring = []
        for a in np.arange(26) * (2*pi/26):
            y = center + (6.05 if sin(a) < 0 else 5.25)*edge*sin(a)
            width = breadth(x, y) + .15 + (3.35 if cos(a)>0 else 1.9)*edge*cos(a)
            ring.append(frame(x, y, side*width))
        rings.append(ring)
    g.slot("beagle_eyes")
    ring_mesh(g, rings)
    # A shallow corneal cap and pupil follow the exposed eye instead of
    # piercing the lid. Width is the analytic outer surface of the eye cage.
    g.slot("beagle_pupils")
    caps = []
    for r in np.linspace(.025, 1.0, 9):
        cap = []
        for a in np.arange(28) * (2*pi/28):
            x = 146.8 + 3.65*r*cos(a)
            y = 134.6 + 3.55*r*sin(a)
            t = (x-xs[0]) / (xs[-1]-xs[0])
            edge = sin(pi*t)**.72
            h = (y-133.4-3.0*t) / (edge * (6.05 if y < 133.4+3*t else 5.25))
            width = breadth(x,y) + .15 + 3.35*edge*max(0,1-h*h)**.5 + .13 + .10*(1-r*r)
            cap.append(frame(x, y, side*width))
        caps.append(cap)
    # The back ring is sunk just inside the eye to form a closed shell.
    caps.append([v - V(side*.9/HEIGHT,0,0) for v in caps[-1]])
    ring_mesh(g, caps)
    g.slot("base")
    for path, radius in [(upper, 1.45), (lower, .85)]:
        # Lower eyelids have less relief than the upper shelf.
        g.loft(path, [radius*(.22 + .78*sin(pi*t))/HEIGHT for t in np.linspace(0,1,len(xs))],
               sides=12, density=1)


def nose(g):
    # A broad rhinarium with a rounded upper edge, narrower lower point and
    # paired nostril depressions cut directly into the anterior surface.
    g.slot("beagle_nose")
    rings = []
    for y in np.linspace(115.5, 137.5, 29):
        t = (y-115.5)/22
        extent = max(.035, sin(pi*t)) ** .61
        radius = (17.6-6.1*t)*extent
        center = 101 + 1.4*t
        row = []
        for a in np.arange(80) * (2*pi/80):
            w = radius * sin(a)
            x = center - (8.1 if cos(a)>0 else 16) * extent*cos(a)
            if cos(a)>0:
                nostril = exp(-((abs(w)-8)/3.25)**2 - ((y-125.8+.25*(abs(w)-8))/2.6)**2)
                x += 4.2*nostril*cos(a) + .8*exp(-(w/1.8)**2)*t
            row.append(frame(x, y, w))
        rings.append(row)
    ring_mesh(g, rings)


def build(g, p):
    g.setup(finish="direct")
    g.slot("skin")
    skull(g)
    nose(g)
    for side, bone in EAR_BONES:
        g.use(bone)
        g.slot("beagle_ear")
        ear(g, side)
        g.use("self")
        eye(g, side)
    for piece in g.pieces.values():
        for primitive in piece.prims:
            primitive.v = [vertex * p["size"] for vertex in primitive.v]
    for bone, pivot in g.pivots.items():
        g.pivots[bone] = pivot * p["size"]


# Zero library excursion reserves pinna action for the local performance.
EAR_BONES = [(1, "ear_L"), (-1, "ear_R")]
EAR_HINGES = [{"name": name, "pivot": tuple(frame(195, 147, side*34)),
               "axis": (1, 0, 0), "angle": 0} for side, name in EAR_BONES]

PARTS = [Part("beagle_head", "head", "Profile-fitted Beagle head with folded pendant ears.",
              ["dog", "beagle", "hound"], {"size": (.5, 2., 1.)}, build,
              orient="native", symmetry="center", bones=EAR_HINGES, hint={"u": 1., "theta": 0.})]


# Called by the private builder while it still has the authored slot identity.
# Region boundaries derive from this build's polygon lists, independent of
# neighboring parts or topology. The master clay material remains the default.
def mark_facial_material(builder, part, slot, faces):
    if part.id != "beagle_head" or slot not in ("beagle_nose", "beagle_eyes", "beagle_pupils"):
        return
    spans = getattr(builder, "beagle_material_spans", [])
    start = sum(len(f) for _, f, _ in builder.details)
    spans.append((start, start + len(faces), slot))
    builder.beagle_material_spans = spans


def clay_tint(slot):
    import bpy
    from .. import finish
    name, value, roughness = {
        "beagle_nose": ("Graphite clay - rhinarium", .067, .63),
        "beagle_eyes": ("Graphite clay - iris", .083, .32),
        "beagle_pupils": ("Graphite clay - pupil", .020, .24),
    }[slot]
    material = bpy.data.materials.get(name)
    if material is None:
        material = finish.clay_material().copy()
        material.name = name
        color = (value, value, value, 1)
        material.diffuse_color = color
        material.roughness = roughness
        bsdf = material.node_tree.nodes.get("Principled BSDF")
        bsdf.inputs["Base Color"].default_value = color
        bsdf.inputs["Roughness"].default_value = roughness
    return material


def apply_facial_materials(builder, obj):
    for start, stop, slot in getattr(builder, "beagle_material_spans", []):
        material = clay_tint(slot)
        index = obj.data.materials.find(material.name)
        if index == -1:
            obj.data.materials.append(material)
            index = len(obj.data.materials) - 1
        for i in range(start, stop):
            obj.data.polygons[i].material_index = index
