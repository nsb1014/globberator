"""Sculpted parts and a membrane wing for the aquatic and flight pilots."""

import math

from ..kit import UP, V, lerp
from . import Part
from .research_locomotion import _closed_rings


def _foil_ring(x, y, front, rear, half_depth):
    return [
        V(x, y + half_depth * math.sin(angle) * (1 + .18 * math.cos(angle)),
          lerp(rear, front, (1 + math.cos(angle)) * .5))
        for angle in (math.tau * j / 16 for j in range(16))
    ]


def flukes_cetacean(g, p):
    """Transverse swept flukes with a shared root and a central trailing notch."""
    half_span, chord = p["span"] * .5, p["chord"]
    stations = (
        (0, .020, .58, -.26, .146), (.07, .016, .58, -.43, .14),
        (.19, .006, .51, -.54, .112), (.38, -.006, .34, -.64, .086),
        (.57, -.007, .09, -.73, .060), (.73, -.003, -.23, -.84, .042),
        (.86, .003, -.55, -.96, .028), (.96, .013, -.86, -1.05, .014),
        (1, .018, -1.042, -1.065, .004),
    )
    rings = [_foil_ring(x * half_span, y, front * chord, rear * chord, depth * chord)
             for x, y, front, rear, depth in stations]
    g.setup(finish="subsurf")
    _closed_rings(g, [[V(-v.x, v.y, v.z) for v in ring] for ring in reversed(rings[1:])] + rings)


def dolphin_gape(g, p):
    """A shallow tapered lip line on one side of a closed dolphin rostrum."""
    size = p["size"]
    points = ((.025, .021, -.080), (-.009, -.015, -.019), (-.044, -.042, .053),
              (-.063, -.047, .139), (-.076, -.030, .243), (-.097, -.022, .335),
              (-.108, -.014, .387), (-.127, -.010, .431))
    g.loft([V(*point) * size for point in points],
           [size * r for r in (.003, .0055, .0065, .006, .005, .004, .003, .001)],
           sides=10, density=4, up=UP)


def dolphin_dorsal(g, p):
    """Bottlenose dorsal foil with a broad buried base and a concave rear edge."""
    size = p["size"]
    stations = (
        (-.092, .297, -.294, .045), (-.052, .307, -.292, .050),
        (.023, .256, -.218, .040), (.071, .186, -.175, .034),
        (.147, .124, -.150, .026), (.225, .019, -.153, .019),
        (.294, -.075, -.177, .013), (.351, -.152, -.204, .008),
        (.388, -.208, -.226, .003), (.397, -.224, -.231, .001),
    )
    rings = [[V(v.y, v.x, v.z) * size for v in _foil_ring(y, 0, front, rear, depth)]
             for y, front, rear, depth in stations]
    g.setup(finish="subsurf")
    _closed_rings(g, rings)


# Right wing, relative to the glenohumeral joint. +X is span, +Z is anterior.
BAT_JOINTS = (
    (0, 0, 0), (.31, .009, -.175), (.63, .025, .075),
    (1.06, .012, .100), (1.48, -.027, -.042),
)
BAT_RADII = (.076, .052, .039, .021, .003)


def bat_wing_chain(p):
    size = p["size"]
    span_scale = V(size, size, size * p["chord"])
    points = [V(*point) for point in BAT_JOINTS]
    return {
        "segments": [tuple((b[i] - a[i]) * span_scale[i] for i in range(3))
                     for a, b in zip(points, points[1:])],
        "radii": [r * size for r in BAT_RADII],
    }


BAT_THUMB = ((.63, .025, .075), (.582, .052, .153), (.575, .061, .187), (.604, .060, .187))
BAT_BODY_EDGE = ((-.05, 0, -.57), (-.13, 0, -.36), (-.10, 0, .018))


def bat_finger_paths():
    """Wrist, joint and tip of each support in order across the hand."""
    wrist, knuckle, tip = [V(*point) for point in BAT_JOINTS[2:]]
    paths = [((wrist, knuckle, tip), .028)]
    for x, z, radius in ((1.30, -.398, .023), (1.005, -.549, .022), (.70, -.586, .019)):
        end = V(x, .021 * math.sin(x * math.pi / 1.5) - .019 * x * x, z + .006)
        delta = end - wrist
        middle = wrist.lerp(end, .5) + V(-delta.z * .10, .008, delta.x * .10)
        paths.append(((wrist, middle, end), radius))
    return paths


def bat_flight_wing(g, p):
    """One soft wing with a curved thin membrane and the forearm/hand spars."""
    size, chord = p["size"], p["chord"]

    def place(v):
        return V(v.x * size, v.y * size, v.z * size * chord)

    # Rows radiate from the wrist along each finger and end at the scalloped
    # perimeter. The same edge loops remain on those seams in the closed hand.
    paths = [path for path, _ in bat_finger_paths()]
    wrist = paths[0][0]
    for point in BAT_BODY_EDGE:
        end = V(*point)
        paths.append((wrist, wrist.lerp(end, .5), end))
    across, along = 8, 10
    width = across * (len(paths) - 1) + 1
    vertices, faces = [], []
    for side in (1, -1):
        center = len(vertices)
        vertices.append(place(wrist + UP * (side * .009 * p["thickness"])))
        for row in range(1, along + 1):
            r = row / along
            for col in range(width):
                bay = min(col // across, len(paths) - 2)
                t = col / across - bay
                bow = math.sin(math.pi * t)
                cut = (.15, .17, .20, .19, .0, .0)[bay]
                u = r * (1 - cut * r**3 * bow)
                arm = [a.lerp(b, t) for a, b in zip(paths[bay], paths[bay + 1])]
                half = min(int(2 * u), 1)
                v = arm[half].lerp(arm[half + 1], 2 * u - half)
                v.y += .014 * bow * math.sin(math.pi * r)
                thickness = .009 * p["thickness"] * (1 - .83 * r**6)
                vertices.append(place(v + UP * (side * thickness)))
            start = center + 1 + (row - 1) * width
            for k in range(start, start + width - 1):
                face = (center, k, k + 1) if row == 1 else (k - width, k, k + 1, k + 1 - width)
                faces.append(face if side == 1 else tuple(reversed(face)))
    layer = 1 + along * width
    rim = ([0] + [1 + j * width for j in range(along)] +
           list(range(2 + (along - 1) * width, layer)) +
           [j * width for j in reversed(range(1, along))])
    for a, b in zip(rim, rim[1:] + rim[:1]):
        faces.append((a, a + layer, b + layer, b))
    g.setup(finish="subsurf_low")
    # The fan runs from digit III around the trailing edge to the shoulder.
    g.current._add(vertices, faces)

    shoulder, elbow, wrist = [V(*point) for point in BAT_JOINTS[:3]]
    spar_points = (
        V(-.128, 0, -.027), shoulder, shoulder.lerp(elbow, .5),
        elbow, elbow.lerp(wrist, .5), wrist,
    )
    joined = p.get("_joined_spars")
    if joined:
        g.setup(slot_finish={"spars": "remesh"}, voxel=.0030 * size, detail=3.)
    g.slot("spars" if joined else "forelimb")
    g.loft([place(v) for v in spar_points],
           [size * r for r in (.047, .069, .049, .044, .032, .043)],
           sides=16, density=4, up=UP)
    for i, (path, radius) in enumerate(bat_finger_paths()):
        g.slot("spars" if joined else f"finger_{i}")
        g.loft([place(v) for v in path],
               [size * r for r in (radius, radius * .76, .003)], sides=12, density=4, up=UP)
    g.slot("spars" if joined else "thumb")
    g.loft([place(V(*point)) for point in BAT_THUMB],
           [size * r for r in (.028, .021, .012, .003)], sides=12, density=4, up=UP)


def bat_tail_membrane(g, p):
    """Thin uropatagium between the splayed legs, centered on its short tail."""
    size = p["size"]
    stations = (
        (-.276, -.016, -.101, -.114, .002), (-.197, -.017, -.040, -.138, .007),
        (-.121, -.020, .085, -.173, .010), (-.060, -.027, .140, -.215, .012),
        (0, -.032, .157, -.270, .017), (.060, -.027, .140, -.215, .012),
        (.121, -.020, .085, -.173, .010), (.197, -.017, -.040, -.138, .007),
        (.276, -.016, -.101, -.114, .002),
    )
    g.setup(finish="subsurf")
    _closed_rings(g, [[vertex * size for vertex in _foil_ring(*station)] for station in stations])


def bat_hindfoot(g, p):
    """Tiny heel and five curved toes at the distal end of a bat hindlimb."""
    size = p["size"]
    g.oval(V(0, 0, -.019) * size, (.021 * size, .014 * size, .031 * size))
    for toe in (-2, -1, 0, 1, 2):
        span = abs(toe)
        path = (
            V(.007 * toe, -.003, -.033), V(.012 * toe, -.004, -.055 + .006 * span),
            V(.014 * toe, -.010, -.069 + .006 * span), V(.014 * toe, -.021, -.068 + .006 * span),
        )
        g.loft([v * size for v in path], [size * r for r in (.007, .006, .004, .001)],
               sides=10, density=3, up=UP)


PARTS = [
    Part("flukes_cetacean", "locomotion", "Paired horizontal swept flukes with a medial notch.",
         ["cetacean", "whale", "dolphin", "swimming", "fluke"],
         {"span": (.3, 2.4, 1.05), "chord": (.09, .55, .29)}, flukes_cetacean,
         orient="native", symmetry="center", placement_group="tail", hint={"u": .015, "theta": 90.0}),
    Part("dolphin_gape", "mouth", "Shallow lip seam for a closed bottlenose rostrum.",
         ["cetacean", "dolphin", "lip", "rostrum"], {"size": (.45, 1.6, 1)},
         dolphin_gape, orient="native", symmetry="pair", hint={"u": .86, "theta": -16.0}),
    Part("dolphin_dorsal", "locomotion", "Falcate bottlenose dorsal fin with a wide base.",
         ["cetacean", "dolphin", "dorsal", "fin"], {"size": (.5, 1.8, 1)},
         dolphin_dorsal, orient="native", symmetry="center", hint={"u": .49, "theta": 90.0}),
    Part("bat_flight_wing", "wing", "Jointed mammalian membrane with tapered digit spars and a free thumb.",
         ["bat", "chiroptera", "membrane", "flight"], {"size": (.35, 2.4, 1),
         "chord": (.65, 1.4, 1), "thickness": (.65, 1.6, 1)}, bat_flight_wing,
         attach="limb", orient="native", cap="flap", preset=bat_wing_chain, symmetry="pair",
         hint={"u": .68, "theta": 4.0}),
    Part("bat_tail_membrane", "locomotion", "Triangular uropatagium between the splayed hindlimbs.",
         ["bat", "membrane", "uropatagium"], {"size": (.5, 1.8, 1)}, bat_tail_membrane,
         orient="native", symmetry="center", placement_group="tail", hint={"u": .06, "theta": -90.0}),
    Part("bat_hindfoot", "foot", "Small bat foot with five curled toes.", ["bat", "chiroptera"],
         {"size": (.6, 1.5, 1)}, bat_hindfoot, attach="tip", orient="native"),
]


TRAITS = {"bat_flight_wing": {"chain_skinning": "finger_membrane"}}
