"""Pose keys for one-shot studies where gait cycles cannot express the motion."""

import math


def channel(poses, t):
    """Interpolate between eight illustrated poses for other sampling rates."""
    key = t * 7
    index = min(6, int(key))
    fraction = key - index
    return tuple(a + (b - a) * fraction for a, b in zip(poses[index], poses[index + 1]))


# Body keys are travel, height, pitch, head, tail and side-view foreshortening.
# For hoof tracks, positive x is forward and positive height is off the ground.
# Tracks are in world-space offsets from the neutral hoof, in hundredths.
LEFT_DEPARTURE = {
    "body": (
        (-.15, -.015, .01, 0, 0, 1), (-.11, -.038, -.04, .02, .16, 1),
        (-.07, -.005, .05, .04, .06, 1), (-.02, -.027, -.01, .02, -.13, 1),
        (.02, -.007, -.07, -.04, -.25, 1), (.07, -.006, -.02, -.12, -.09, 1),
        (.12, -.018, .07, -.02, .14, 1), (.17, -.050, .02, .12, .34, 1),
    ),
    "hooves": (
        ((-14, 9), (-8, 4), (3, 0), (3, 0), (3, 0), (3, 0), (8, 8), (15, 11)),
        ((-7, 0), (-7, 6), (-6, 11), (-2, 7), (4, 10), (15, 0), (15, 5), (11, 10)),
        ((-8, 0), (-8, 6), (-7, 12), (-3, 8), (7, 13), (17, 0), (17, 4), (14, 7)),
        ((-13, 8), (-7, 5), (1, 0), (1, 5), (1, 8), (14, 13), (23, 0), (23, 5)),
    ),
}

GROUND_KEYS = {
    "trot_to_canter_left": LEFT_DEPARTURE,
    "trot_to_canter_right": LEFT_DEPARTURE,
    "canter_to_trot": {
        "body": (
            (-.13, -.01, -.08, -.05, .15, 1), (-.08, -.02, -.02, -.11, .28, 1),
            (-.02, -.01, .11, .06, .13, 1), (.02, -.04, .06, .16, -.10, 1),
            (.05, .01, -.04, .09, -.28, 1), (.08, -.02, 0, .02, -.13, 1),
            (.11, .005, .025, 0, .10, 1), (.14, -.02, 0, -.01, .19, 1),
        ),
        "hooves": (
            ((-5, 0), (-5, 0), (-8, 7), (1, 0), (1, 5), (8, 6), (17, 0), (17, 0)),
            ((-15, 8), (-7, 0), (-7, 6), (1, 10), (7, 9), (11, 0), (11, 8), (16, 7)),
            ((-14, 9), (-6, 0), (-6, 7), (1, 11), (7, 10), (13, 0), (13, 8), (18, 7)),
            ((-11, 13), (0, 11), (7, 0), (7, 0), (7, 5), (12, 7), (18, 0), (18, 0)),
        ),
    },
    "walk_start": {
        "body": (
            (-.10, 0, 0, 0, 0, 1), (-.08, .006, .06, .08, .10, 1),
            (-.045, .015, .045, .10, .17, 1), (-.015, -.001, 0, .03, .23, 1),
            (.02, .007, -.03, -.03, .13, 1), (.058, .007, .01, .02, -.05, 1),
            (.10, -.007, .035, .07, -.21, 1), (.15, .002, 0, .01, -.08, 1),
        ),
        "hooves": (
            ((-10, 0), (-10, 0), (-10, 0), (-10, 0), (-10, 0), (-10, 0), (1, 8), (19, 0)),
            ((-10, 0), (-10, 0), (-10, 0), (-10, 0), (2, 10), (12, 0), (12, 0), (12, 0)),
            ((-10, 0), (-10, 0), (-10, 0), (-10, 0), (-10, 0), (3, 9), (16, 0), (16, 0)),
            ((-10, 0), (-10, 0), (1, 10), (9, 0), (9, 0), (9, 0), (9, 0), (15, 8)),
        ),
    },
    "walk_halt": {
        "body": (
            (-.105, .006, .02, .03, -.19, 1), (-.052, -.006, .035, .07, .03, 1),
            (-.004, .013, .09, .12, .21, 1), (.036, .013, .08, .15, .26, 1),
            (.075, .016, .055, .13, .17, 1), (.094, .011, -.02, .09, -.05, 1),
            (.10, .003, -.035, -.04, -.08, 1), (.10, 0, 0, 0, 0, 1),
        ),
        "hooves": (
            ((-13, 0), (-13, 0), (-13, 0), (-4, 9), (10, 0), (10, 0), (10, 0), (10, 0)),
            ((-7, 10), (1, 0), (1, 0), (1, 0), (6, 6), (10, 0), (10, 0), (10, 0)),
            ((-6, 0), (-6, 0), (-6, 0), (4, 8), (10, 0), (10, 0), (10, 0), (10, 0)),
            ((-13, 7), (0, 7), (10, 0), (10, 0), (10, 0), (10, 0), (10, 0), (10, 0)),
        ),
    },
    "planted_turn": {
        "body": (
            (0, 0, 0, 0, 0, 1), (.01, 0, .01, -.09, -.10, .98),
            (.022, .015, .035, -.10, -.23, .91), (.034, .02, .04, -.04, -.35, .80),
            (.040, .014, .03, .01, -.28, .70), (.036, .007, 0, -.05, -.13, .63),
            (.030, 0, -.01, -.05, .08, .57), (.024, 0, 0, 0, 0, .54),
        ),
        "hooves": (
            ((0, 0), (0, 0), (0, 0), (11, 10), (13, 0), (13, 0), (13, 0), (13, 0)),
            ((0, 0), (0, 0), (0, 0), (-2, 0), (2, 0), (9, 8), (8, 0), (8, 0)),
            ((0, 0), (0, 0), (0, 0), (0, 0), (-4, 9), (-3, 0), (-3, 0), (-3, 0)),
            ((0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (-2, 5), (-6, 0), (-6, 0)),
        ),
    },
}


def ground_foot(keys, action, index, neutral_x, t):
    # Far right hind, near left hind, far right fore, near left fore.
    if action in {"trot_to_canter_right", "canter_to_trot"}:
        index ^= 1
    shift, height = channel(keys["hooves"][index], t)
    return neutral_x + .01 * shift, .83 - .01 * height


# Travel, height, pitch, near wing, far wing, leg tuck, foreshortening, leg swing.
AIR_KEYS = {
    ("bird", "perch_push_takeoff"): (
        (-.11, .085, 0, .65, .65, 0, 1, 0), (-.105, .11, -.12, -.24, -.20, .15, 1, 0),
        (-.09, .077, -.26, -.81, -.74, -.10, 1, 0), (-.06, .022, -.32, -.53, -.61, .18, 1, 0),
        (-.013, -.048, -.28, .88, .79, .44, 1, 0), (.039, -.10, -.23, .55, .65, .81, 1, 0),
        (.093, -.13, -.18, -.88, -.75, .92, 1, 0), (.145, -.174, -.16, .31, .42, .93, 1, 0),
    ),
    ("bird", "perch_flare_land"): (
        (-.14, -.13, .13, -.18, -.18, .95, 1, 0), (-.075, -.115, -.06, -.50, -.42, .84, 1, 0),
        (-.014, -.085, -.32, -.84, -.74, .52, 1, 0), (.035, -.025, -.42, -.25, -.35, .12, 1, .04),
        (.063, .031, -.16, .78, .63, -.20, 1, .025), (.075, .091, -.12, .47, .41, .11, 1, .01),
        (.079, .11, -.05, .67, .64, .10, 1, 0), (.079, .089, 0, .71, .69, 0, 1, 0),
    ),
    ("bird", "running_takeoff"): (
        (-.155, .07, .05, -.38, -.31, 0, 1, 0), (-.111, .067, .04, .56, .55, .04, 1, .096),
        (-.066, .07, .01, -.78, -.67, .03, 1, -.091), (-.016, .066, -.06, .53, .51, .01, 1, .105),
        (.034, .063, -.10, -.79, -.73, .02, 1, -.097), (.083, .012, -.15, .79, .69, .34, 1, .059),
        (.13, -.043, -.19, -.81, -.75, .78, 1, .01), (.175, -.101, -.21, .49, .47, .97, 1, 0),
    ),
    ("flying_insect", "leaf_release_takeoff"): (
        (-.10, .20, 0, -.74, -.72, 0, 1, 0), (-.095, .20, -.02, -.94, -.94, 0, 1, 0),
        (-.082, .195, -.04, .83, .79, 0, 1, 0), (-.065, .158, -.22, .66, .70, .23, 1, 0),
        (-.023, .088, -.22, .27, .37, .68, 1, 0), (.030, .025, -.18, -.94, -.90, .88, 1, 0),
        (.074, -.055, -.21, .85, .80, .94, 1, 0), (.124, -.115, -.23, .38, .45, .97, 1, 0),
    ),
    ("flying_insect", "escape_bank_turn"): (
        (-.12, 0, 0, -.16, -.16, .88, 1, 0), (-.065, -.02, -.14, -.61, .09, .92, .96, 0),
        (-.015, -.052, -.39, -.84, .64, .96, .78, 0), (.022, -.067, -.62, -.90, .90, .96, .52, 0),
        (.043, -.109, -.47, -.54, .63, .96, .45, 0), (.071, -.148, -.26, .52, -.28, .95, .50, 0),
        (.103, -.170, -.14, .21, .21, .94, .57, 0), (.141, -.190, -.16, -.14, -.14, .93, .62, 0),
    ),
}


def bird_u_turn(drawing, t):
    """Overhead pose study with separate head and body headings."""
    x, y, heading, look, inside, outside = channel((
        (.29, .67, 0, 0, .85, .86), (.395, .67, -3, -35, .72, .86),
        (.494, .647, -21, -59, .50, 1), (.56, .585, -56, -92, .36, .94),
        (.585, .49, -99, -145, .39, .96), (.54, .402, -145, -174, .65, .90),
        (.455, .35, -170, -180, .91, .95), (.35, .34, -180, -180, .90, .90),
    ), t)
    drawing.pose.x = drawing.pose.y = drawing.pose.pitch = 0

    def transform(origin, angle, along, across):
        a = math.radians(angle)
        return (origin[0] + along * math.cos(a) - across * math.sin(a),
                origin[1] + along * math.sin(a) + across * math.cos(a))

    def outline(points, role):
        drawing.path([transform((x, y), heading, a, b) for a, b in points], role, True, fixed=True)

    for side, span, role in ((-1, inside, "far"), (1, outside, "limb")):
        wing = ((.07, .04), (.094, .135), (.064, .24), (-.035, .33),
                (-.053, .293), (-.103, .268), (-.087, .239), (-.106, .195), (-.062, .068))
        outline([(a, b * side * span) for a, b in wing], role)
    outline([(-.087, .035), (-.225, .07), (-.244, -.055), (-.092, -.03)], "tail")
    drawing.ellipse(x, y, .145, .075, "body", math.radians(heading))
    head = transform(transform((x, y), heading, .11, 0), look, .035, 0)
    drawing.ellipse(*head, .056, .048, "head", math.radians(look))
    drawing.path([transform(head, look, a, b) for a, b in ((.035, -.019), (.104, 0), (.035, .019))],
                 "accent", True, fixed=True)
    for side in (-1, 1):
        drawing.eye(*transform(head, look, .016, side * .034))


# Overhead fish keys: nose x/y, heading degrees clockwise, total body bend
# in degrees, and fin deployment on the upper and lower sides.
FISH_KEYS = {
    "burst_from_glide": (
        (.60, .52, 0, 3, .25, .25), (.63, .52, -2, 30, .28, .27),
        (.67, .50, -7, 101, .32, .28), (.72, .50, 5, 0, .28, .26),
        (.76, .53, 9, -94, .31, .32), (.80, .53, -4, 69, .29, .25),
        (.86, .51, -2, -47, .25, .28), (.91, .51, 0, 24, .22, .22),
    ),
    "burst_to_coast": (
        (.57, .53, -3, 92, .22, .20), (.64, .51, 9, -89, .25, .26),
        (.71, .53, -5, 74, .24, .24), (.76, .51, 4, -44, .27, .29),
        (.80, .52, -1, 18, .31, .36), (.833, .52, 0, -8, .42, .37),
        (.856, .52, 0, 4, .35, .35), (.869, .52, 0, 0, .23, .26),
    ),
    "brake_to_hold": (
        (.63, .52, 0, 40, .22, .25), (.71, .51, -1, -30, .44, .41),
        (.77, .53, 1, 22, .67, .70), (.812, .52, 1, -19, 1, .97),
        (.832, .52, 0, 9, .76, .82), (.839, .52, 0, -5, .50, .54),
        (.84, .52, 0, 2, .58, .36), (.841, .52, 0, 0, .35, .36),
    ),
    "tight_turn_left": (
        (.59, .65, 0, 27, .28, .26), (.655, .65, -7, 47, .78, .27),
        (.716, .62, -29, 80, .94, .31), (.75, .54, -63, 124, .98, .34),
        (.756, .465, -100, 139, .87, .43), (.717, .39, -126, 101, .72, .44),
        (.663, .345, -143, 48, .55, .40), (.595, .313, -148, 13, .33, .32),
    ),
    "escape_fast_start": (
        (.58, .57, 0, 0, .22, .22), (.58, .565, -8, 57, .28, .24),
        (.573, .527, -29, 172, .38, .28), (.595, .481, -42, 126, .32, .24),
        (.647, .446, -30, 14, .26, .25), (.705, .413, -22, -112, .29, .28),
        (.771, .388, -20, 79, .22, .23), (.848, .364, -16, -42, .18, .20),
    ),
}
FISH_KEYS["tight_turn_right"] = tuple(
    (x, 1-y, -heading, -bend, lower, upper)
    for x, y, heading, bend, upper, lower in FISH_KEYS["tight_turn_left"]
)


def turn_fish(drawing, action, t):
    """Draw the bending midline and paired fins in a consistent overhead view."""
    x, y, heading, bend, upper, lower = channel(FISH_KEYS[action], t)
    drawing.pose.x = drawing.pose.y = drawing.pose.pitch = 0
    heading, bend = math.radians(heading), math.radians(bend)
    axis = [(x, y, heading)]
    for index in range(1, 19):
        angle = heading + bend * (index / 18) ** 1.5
        x -= .028 * math.cos(angle)
        y -= .028 * math.sin(angle)
        axis.append((x, y, angle))

    def offset(point, side, back=0):
        x, y, a = point
        return x - side * math.sin(a) - back * math.cos(a), y + side * math.cos(a) - back * math.sin(a)

    for sign, flare, role in ((-1, upper, "far"), (1, lower, "limb")):
        root = axis[5]
        drawing.path([offset(root, sign * .062), offset(root, sign * (.073 + .135 * flare), .10 - .11 * flare),
                      offset(root, sign * (.069 + .065 * flare), .122), offset(root, sign * .05, .061)],
                     role, True, fixed=True)
    widths = (.015, .042, .059, .073, .08, .081, .079, .075, .069,
              .063, .052, .044, .035, .028, .021, .015, .013, .012, .011)
    silhouette = [offset(point, width) for point, width in zip(axis, widths)]
    silhouette.extend(reversed([offset(point, -width) for point, width in zip(axis, widths)]))
    drawing.path(silhouette, "body", True, fixed=True)
    tail = axis[-1]
    drawing.path([offset(tail, -.012), offset(tail, -.071, .076), offset(tail, 0, .054),
                  offset(tail, .071, .076), offset(tail, .012)], "tail", True, fixed=True)
    drawing.path([point[:2] for point in axis[6:]], "far", fixed=True)
    for sign in (-1, 1):
        drawing.eye(*offset(axis[2], sign * .039))
