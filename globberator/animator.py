"""Procedural animator in the spirit of Spore (Hecker et al. 2008).

Derived entirely from the rig the builder produced:
  * legs plan world-space footprints and swing between them; FABRIK IK bends them
  * the torso sets the walking pose at a precomputed clearance; legless bodies slither
  * neck/head and tail chains get look-around, wag and follow-through
  * swimming and flight use separate motion profiles and propulsive appendages
  * parts animate by capability: eyes look and blink, jaws open, ears flop,
    wings flap, antennae sway
  * actions (roar, wave, hop) are written against roles, not bones

All math is in recipe space (+Y up, +Z forward) with identity bone rests. `G[i]`
is bone i's posed transform; `write_pose` converts it onto the Blender armature.
The animator owns `world` (the creature in the world); bone poses are written in
armature space, so recording them yields in-place clips.
"""
import math

from mathutils import Matrix, Quaternion, Vector

from . import leg_pose


IDLE_LOOP = 6.0
TAU = 2 * math.pi
UPV = Vector((0, 1, 0))
RIGHTV = Vector((1, 0, 0))
BACKV = Vector((0, 0, 1))
LEGACY_CLIPS = ("idle", "walk", "run", "roar", "wave", "hop")
# Specialized motions currently implemented by the runtime.
MOTION_CAPABILITIES = frozenset()
GROUND_CLIPS = ("walk", "run", "crawl")
WATER_MOTION = {
    "axial_vertical": (1.4, .84),
    "axial_lateral": (1.0, .72),
    "paddling": (1.2, .48),
}
AIR_MOTION = {
    "fly": (.8, 1.15),
    "glide": (3.2, 1.25),
}
AIR_TRANSITIONS = {
    "fly_to_glide": ("fly", "glide"),
    "glide_to_fly": ("glide", "fly"),
}
AIR_TRANSITION_LENGTH = 2.4
SWIM_CLIPS = ("swim", "swim_turn")
FREE_LOOPS = ("bell_pulse", "swim", *AIR_MOTION)
FREE_CLIPS = ("rim_retract", "bell_pulse", *SWIM_CLIPS, *AIR_MOTION, *AIR_TRANSITIONS)
CRAWL_SPEED_FACTOR = .48
ACTIONS = {
    "roar": {"length": 2.4, "tracks": {
        "head_pitch": [[0, 0], [0.5, -26], [1.8, -30], [2.4, 0]], "mouth": [[0, 0], [0.45, 1], [1.9, 1], [2.3, 0]],
        "crouch": [[0, 0], [0.35, 0.07], [0.6, -0.03], [1.9, -0.03], [2.4, 0]], "arms_up": [[0, 0], [0.5, 1], [1.8, 1], [2.4, 0]],
        "shake": [[0, 0], [0.6, 1], [1.7, 1], [2.0, 0]], "flap": [[0, 0], [0.5, 1], [1.8, 1], [2.4, 0]]}},
    "wave": {"length": 2.6, "tracks": {
        "wave": [[0, 0], [0.5, 1], [2.1, 1], [2.6, 0]], "head_tilt": [[0, 0], [0.5, 12], [2.1, 12], [2.6, 0]],
        "mouth": [[0, 0], [0.5, 0.35], [2.1, 0.35], [2.6, 0]]}},
    "hop": {"length": 1.5, "tracks": {
        "crouch": [[0, 0], [0.35, 0.14], [0.48, 0.14], [0.6, -0.02], [1.05, 0.1], [1.25, 0.0], [1.5, 0]],
        "jump": [[0, 0], [0.5, 0], [0.78, 1], [1.05, 0], [1.5, 0]],
        "head_pitch": [[0, 0], [0.4, 10], [0.7, -12], [1.1, 6], [1.5, 0]],
        "flap": [[0, 0], [0.45, 0], [0.70, 1], [1.0, 1], [1.25, 0]]}},
    "reach": {"length": 1.8, "tracks": {
        "reach": [[0, 0], [.60, 1], [1.12, .92], [1.8, 0]],
        "head_pitch": [[0, 0], [.58, 7], [1.12, 5], [1.8, 0]]}},
    "grasp": {"length": 1.8, "tracks": {
        "reach": [[0, 0], [.66, 1], [1.13, .86], [1.8, 0]],
        "finger_curl": [[0, 0], [.64, 0], [.94, 1], [1.48, 1], [1.8, 0]],
        "grasp": [[0, .09], [.52, .92], [.74, .95], [.92, 0], [1.55, 0], [1.8, .09]]}},
    "takeoff": {"length": 1.0, "tracks": {
        "crouch": [[0, 0], [.20, .10], [.37, 0], [1, 0]],
        "jump": [[0, 0], [.37, 0], [.56, .72], [1, .72]],
        "flap": [[0, 0], [.44, 0], [.66, 1], [1, 1]]}},
    "walk_halt": {"length": 1.5, "tracks": {}},
    "peck": {"length": .75, "tracks": {
        "crouch": [[0, 0], [.22, .13], [.40, .09], [.75, 0]],
        "head_pitch": [[0, 0], [.24, 48], [.40, 22], [.75, 0]],
        "mouth": [[0, 0], [.21, .52], [.29, 0], [.52, .15], [.75, 0]]}},
    "suction_feed": {"length": .65, "tracks": {
        "mouth": [[0, 0], [.12, 1], [.25, .87], [.38, 0], [.65, 0]],
        "fin_brace": [[0, 0], [.11, 1], [.32, 1], [.58, 0], [.65, 0]],
        "operculum": [[0, 0], [.10, 0], [.27, .90], [.38, .72], [.58, 0], [.65, 0]]}},
    "display": {"length": 1.5, "tracks": {
        "spread": [[0, 0], [.43, 1], [1.04, 1], [1.5, 0]]}},
    "regrip": {"length": 1.5, "tracks": {
        "hold": [[0, 0], [.30, 1], [1.20, 1], [1.5, 0]],
        "release": [[0, 0], [.30, 0], [.54, 1], [.91, 1], [1.20, 0], [1.5, 0]],
        "lift_hand": [[0, 0], [.54, 0], [.72, 1], [.91, 0], [1.5, 0]]}},
    "coil": {"length": 2.4, "tracks": {
        "coil": [[0, 0], [1.1, 1], [1.45, 1], [2.4, 0]]}},
    "landing": {"length": .85, "tracks": {
        "crouch": [[0, 0], [.18, .14], [.32, .12], [.85, 0]],
        "head_pitch": [[0, 0], [.2, 8], [.85, 0]]}},
    "startle": {"length": .9, "tracks": {
        "crouch": [[0, 0], [.12, .07], [.32, .05], [.9, 0]],
        "head_pitch": [[0, 0], [.12, -16], [.32, -10], [.9, 0]]}},
    "scan": {"length": 2.0, "tracks": {
        "head_yaw": [[0, 0], [.6, 24], [1.15, 24], [2, 0]],
        "head_tilt": [[0, 0], [.65, 9], [1.15, 9], [2, 0]]}},
    "hand_feed": {"length": 2.0, "tracks": {
        "hand_to_mouth": [[0, 0], [.65, 1], [1.22, 1], [2, 0]],
        "mouth": [[0, 0], [.56, .7], [.85, .85], [1.1, 0], [2, 0]]}},
    "bite": {"length": 1.25, "tracks": {
        "mouth": [[0, 0], [.27, .95], [.42, 1], [.53, 0], [1.25, 0]],
        "head_pitch": [[0, 0], [.30, -12], [.53, 15], [.78, 4], [1.25, 0]]}},
}


# Directional travel: local direction (x, z) for each suffix. The creature faces +Z,
# and +X is its left.
DIRECTIONS = {
    "back": (0.0, -1.0), "left": (1.0, 0.0), "right": (-1.0, 0.0),
    "fwd_left": (.70710678, .70710678), "fwd_right": (-.70710678, .70710678),
    "back_left": (.70710678, -.70710678), "back_right": (-.70710678, -.70710678),
}
STRAFE_4 = ("back", "left", "right")
STRAFE_8 = (*STRAFE_4, "fwd_left", "fwd_right", "back_left", "back_right")
TURNS = {"turn_left_90": 90.0, "turn_right_90": -90.0, "turn_left_180": 180.0, "turn_right_180": -180.0}
CURVE_RATE = {"walk": .6, "run": .9}     # radians per second for walk_turn_* and run_turn_*
TURN_RATE = 1.6                          # peak turn-in-place rate, radians per second
PATH_TURN_RATE = 1.2
SPRAWL_LIMIT = leg_pose.SPRAWL_LIMIT  # see leg_pose.sprawls
SIDESTEP = 3.0      # sideways and turning foot travel counts triple when choosing step rate
SIDESTEP_CAP = 3.2  # quick short steps may reach this multiple of the natural step rate
# The step rate eases toward the rate the travel asks for: over one natural step cycle it
# may change at most by the factor SIDESTEP_CAP (natural to quickest steps, or back).
STEP_RATE_EASE = math.log(SIDESTEP_CAP)
MAX_PELVIS_DROP = .45  # fraction of fitted leg length available to a stride
KNUCKLE_WRIST_TRAVEL = math.radians(15)  # design excursion from the fitted wrist during load
CONTACT_SLIP = .02  # a planted sole pulled this share of its leg length off its plant steps early
STANCE_SHARE = .3   # a foot's sideways half-stride may use this share of its rest distance
                    # from the midline, so feet stay on their own side whatever the stance width


def direction_scale(direction, base="walk", upright=False):
    """Speed relative to forward travel, from an ellipse: full forward, slower
    backward and sideways, smooth in between.

    Runs slow down more than walks, and upright bodies more than wide stances,
    so strides stay within the legs' sideways and backward reach.
    """
    back, side = {("walk", False): (.7, .6), ("walk", True): (.7, .6),
                  ("run", False): (.6, .5), ("run", True): (.45, .4)}[base, upright]
    along = direction.z / (1.0 if direction.z >= 0 else back)
    across = direction.x / side
    return 1.0 / math.sqrt(along * along + across * across)


def _paddles(limb):
    return limb["role"] == "fin" or limb.get("motion_cap") == "paddle"


def _grasps(limb):
    return any(joint.get("role") in ("grip", "digit") for joint in limb.get("jaws", ())) or (
        bool(limb.get("jaws")) and "grasp" in (limb.get("tip_cap"), limb.get("family_cap")))


def _membrane_glider(rig):
    return (sum(l["role"] == "leg" for l in rig["limbs"]) == 4
            and any(p.get("part") == "multianchor_glide_membrane" for p in rig["parts"]))


def available_clips(rig):
    """Baked and previewable clips for the recipe's motion profile and rig."""
    profile = rig.get("locomotion")
    limbs, parts = rig["limbs"], rig["parts"]
    legs = any(limb["role"] == "leg" for limb in limbs)
    arms = any(limb["role"] == "arm" for limb in limbs)
    # Every rig is offered only the clips it has the body for: waving needs an arm and
    # hopping needs legs. (Legless rigs keep walk and run, which slither.)
    eligible = {"idle": True, "walk": True, "run": True, "roar": True, "wave": arms, "hop": legs}
    clips = tuple(clip for clip in LEGACY_CLIPS if eligible[clip])
    mouth = any(part["cap"] == "mouth" and part.get("jaws") for part in parts)
    if rig.get("construction") == "metaball":
        eligible = {"idle": True, "walk": legs, "run": legs, "roar": mouth, "wave": arms, "hop": legs}
        clips = tuple(clip for clip in LEGACY_CLIPS if eligible[clip])
    if arms:
        clips += ("reach",)
    if any(_grasps(limb) for limb in limbs):
        clips += ("grasp",)
    grip_sides = {l["side"] for l in limbs if l["role"] == "arm" and _grasps(l)}
    if {-1., 1.} <= grip_sides:
        clips += ("regrip",)
    if mouth:
        clips += ("bite",)
    if arms and mouth and rig.get("gait") == "humanoid":
        clips += ("hand_feed",)
    if legs:
        clips += ("landing", "startle", "scan", "walk_halt")
    if legs and mouth:
        clips += ("peck",)
    if mouth and profile in WATER_MOTION:
        clips += ("suction_feed",)
    if any(p.get("part") == "cervical_rib_hood" for p in parts):
        clips += ("display",)
    if profile == "flight" and _membrane_glider(rig):
        clips += ("glide",)
    if "bell_center" in rig:
        clips += ("bell_pulse",)
    if "bell_rim" in rig:
        clips += ("rim_retract",)
    if profile == "crawl":
        if not legs and len(rig["spine"]) >= 6 and rig["body_len"] > 6 * max(rig["body_w"], rig["body_h"]):
            clips += ("coil",)
        return clips + ("crawl",)
    swim = SWIM_CLIPS if rig.get("construction") == "metaball" else ("swim",)
    air = (*AIR_MOTION, *AIR_TRANSITIONS) if rig.get("construction") == "metaball" else tuple(AIR_MOTION)
    if profile in ("axial_vertical", "axial_lateral") and len(rig["spine"]) > 1:
        return clips + swim
    if profile == "paddling" and (any(_paddles(limb) for limb in limbs)
                                  or any(part["cap"] == "paddle" for part in parts)):
        return clips + swim
    if profile == "flight" and (any(limb["role"] == "wing" for limb in limbs)
                                or any(part["cap"] == "flap" for part in parts)):
        launch = ("takeoff",) if legs else ()
        return tuple(dict.fromkeys((*clips, *air, *launch)))
    return clips


def clamp(x, a, b):
    return a if x < a else (b if x > b else x)


def rot(axis, angle):
    return Matrix.Rotation(angle, 3, Vector(axis))


def bend_correction(incoming, outgoing, minimum, maximum):
    """Limit a joint without stretching either adjacent span."""
    angle = incoming.angle(outgoing)
    target = clamp(angle, minimum, maximum)
    if abs(angle - target) < 1e-7:
        return Matrix.Identity(3)
    axis = incoming.cross(outgoing)
    if axis.length_squared < 1e-10:
        axis = incoming.cross(RIGHTV)
        if axis.length_squared < 1e-10:
            axis = incoming.cross(UPV)
    return rot(axis, target - angle)


def signed_bend_correction(incoming, outgoing, reference, minimum, maximum):
    """Limit a joint's signed bend without stretching either span.

    The bend is positive about `reference` (the joint's rest bend axis, carried with the
    limb) and negative the other way, as in a part's motion.joints[].bend_deg. With no
    reference (a joint that bends any way), the bend is unsigned.
    """
    axis = incoming.cross(outgoing)
    angle = incoming.angle(outgoing)
    if axis.length_squared < 1e-10:
        if reference is None:
            return bend_correction(incoming, outgoing, minimum, maximum)
        axis, angle = reference, 0.0
    sign = -1.0 if reference is not None and axis.dot(reference) < 0 else 1.0
    target = clamp(sign * angle, minimum, maximum)
    if abs(target - sign * angle) < 1e-7:
        return Matrix.Identity(3)
    return rot(axis, sign * target - angle)


def euler(x, y, z):
    """YXZ Euler basis: Ry * Rx * Rz."""
    return rot(UPV, y) @ rot(RIGHTV, x) @ rot(BACKV, z)


def move_toward(a, b, d):
    return b if abs(b - a) <= d else a + math.copysign(d, b - a)


def smooth(t):
    return t * t * (3 - 2 * t)


def two_span(root, axis, distance, lengths, hint):
    a, b = lengths
    pole = hint - axis * hint.dot(axis)
    if pole.length_squared < 1e-10:
        pole = RIGHTV - axis * RIGHTV.dot(axis)
    if pole.length_squared < 1e-10:
        pole = UPV - axis * UPV.dot(axis)
    along = (a * a - b * b + distance * distance) / (2 * distance)
    bend = math.sqrt(max(0.0, a * a - along * along))
    return root + axis * along + pole.normalized() * bend


class X:
    """Rigid transform: basis b (3x3, may include scale) and origin o."""
    __slots__ = ("b", "o")

    def __init__(self, b=None, o=None):
        self.b = b if b is not None else Matrix.Identity(3)
        self.o = o if o is not None else Vector((0, 0, 0))

    def __matmul__(self, other):
        if isinstance(other, X):
            return X(self.b @ other.b, self.b @ other.o + self.o)
        return self.b @ other + self.o

    def inv(self):
        bi = self.b.inverted_safe()
        return X(bi, -(bi @ self.o))

    def copy(self):
        return X(self.b.copy(), self.o.copy())


def arc(a, b):
    d = a.dot(b)
    if d > 0.99999:
        return Matrix.Identity(3)
    if d < -0.99999:
        axis = a.cross(RIGHTV)
        if axis.length < 1e-4:
            axis = a.cross(UPV)
        return rot(axis.normalized(), math.pi)
    return rot(a.cross(b).normalized(), math.acos(clamp(d, -1.0, 1.0)))


def _vec(v):
    return Vector(v) if not isinstance(v, Vector) else v


class Animator:
    def __init__(self, rig, ground=None):
        """`ground(x, z)` gives the ground height under a recipe-space point; flat at 0 by default."""
        self.rig = rig
        self.membrane_guides = [pair for part in rig["parts"] for pair in part.get("membrane_guides", ())]
        self.ground = ground
        self.ground_pitch = self.ground_roll = 0.0
        self.reach_target = self.reach_arm = None
        self.move_dir = BACKV.copy()     # travel direction in the creature frame
        self.turn_goal = self.path = None
        self.turned = 0.0
        self.variant = ""
        self.rest = [Vector(v) for v in rig["rest"]]
        self.parents = rig["parents"]
        self.clips = available_clips(rig)
        self.locomotion = rig.get("locomotion")
        self.motion_time = 0.0
        self.spine_progress = self._spine_progress()
        n = len(self.rest)
        self.G = [X() for _ in range(n)]
        self.flag = [False] * n
        self.world = X()
        self.time = self.otime = 0.0
        self.speed = self.turn = self.target_speed = self.target_turn = 0.0
        self.clip, self.action, self.action_t = "idle", "", 0.0
        self.look_point = None
        self.hop_from_plant = False
        self.legs, self.arms, self.apps = [], [], []
        self.leg_len = max(rig["leg_len"], 0.05)
        self.gait_clock, self.gait_freq, self.duty, self.profile = 0.0, 1.0, 0.6, "walk"
        self.run_progress = 0.0
        self.slither_phase = self.bob_vel = self.prev_bob = 0.0
        self.air_height = None
        for l in rig["limbs"]:
            J = [Vector(j) for j in l["joints"]]
            lens = [(J[k] - J[k - 1]).length for k in range(1, len(J))]
            st = {"l": l, "bones": l["bones"], "rest_j": J, "lengths": lens, "length": sum(lens), "side": l["side"],
                  "u": l["u"], "sole_local": Vector(l["sole_local"]), "plant": Vector(), "swinging": False, "swing_t": 0.0,
                  "swing_dur": 0.3, "lift": Vector(), "phase": 0.0, "prev_phase": 0.0, "offset": 0.0, "foot": Vector(), "lift_h": 0.1,
                  "tip_frame": Matrix(l.get("tip_frame", [[1, 0, 0], [0, 1, 0], [0, 0, 1]])), "jaws": l.get("jaws", [])}
            # A splayed leg sweeps about its fitted hip-to-foot azimuth.
            # Keep that fore/aft offset at midstance, including reach planning.
            if l["role"] == "leg" and st["side"] and len(J) > 3 and leg_pose.sprawls(J, st["side"], st["length"]):
                st["sprawl_z"] = J[-1].z - J[0].z
            if l.get("pad_roll_surface"):
                st["pad_roll_surface"] = [Vector(p) for p in l["pad_roll_surface"]]
            if "knuckle_local" in l:
                st["knuckle_local"] = Vector(l["knuckle_local"])
                st["knuckle_level"] = st["tip_frame"].col[2].rotation_difference(-UPV).to_matrix()
            if l.get("family") == "wing_feathered":
                # Open the fitted aft-swept humerus to broadside. The mount
                # elevation and apparent radius of the shoulder set how far its
                # underside can dip before the feathers sweep into the torso.
                upper = J[1] - J[0]
                st["flight_sweep"] = clamp(math.atan2(-upper.z, st["side"] * upper.x), 0., math.radians(45))
                _, normal = self._trunk_gap(self._trunk(False), J[0])
                flank = math.asin(clamp(normal.y, -1., 1.)) if normal else 0.
                st["flight_lift"] = clamp(flank, 0., math.atan2(l["radii"][0], upper.length))
            st["bend_ref"] = self._bend_references(J, l)
            st["reach"] = self._straightest_reach(J, l, st["bend_ref"])
            if l.get("contacts"):
                st["contacts"] = {k: Vector(v) for k, v in l["contacts"].items()}
            {"leg": self.legs, "arm": self.arms}.get(l["role"], self.apps).append(st)
        for p in rig["parts"]:
            p["_F"] = Matrix(p["frame"])
            p["_Fi"] = p["_F"].inverted_safe()
        # Upright bipeds walk like people whatever their leg or foot parts: two legs under
        # a body whose spine rises (taller than it is long).
        self.humanoid = len(self.legs) == 2 and self._upright()
        self._setup_gait()
        for arm in self.arms:
            arm["run_hinge"] = None
            if len(arm["lengths"]) == 2:
                root, elbow, wrist = arm["rest_j"]
                # Custom and older rigs may have no declared limit. Their two
                # fitted spans still define an elbow plane unless they are straight.
                arm["run_hinge"] = arm["bend_ref"][0]
                if arm["run_hinge"] is None:
                    axis = (elbow - root).normalized().cross((wrist - elbow).normalized())
                    if axis.length_squared > 1e-8:
                        arm["run_hinge"] = axis.normalized()
            arm["gait_leg"] = min(self.legs, default=None, key=lambda leg:
                abs(leg["u"] - arm["u"]) + (2 if leg["side"] * arm["side"] < 0 else 0))
        self.walk_settle = self._standing_clearance()
        self.run_settle = self._standing_clearance("run")
        self.reset()

    # ---------------------------------------------------------- gait setup
    @staticmethod
    def _bend_references(J, l):
        """Each inner joint's rest bend axis (None where it bends any way or has no limit).

        A straight hinge uses its authored axis, with the nearest bent joint as a fallback.
        """
        limits = l.get("joint_limits") or ()
        any_way = l.get("joint_any") or ()
        axes = []
        for k in range(1, len(J) - 1):
            axis = (J[k] - J[k - 1]).cross(J[k + 1] - J[k])
            axes.append(axis.normalized() if axis.length > 1e-6 * (J[k] - J[k - 1]).length * (J[k + 1] - J[k]).length
                        else None)
        authored = l.get("joint_axes") or ()
        out = []
        for k, axis in enumerate(axes):
            if k >= len(limits) or limits[k] is None or (k < len(any_way) and any_way[k]):
                out.append(None)
                continue
            if axis is None and k < len(authored) and authored[k]:
                span = (J[k + 1] - J[k]).normalized()
                normal = Vector(authored[k])
                normal -= span * normal.dot(span)
                if normal.length_squared > 1e-12:
                    axis = normal.normalized()
            if axis is None:
                bent = [i for i, a in enumerate(axes) if a is not None]
                axis = axes[min(bent, key=lambda i: abs(i - k))] if bent else None
            out.append(axis)
        return out

    @staticmethod
    def _straightest_reach(J, l, references):
        """Root-to-end distance with every inner joint as straight as its limits allow."""
        limits = l.get("joint_limits") or ()
        segments = [J[k + 1] - J[k] for k in range(len(J) - 1)]
        for k in range(min(len(limits), len(J) - 2), 0, -1):
            if limits[k - 1] is None:
                continue
            incoming, outgoing = segments[k - 1], segments[k]
            axis = incoming.cross(outgoing)
            reference = references[k - 1] if k - 1 < len(references) else None
            if reference is None and axis.length_squared < 1e-12:
                continue
            rest = incoming.angle(outgoing)
            if reference is not None and axis.dot(reference) < 0:
                rest = -rest
            low, high = map(math.radians, limits[k - 1])
            turn = rot(reference if reference is not None else axis.normalized(), clamp(0.0, low, high) - rest)
            for i in range(k, len(segments)):
                segments[i] = turn @ segments[i]
        return min(sum(segments, Vector()).length, sum(s.length for s in segments))

    def _joint_limits(self, st, k, incoming, gp):
        """Inner joint k's (1-based) signed limits in radians and its rest bend axis carried
        with the incoming span (None where it bends any way), or None with no limits."""
        limits = st["l"].get("joint_limits") or ()
        if k - 1 >= len(limits) or limits[k - 1] is None:
            return None
        low, high = map(math.radians, limits[k - 1])
        reference = st["bend_ref"][k - 1] if k - 1 < len(st["bend_ref"]) else None
        if reference is not None:
            rj = st["rest_j"]
            rest_in = gp.b @ (rj[k] - rj[k - 1])
            reference = arc(rest_in.normalized(), incoming.normalized()) @ (gp.b @ reference)
        return low, high, reference

    def _limit_bend(self, st, k, incoming, outgoing, gp):
        """Correction keeping inner joint k (1-based) within its limits, or identity."""
        limits = self._joint_limits(st, k, incoming, gp)
        if limits is None:
            return Matrix.Identity(3)
        low, high, reference = limits
        return signed_bend_correction(incoming, outgoing, reference, low, high)

    def _restore_length(self, st, j, gp, length, held):
        """Re-bend one joint not held at a limit, within its own limits, so the chain's
        root-to-end distance is `length` again (a limited joint changed it)."""
        root, n = j[0], len(j)

        def bent(points, k, delta, axis):
            turn = rot(axis, delta)
            return points[:k + 1] + [points[k] + turn @ (p - points[k]) for p in points[k + 1:]]

        for k in range(1, n - 1):
            if k in held:
                continue
            incoming, outgoing = j[k] - j[k - 1], j[k + 1] - j[k]
            limits = self._joint_limits(st, k, incoming, gp)
            axis = incoming.cross(outgoing)
            if axis.length_squared < 1e-12:
                continue
            axis.normalize()
            angle = incoming.angle(outgoing)
            if limits is None:
                lo, hi = 0.0, math.pi * .95
            else:
                low, high, reference = limits
                if reference is not None and axis.dot(reference) < 0:
                    low, high = -high, -low
                lo, hi = max(low, 0.0), max(high, 0.0)
            a, b = lo - angle, hi - angle
            if a >= b:
                continue
            gap = lambda d: (bent(j, k, d, axis)[-1] - root).length - length
            fa, fb = gap(a), gap(b)
            if fa * fb > 0:
                continue
            for _ in range(30):
                mid = .5 * (a + b)
                fm = gap(mid)
                if fa * fm <= 0:
                    b = mid
                else:
                    a, fa = mid, fm
            return bent(j, k, .5 * (a + b), axis)
        return j

    def _upright(self):
        """True when the body's spine rises more than it runs fore and aft (stands upright)."""
        points = [self.rest[b] for b in self.rig["spine"]]
        if len(points) < 2:
            return False
        rise = max(p.y for p in points) - min(p.y for p in points)
        run = max(p.z for p in points) - min(p.z for p in points)
        return rise > run

    def _setup_gait(self):
        n = len(self.legs)
        if n == 0:
            self.walk_speed = clamp(self.rig["body_len"] * 0.35, 0.2, 2.0)
            self.run_speed = self.walk_speed * 2.2
            return
        groups = {}
        for st in self.legs:
            groups.setdefault(st["l"]["uid"], []).append(st)
        keys = sorted(groups, key=lambda k: groups[k][0]["u"])
        P = len(keys)
        for gi, k in enumerate(keys):
            for st in groups[k]:
                left, center = st["side"] >= 0.0, st["side"] == 0.0
                if n == 1:
                    off = 0.0
                elif P == 1:
                    off = 0.0 if left else 0.5
                elif P == 2:
                    off = (0.0 if left else 0.5) + (0.25 if gi == 1 else 0.0)
                else:
                    off = ((gi % 2) * 0.5 + gi * 0.06 + (0.0 if left else 0.5)) % 1.0
                if center and n > 1:
                    off = (gi * 0.5 + 0.25) % 1.0
                st["offset"] = st["walk_offset"] = off
                st["run_offset"] = (((0.0 if left else 0.5) + (0.5 if gi == 1 else 0.0)) % 1.0) if P == 2 else off
        L = self.leg_len
        cap = self._stride_cap()
        # A sprawling leg sweeps around its hip, so its stride is the chord of a sweep of
        # 30 degrees either side; the creature keeps its speed by stepping faster (up to
        # 1.6 times its natural rate).
        self.step_boost = 1.0
        sweep = min((2 * math.hypot((st["rest_j"][-1] - st["rest_j"][0]).x, (st["rest_j"][-1] - st["rest_j"][0]).z)
                     * math.sin(math.radians(30)) for st in self.legs
                     if leg_pose.sprawls(st["rest_j"], st["side"], st["length"], SPRAWL_LIMIT)), default=math.inf)
        for leg in self.legs:
            if "sprawl_z" in leg:
                root, toe = leg["rest_j"][0], leg["rest_j"][-1]
                # Limit the fore/aft sweep using its transverse lever arm.
                # An oblique foot reaches the flank sooner than a broadside one.
                span = abs(toe.x - root.x)
                if span > .05 * leg["length"]:
                    sweep = min(sweep, 2 * span * math.tan(math.radians(22.5)))
            if "knuckle_level" in leg and len(leg["lengths"]) == 2:
                root = leg["rest_j"][0]
                height = root.y - .1 * L   # same planning height as _stride_cap
                ends = [self._knuckle_wrist_z(leg, height, angle) for angle in (-KNUCKLE_WRIST_TRAVEL, KNUCKLE_WRIST_TRAVEL)]
                # Leave the same 10% reach reserve as _stride_cap for torso motion.
                travel = max(.02 * L, .9 * abs(ends[1] - ends[0]))
                sweep = min(sweep, travel)
        stride = min(.6 * L, cap, sweep)
        point_cap = self._fit_point_footprints(stride, cap)
        sweep = min(sweep, point_cap)
        if sweep < min(.6 * L, cap):
            self.step_boost = min(min(.6 * L, cap) / sweep, 1.6)
            cap = sweep
        cap = min(cap, point_cap)
        strides = {"walk": min(.6 * L, cap), "run": min(.95 * L, cap)}
        if self.humanoid:
            for leg in self.legs:
                if "knuckle_level" in leg:
                    continue
                # Place the fitted sole below the hip. A long foot gives its
                # ankle different reach at heel strike and toe-off.
                leg["stance_ankles"] = {}
                reach = .985 * leg["reach"]
                for profile in strides:
                    if profile == "walk" and "walk_sole_z" not in leg["l"]:
                        # Unmeasured custom feet retain their authored walk neutral.
                        continue
                    samples = list(self._stance_ankles(leg, profile))
                    leg["stance_ankles"][profile] = samples
                    for fraction, ankle in samples:
                        if abs(fraction) < 1e-6:
                            continue
                        dy = min(0., ankle.y + MAX_PELVIS_DROP * L)
                        room = math.sqrt(max(0., reach ** 2 - ankle.x ** 2 - dy ** 2))
                        half = (room - math.copysign(1., fraction) * ankle.z) / abs(fraction)
                        strides[profile] = min(strides[profile], 2 * max(half, .02 * L))
        self.walk_speed = strides["walk"] * self._freq("walk") / self._duty("walk")
        self.run_speed = strides["run"] * self._freq("run") / self._duty("run")

    def _stance_ankles(self, leg, profile):
        """Ankle relative to the hip for a centered footprint, before stride travel."""
        root, end = leg["rest_j"][0], leg["rest_j"][-1]
        sole = leg["sole_local"]
        center = leg["l"].get("walk_sole_z", sole.z) if profile == "walk" else sole.z
        contact = Vector((end.x + sole.x - root.x, -root.y, leg.get("sprawl_z", 0.) + sole.z - center))
        for k in range(17):
            t = k / 16
            pitch, pivot = self._foot_roll(leg, stance_phase=t, profile=profile)
            basis = self._foot_basis(leg, pitch)
            yield 1 - 2 * t, contact - sole + pivot - basis @ pivot

    def _fit_point_footprints(self, stride, reach_cap):
        """Spread crowded tarsal footprints along the body while their mounts remain reachable."""
        tracks = {}
        for leg in self.legs:
            if leg["l"].get("stance") != "point" or not leg["side"]:
                continue
            joints = leg["rest_j"]
            ankle = joints[-1]
            points = [joints[-2], ankle, ankle + leg["sole_local"]]
            points.extend(ankle + offset for offset in leg.get("contacts", {}).values())
            radius = max((leg["l"].get("radii") or ())[-2:], default=0.)
            # Center the footprint at its planned stance offset. Keep the
            # whole terminal link and claw clear when both strides approach.
            shift = joints[0].z + leg.get("sprawl_z", 0.) - ankle.z
            bounds = (min(p.x for p in points) - radius, max(p.x for p in points) + radius,
                      min(p.z for p in points) + shift - radius, max(p.z for p in points) + shift + radius)
            tracks.setdefault(leg["side"], []).append((joints[0].z, bounds, leg))
        cap = math.inf
        for track in tracks.values():
            ordered = sorted(track, key=lambda row: row[0])
            gaps = []
            for i, (_, rear, _) in enumerate(ordered):
                for j in range(i + 1, len(ordered)):
                    front = ordered[j][1]
                    if rear[0] <= front[1] and front[0] <= rear[1]:
                        gaps.append((i, j, front[2] - rear[3]))
            # Solve the required spacing from each end. Their average shares
            # the extra room between the front and rear of each crowded row.
            forward = [0.] * len(ordered)
            backward = [0.] * len(ordered)
            for i, j, gap in gaps:
                forward[j] = max(forward[j], forward[i] + stride - gap)
            for i, j, gap in reversed(gaps):
                backward[i] = min(backward[i], backward[j] - stride + gap)
            # Keep the mount inside the step and both endpoints inside the
            # fitted reach budget. Shorten the stride only for residual crowding.
            room = .5 * min(stride, max(0., reach_cap - stride))
            shifts = [clamp((a + b) * .5, -room, room) for a, b in zip(forward, backward)]
            for (_, _, leg), shift in zip(ordered, shifts):
                leg["footprint_shift"] = shift
            for i, j, gap in gaps:
                cap = min(cap, max(.02 * self.leg_len, gap + shifts[j] - shifts[i]))
        return cap

    def _stride_cap(self):
        half = float("inf")
        for st in self.legs:
            rj = st["rest_j"]
            hip = rj[0] - Vector((0, 0.1 * self.leg_len, 0))
            v = rj[-1] - hip
            v.z = st.get("sprawl_z", 0.)
            R = (.985 if self.humanoid else .94) * st["reach"]   # the same reach _standing_clearance plans for
            disc = v.z * v.z - (v.length_squared - R * R)
            if disc <= 0:
                half = min(half, 0.02)
                continue
            half = min(half, -v.z + math.sqrt(disc), v.z + math.sqrt(disc))
        return 2.0 * max(half, 0.02) * 0.9

    def _standing_clearance(self, profile="walk"):
        """Choose one reachable pelvis height for the stride before any foot swings."""
        drop = 0.0
        speed = self.run_speed if profile == "run" else self.walk_speed
        half_stride = speed * self._duty(profile) / self._freq(profile) * .5
        for leg in self.legs:
            hip, sole = leg["rest_j"][0], leg["rest_j"][-1]
            horizontal = math.hypot(sole.x - hip.x, abs(leg.get("sprawl_z", 0.)) + half_stride)
            reach = (.985 if self.humanoid else .94) * leg["reach"]
            vertical = math.sqrt(max(0.0, reach * reach - horizontal * horizontal))
            drop = max(drop, hip.y + leg["sole_local"].y - vertical)
            for travel_fraction, ankle in leg.get("stance_ankles", {}).get(profile, ()):
                fore_aft = ankle.z + travel_fraction * half_stride
                vertical = math.sqrt(max(0., reach ** 2 - ankle.x ** 2 - fore_aft ** 2))
                drop = max(drop, -ankle.y - vertical)
        return min(drop, MAX_PELVIS_DROP * self.leg_len)

    def _duty(self, p):
        if p == "crawl":
            return max(.75, self._duty("walk"))
        n = len(self.legs)
        if n == 1:
            return 0.45 if p == "walk" else 0.35
        if p == "run":
            return 0.38 if n == 2 else (0.42 if n <= 4 else 0.45)
        return 0.6 if n == 2 else (0.75 if n == 4 else 0.65 if n <= 4 else 0.55)

    def _freq(self, p):
        if p == "crawl":
            return .67 * self._freq("walk")
        if self.humanoid:
            # Human stride cycles scale with leg length like any pendulum: about 1.1 sqrt(L)
            # seconds walking and 0.77 sqrt(L) running (L in metres).
            return 1 / ((.77 if p == "run" else 1.1) * math.sqrt(self.leg_len))
        s = (1.1 if p == "walk" else 1.75) * getattr(self, "step_boost", 1.0)
        if len(self.legs) == 1:
            s *= 0.9
        return s / math.sqrt(self.leg_len)

    def cycle_length(self):
        if self.clip == "rim_retract":
            return .73
        if self.clip == "bell_pulse":
            return 1.6
        if self.clip in SWIM_CLIPS:
            return WATER_MOTION[self.locomotion][0] * (2 if self.clip == "swim_turn" else 1)
        if self.clip in AIR_MOTION:
            return AIR_MOTION[self.clip][0]
        if self.clip in AIR_TRANSITIONS:
            return AIR_TRANSITION_LENGTH
        if self.clip in GROUND_CLIPS and not self.legs:
            return 1.0 / max(self._slither_rate(), 0.05)
        return 1.0 / max(self._freq(self.profile), 0.01)

    # ------------------------------------------------------------ control
    def _ground(self, p):
        return Vector((p.x, self.ground(p.x, p.z) if self.ground else 0.0, p.z))

    def set_reach_target(self, point, limb=None):
        """Reach the arm nearest `point` (recipe space), or arm `limb`, toward it during the reach clip."""
        arms = [st for st in self.arms if limb is None or st["l"]["uid"] == limb]
        if not arms:
            names = ", ".join(sorted({st["l"]["uid"] for st in self.arms}))
            if limb and names:
                raise ValueError(f"No arm {limb!r} to reach with; arms: {names}")
            raise ValueError("The creature has no arms to reach with")
        self.reach_target = Vector(point)
        self.reach_arm = min(arms, key=lambda st: (self.world @ st["rest_j"][0] - self.reach_target).length)
        if "reach" not in self.clips:
            self.clips = (*self.clips, "reach")

    def _terrain_sample(self):
        """Ground height under the supports and the slope along and across the body."""
        legs = self.legs
        if legs:
            prints = [self._rest_footprint(st, 0.0) for st in legs]
            height = sum(p.y for p in prints) / len(prints)
        else:
            height = self._ground(self.world.o).y
        half_length = max(.5 * self.rig["body_len"], .05)
        half_width = max(.5 * self.rig["body_w"], .05)
        at = lambda local: self._ground(self.world @ local).y
        pitch = math.atan2(at(Vector((0, 0, half_length))) - at(Vector((0, 0, -half_length))), 2 * half_length)
        roll = math.atan2(at(Vector((half_width, 0, 0))) - at(Vector((-half_width, 0, 0))), 2 * half_width)
        return height, pitch, roll

    def _follow_ground(self, dt):
        """Carry the body over the terrain: height follows the supports, and the torso tilts with the slope."""
        height, pitch, roll = self._terrain_sample()
        follow = 1.0 if dt is None else 1.0 - math.exp(-10.0 * dt)
        tilt = 1.0 if dt is None else 1.0 - math.exp(-6.0 * dt)
        self.world.o.y += (height - self.world.o.y) * follow
        self.ground_pitch += (pitch - self.ground_pitch) * tilt
        self.ground_roll += (roll - self.ground_roll) * tilt

    def reset(self):
        self.time = self.otime = self.gait_clock = self.motion_time = self.tail_clock = 0.0
        self.motion_basis = self.world.b.copy()
        if self.ground:
            self._follow_ground(None)
        self._plant_feet()
        self.pose()

    def _plant_feet(self):
        for st in self.legs:
            home = self._home(st) if "knuckle_level" in st else st["rest_j"][-1] + st["sole_local"]
            st["plant"] = self._ground(self.world @ home)
            st["foot"] = st["plant"].copy()
            st["swinging"] = False
            st["phase"] = st["prev_phase"] = st["offset"]
            st["stance_t"] = 0.0

    def ground_variant(self, name):
        """Describe a directional, curving or turning clip name, or None if this rig can't play it."""
        if not self.legs:
            return None
        if name in TURNS and "walk" in self.clips:
            return {"turn": math.radians(TURNS[name])}
        base, _, rest = name.partition("_")
        if base not in ("walk", "run") or base not in self.clips:
            return None
        if rest in DIRECTIONS:
            x, z = DIRECTIONS[rest]
            return {"base": base, "direction": Vector((x, 0.0, z))}
        if rest in ("turn_left", "turn_right"):
            return {"base": base, "curve": CURVE_RATE[base] * (1 if rest == "turn_left" else -1)}
        return None

    def can_play(self, name):
        return name in self.clips or self.ground_variant(name) is not None

    def _play_variant(self, name, spec):
        if "turn" in spec:
            self.play("idle")
            self.variant = name
            self.turn_goal, self.turned = spec["turn"], 0.0
            return True
        # Re-selecting a course or changing gait along it carries the current
        # stride. A fresh directional clip still starts at its steady speed.
        same_course = self.moving() and self.variant.partition("_")[2] == name.partition("_")[2]
        self.play(spec["base"])
        self.variant = name
        if "direction" in spec:
            self.move_dir = spec["direction"].copy()
            upright = self.humanoid or len(self.legs) <= 2
            speed = self.target_speed * direction_scale(self.move_dir, spec["base"], upright)
            limit = self._sideways_speed_limit(self._duty(spec["base"]))
            if limit and abs(self.move_dir.x) > 1e-6:
                speed = min(speed, limit / abs(self.move_dir.x))
            self.target_speed = speed
            if not same_course:
                self.speed = speed
                self._prime()
        if "curve" in spec:
            self.target_turn = spec["curve"]
            if not same_course:
                self.turn = self.target_turn
        return True

    def follow_path(self, points, base="walk"):
        """Steer along recipe-space points (x, z), starting from the current position, and stop at the end."""
        if not self.legs or base not in self.clips:
            raise ValueError(f"Path walks need legs and the {base!r} clip")
        if len(points) < 1:
            raise ValueError("A path needs at least one point")
        self.play(base)
        self.variant = base + "_path"
        self.path = [Vector((float(x), 0.0, float(z))) for x, z in points]
        self.path_index = 0
        self.path_speed = self.target_speed
        self.path_done = False

    def _steer_path(self):
        here = Vector((self.world.o.x, 0.0, self.world.o.z))
        look = max(.5 * self.rig["body_len"], .4 * self.leg_len, .1)
        last = len(self.path) - 1
        while self.path_index < last and (self.path[self.path_index] - here).length < look:
            self.path_index += 1
        target = self.path[self.path_index] - here
        remaining = (self.path[-1] - here).length
        facing = self.world.b @ BACKV
        error = math.atan2(target.x, target.z) - math.atan2(facing.x, facing.z)
        error = (error + math.pi) % TAU - math.pi
        limit = self._turn_limit(PATH_TURN_RATE, factor=1.5)
        self.target_turn = clamp(2.5 * error, -limit, limit)
        slow = clamp(1.0 - abs(error) / .8, .1, 1.0)     # slow right down for sharp turns
        if self.path_index == last:
            slow *= clamp(remaining / max(look, .01), 0.0, 1.0)
            if remaining < .05 * max(self.rig["body_len"], .2):
                self.path_done = True
        self.target_speed = 0.0 if self.path_done else self.path_speed * slow

    def _turn_limit(self, cap, factor=.5):
        """Peak turn rate: long bodies swing their feet further when turning, so they turn more slowly.

        The feet's sideways travel while turning must also fit inside the stance
        (see _sideways_speed_limit), so narrow stances turn more slowly too.
        """
        reach = max(.5 * self.rig["body_len"], .05)
        rate = clamp(factor * self.leg_len / reach, .3, cap)
        sideways = self._sideways_speed_limit()
        return min(rate, sideways / reach) if sideways else rate

    def motion_done(self):
        """True once a turn in place or a path walk has finished and the feet have settled."""
        settled = abs(self.turn) < .02 and abs(self.speed) < .02 and not any(st["swinging"] for st in self.legs)
        if self.turn_goal is not None:
            return abs(self.turn_goal - self.turned) < math.radians(.1) and settled
        if self.path is not None:
            return self.path_done and settled
        return False

    def play(self, name):
        if name not in self.clips:
            spec = self.ground_variant(name)
            return self._play_variant(name, spec) if spec else False
        self.move_dir = BACKV.copy()
        self.turn_goal = self.path = None
        self.variant = ""
        if name == "walk_halt":
            if not self.moving() or self.clip != "walk":
                self.play("walk")
            self.play("idle")
            self.action, self.action_t = name, 0.0
            return True
        if name in ACTIONS:
            if self.clip in FREE_CLIPS:
                self.play("idle")
            # A hop can also overlay a moving gait. Only the standing action
            # starts from a fixed sole and can time its launch to that plant.
            self.hop_from_plant = (name == "hop" and len(self.legs) == 1
                                   and not self.moving() and not self.legs[0]["swinging"])
            if name == "regrip":
                self.grip_pose = [pose.copy() for pose in self.G]
                self.clip = "idle"
                self.speed = self.target_speed = self.turn = self.target_turn = 0.
            self.action, self.action_t = name, 0.0
            return True
        was_free = self.clip in FREE_CLIPS
        moving_change = (self.legs and self.clip in ("idle", "walk", "run")
                         and self.profile in ("walk", "run") and name in ("walk", "run")
                         and self.moving())
        self.clip = name
        if moving_change:
            self.profile = name
            self.target_speed = self.run_speed if name == "run" else self.walk_speed
            return True
        if name in FREE_CLIPS:
            self.action = ""
            self.motion_time = 0.0
            self.motion_basis = self.world.b.copy()
            self.target_speed = self.speed = self._free_speed(0.0)
            self.turn = self.target_turn = 0.0
            self.pose()
            return True
        if name == "walk":
            self.target_speed = self.speed = self.walk_speed
            self.profile = "walk"
        elif name == "run":
            self.target_speed = self.speed = self.run_speed
            self.profile = "run"
        elif name == "crawl":
            self.target_speed = self.speed = CRAWL_SPEED_FACTOR * self.walk_speed
            self.gait_clock = self.slither_phase = 0.0
            self.profile = "crawl"
        else:
            self.target_speed = 0.0
            if self.profile == "crawl":
                self.profile = "walk"
        self._apply_profile()
        if name in GROUND_CLIPS:
            self._prime()
            if name == "crawl" and not self.legs:
                self.pose()
        elif was_free:
            self.speed = self.turn = self.target_turn = 0.0
            self._plant_feet()
            self.pose()
        return True

    @property
    def run_weight(self):
        """Smooth walk/run mix; fractional only during a moving gait change."""
        return smooth(self.run_progress)

    def _transition_step(self, dt):
        target = float(self.profile == "run")
        if self.run_progress == target:
            return
        # Give each loaded leg at least half a walking stride to change gait,
        # and carry the transition through the normal acceleration interval.
        duration = max(.5 / self._freq("walk"), abs(self.run_speed - self.walk_speed) / (3 * max(self.walk_speed, .3)))
        self.run_progress = move_toward(self.run_progress, target, dt / duration)
        weight = self.run_weight
        self.duty = (1 - weight) * self._duty("walk") + weight * self._duty("run")
        for st in self.legs:
            walk, run = st["walk_offset"], st["run_offset"]
            delta = (run - walk + .5) % 1.0 - .5
            st["offset"] = (walk + weight * delta) % 1.0

    def _apply_profile(self):
        self.run_progress = float(self.profile == "run")
        self.duty = self._duty(self.profile)
        profile = "walk" if self.profile == "crawl" else self.profile
        for st in self.legs:
            st["offset"] = st.get(profile + "_offset", st["offset"])

    def _lift_height(self):
        if self.profile == "crawl":
            lift = self.leg_len * .10
        elif self.humanoid:
            lift = self.leg_len * (.11 if self.profile == "walk" else .15)
        else:
            lift = self.leg_len * (.16 if self.profile == "walk" else .18)
        # Cap recovery by hip clearance. An arched leg folds its distal
        # article toward the flank sooner than a leg hanging below the body.
        for leg in self.legs:
            height = leg["rest_j"][0].y - (leg["rest_j"][-1] + leg["sole_local"]).y
            lift = min(lift, height * (.22 if "sprawl_z" in leg else .35))
        return lift

    def _gait_reference(self):
        """Nominal cadence and speed for the current walk/run mixture."""
        if self.profile == "crawl":
            return self._freq("crawl"), CRAWL_SPEED_FACTOR * self.walk_speed
        weight = self.run_weight
        cadence = (1 - weight) * self._freq("walk") + weight * self._freq("run")
        return cadence, (1 - weight) * self.walk_speed + weight * self.run_speed

    def _step_freq(self):
        """Stepping rate for the current travel and turn.

        Forward strides keep the gait's natural length. Sideways travel and turning
        swing the feet across the body, so they count triple: steps get shorter and
        quicker, the way animals sidestep, and feet stay on their own side.
        """
        f, ref = self._gait_reference()
        across = abs(self.speed * self.move_dir.x)
        along = abs(self.speed * self.move_dir.z)
        turning = abs(self.turn) * .5 * self.rig["body_len"]
        sidestep = SIDESTEP * max(across, turning)
        pace = max(along, sidestep)
        cap = SIDESTEP_CAP if sidestep > along else 1.6
        freq = max(f * clamp(pace / max(ref, 0.01), 0.0, cap), 0.6 * f)
        # Sideways half-strides must also fit inside the creature's own stance.
        width = self._stance_half_width()
        if width and max(across, turning) > 1e-6:
            needed = max(across, turning) * self.duty / (2 * STANCE_SHARE * width)
            freq = max(freq, min(needed, SIDESTEP_CAP * f))
        return freq

    def _ease_step_rate(self, dt):
        """Move the step rate toward _step_freq without jumping.

        Over one natural step cycle the rate may change at most by the factor
        SIDESTEP_CAP, so a turn or a sidestep quickens the steps over about one cycle
        instead of from one frame to the next.
        """
        target = self._step_freq()
        most = STEP_RATE_EASE * self._freq(self.profile) * dt
        change = math.log(max(target, 1e-6) / max(self.gait_freq, 1e-6))
        self.gait_freq = max(self.gait_freq, 1e-6) * math.exp(clamp(change, -most, most))

    def _turn_for_step_rate(self, freq):
        """Fastest turn whose foot travel steps at `freq` can keep up with (see _step_freq).

        The step rate eases, so a turn only quickens as fast as the steps do; the planted
        feet then never sweep further across the stance than at a steady turn.
        """
        f, ref = self._gait_reference()
        if freq >= SIDESTEP_CAP * f - 1e-9:
            return float("inf")
        turning = freq * ref / (f * SIDESTEP)
        width = self._stance_half_width()
        if width:
            turning = min(turning, freq * 2 * STANCE_SHARE * width / max(self.duty, 1e-6))
        return turning / max(.5 * self.rig["body_len"], 1e-6)

    def _stance_half_width(self):
        """Smallest rest distance of a paired foot from the body midline, or None."""
        widths = [abs(st["rest_j"][-1].x) for st in self.legs if st["side"]]
        width = min(widths, default=0.0)
        return width if width > .02 * self.leg_len else None

    def _sideways_speed_limit(self, duty=None):
        """Sideways speed at which the quickest steps still fit inside the stance."""
        width = self._stance_half_width()
        if not width:
            return None
        duty = self.duty if duty is None else duty
        return 2 * STANCE_SHARE * width * SIDESTEP_CAP * self._freq(self.profile) / max(duty, 1e-6)

    def _prime(self):
        """Start a gait in its steady state, as if already walking."""
        if not self.legs:
            return
        self.gait_freq = self._step_freq()
        stride = self.speed * self.duty / self.gait_freq
        fwd = self.world.b @ self.move_dir
        for st in self.legs:
            p = (self.gait_clock + st["offset"]) % 1.0
            st["phase"] = st["prev_phase"] = p
            rest_fp = self._rest_footprint(st, 0.0)
            st["stance_t"] = p / self.duty if p < self.duty else 0.0
            if p < self.duty:
                st["swinging"] = False
                st["plant"] = self._ground(rest_fp + fwd * stride * (0.5 - p / self.duty))
                st["foot"] = st["plant"].copy()
            else:
                s = (p - self.duty) / (1.0 - self.duty)
                st["swinging"] = True
                st["swing_dur"] = (1.0 - self.duty) / self.gait_freq
                st["swing_t"] = s
                st["lift_h"] = self._lift_height()
                st["lift"] = self._ground(rest_fp + fwd * (-0.5 * stride - self.speed * s * st["swing_dur"]))
                st["plant"] = st["lift"].copy()
                self._swing_foot(st, s, True)
        self.pose()

    def drive(self, forward, turn_rate, running):
        self.target_speed = forward * (self.run_speed if running else self.walk_speed)
        self.target_turn = turn_rate
        want = "run" if running and forward > 0.5 else "walk"
        if want != self.profile:
            moving_change = self.legs and self.moving() and self.profile in ("walk", "run")
            self.profile = want
            if not moving_change:
                self._apply_profile()

    def advance_to(self, t, dt=1.0 / 30.0):
        while self.time < t - 1e-6:
            self.step(min(dt, t - self.time))

    # -------------------------------------------------------------- update
    def moving(self):
        return abs(self.speed) > 0.02 or abs(self.turn) > 0.05

    def step(self, dt):
        self.time += dt
        if self.clip in FREE_CLIPS:
            self._step_free(dt)
            self.pose()
            return
        if self.turn_goal is not None:
            limit = self._turn_limit(TURN_RATE, factor=2.0)
            self.target_turn = clamp(3.0 * (self.turn_goal - self.turned), -limit, limit)
        elif self.path is not None:
            self._steer_path()
        self.speed = move_toward(self.speed, self.target_speed, dt * max(self.walk_speed, 0.3) * 3.0)
        accel = 4.0
        if self.turn_goal is not None and self.legs:
            # A turn in place reaches full rate over one step cycle, so the planted feet
            # get to step before the body has yawed far over them.
            accel = min(accel, self._turn_limit(TURN_RATE, factor=2.0) * max(self.gait_freq, .5))
        self.turn = move_toward(self.turn, self.target_turn, dt * accel)
        if self.legs:
            most = self._turn_for_step_rate(self.gait_freq * math.exp(STEP_RATE_EASE * self._freq(self.profile) * dt))
            self.turn = clamp(self.turn, -most, most)
        self.turned += self.turn * dt
        posed_world = self.world.copy()     # where the body stood for the current pose
        self.world.b = self.world.b @ rot(UPV, self.turn * dt)
        self.world.o = self.world.o + (self.world.b @ self.move_dir) * self.speed * dt
        if self.ground:
            self._follow_ground(dt)
        if self.action:
            self.action_t += dt
            if self.action_t > ACTIONS[self.action]["length"] + 1e-8:
                if self.action == "takeoff":
                    self.play("fly")
                    return
                self.action = ""
        if self.action == "regrip":
            # Resume idle from the phase of the captured contact pose.
            self.pose()
            return
        self._gait(dt, posed_world)
        # Body sway and the tail keep time with the gait, but never faster than the gait's
        # natural step rate: the quick short steps of a sidestep or a turn don't whip them.
        paced = min(self.gait_freq, self._freq(self.profile))
        if self.clip == "crawl":
            self.otime = IDLE_LOOP * (self.gait_clock if self.legs else self.slither_phase)
            self.tail_clock += dt * 2.0 * (paced if self.legs else self._slither_rate())
        else:
            idle_w = clamp(1.0 - abs(self.speed) / max(self.walk_speed, 0.01) * 1.5, 0.0, 1.0)
            rate = (paced * IDLE_LOOP) if self.legs else 1.0
            self.otime += dt * (rate + (1.0 - rate) * idle_w)
            # The tail wags twice per step cycle when walking, twice per idle loop at rest.
            self.tail_clock += dt * 2.0 * (rate + (1.0 - rate) * idle_w) / IDLE_LOOP
        self.pose()

    def _free_speed(self, at):
        if self.clip in ("bell_pulse", "rim_retract"):
            return 0.0
        if self.clip in SWIM_CLIPS:
            rate = WATER_MOTION[self.locomotion][1]
        elif self.clip in AIR_TRANSITIONS:
            start, end = AIR_TRANSITIONS[self.clip]
            mix = smooth(clamp(at / AIR_TRANSITION_LENGTH, 0.0, 1.0))
            rate = (1 - mix) * AIR_MOTION[start][1] + mix * AIR_MOTION[end][1]
        else:
            rate = AIR_MOTION[self.clip][1]
        return rate * self.rig["body_len"]

    def _free_heading(self, at):
        if self.clip != "swim_turn":
            return 0.0
        return math.radians(30) * smooth(clamp(at / self.cycle_length(), 0.0, 1.0))

    def _step_free(self, dt):
        a = self.motion_time
        b = a + dt
        mid = (a + b) * .5
        middle = self.motion_basis @ rot(UPV, self._free_heading(mid))
        final = self.motion_basis @ rot(UPV, self._free_heading(b))
        v0 = (self.world.b @ BACKV) * self._free_speed(a)
        vm = (middle @ BACKV) * self._free_speed(mid)
        v1 = (final @ BACKV) * self._free_speed(b)
        self.world.o += (v0 + 4 * vm + v1) * (dt / 6)
        self.world.b = final
        self.speed = self._free_speed(b)
        self.motion_time = b

    def _slither_rate(self):
        # The wave runs back along the body a quarter faster than the body travels (the
        # body slips a little), and keeps going slowly while turning on the spot.
        return max(1.25 * abs(self.speed) / self._slither_wave()[0], 0.25 if self.moving() else 0.0)

    def _out_of_reach(self, st, posed_world):
        """True when the current pose could not keep this planted foot on its plant.

        A stance that outlasts the leg's reach (the body has travelled on while the step
        rate was still low) pulls the sole off its plant; the foot then steps early
        rather than skate.
        """
        if posed_world is None:
            return False
        sole = posed_world @ self._contact(st)
        return (sole - st["plant"]).length > CONTACT_SLIP * st["length"]

    def _contact(self, st):
        """Where the foot meets its plant: the sole, or while the foot rolls (see _foot_roll)
        the heel or toe it turns about, carried to the sole's place on the ground."""
        end = st["bones"][-1]
        if "knuckle_local" in st:
            return self.G[end] @ st["knuckle_local"]
        pivot = st.get("pivot")
        if not pivot:
            return self.G[end] @ st["sole_local"]
        return self.G[end] @ pivot + st["sole_local"] - pivot

    def _gait(self, dt, posed_world=None):
        if not self.legs:
            self.slither_phase += self._slither_rate() * dt
            return
        previous_duty = self.duty
        self._transition_step(dt)
        self._ease_step_rate(dt)
        mv = self.moving()
        if mv:
            self.gait_clock += self.gait_freq * dt
        duty = self.duty
        changing = mv and previous_duty != duty
        for st in self.legs:
            ph = (self.gait_clock + st["offset"]) % 1.0
            prev = st["prev_phase"]
            st["phase"] = st["prev_phase"] = ph
            if changing and st["swinging"] and prev >= previous_duty:
                # An airborne foot keeps its lift point and progress. Retime the
                # distance remaining in its swing to the approaching phase wrap.
                remaining = max(1e-6, 1.0 - st["swing_t"])
                st["swing_dur"] = (1.0 - prev) / (self.gait_freq * remaining)
            crossed = (prev < previous_duty and ph >= duty) or (ph < prev and (prev < previous_duty or ph >= duty))
            if not st["swinging"]:
                home = self._rest_footprint(st, 0.0)
                drift = (st["plant"] - home).length
                lift = (mv and crossed) or (not mv and drift > 0.12 * self.leg_len and not self._neighbor_swinging(st))
                if mv and not lift and st["side"] and not self._neighbor_swinging(st):
                    # A planted foot dragged in toward the midline (as when a turn starts
                    # from standing) steps early, before it crosses under the body.
                    width = self._stance_half_width()
                    outward = self.world.b @ RIGHTV * st["side"]
                    lift = bool(width) and (home - st["plant"]).dot(outward) > .75 * STANCE_SHARE * width
                if mv and not lift and not self._neighbor_swinging(st):
                    lift = self._out_of_reach(st, posed_world)
                if lift:
                    st["swinging"] = True
                    st["swing_dur"] = (1.0 - duty) / self.gait_freq if mv else 0.22 * math.sqrt(self.leg_len)
                    if not mv and self.action == "walk_halt":
                        # Short legs still need time to lower a settling foot into contact.
                        st["swing_dur"] = max(.24, st["swing_dur"])
                    # Only the fraction of this step after toe-off is swing time.
                    st["swing_t"] = ((ph - duty) / (1.0 - duty) - dt / st["swing_dur"]
                                     if mv and crossed and ph >= duty else 0.0)
                    st["lift"] = st["plant"].copy()
                    st["lift_h"] = self._lift_height()
            if st["swinging"]:
                st["swing_t"] += dt / st["swing_dur"]
                # Floating point accumulation can leave a grounded pad one tick
                # short of touchdown, causing it to choose a second landing site.
                s = 1.0 if st["swing_t"] >= 1.0 - 1e-8 else max(0., st["swing_t"])
                target = self._swing_foot(st, s, mv)
                if s >= 1.0:
                    st["swinging"] = False
                    st["plant"] = target
                    st["foot"] = target.copy()
            else:
                st["foot"] = st["plant"].copy()
            # Share of its stance the planted foot has spent (see _foot_roll).
            if st["swinging"]:
                st["stance_t"] = 0.0
            elif changing and ph < duty:
                # Complete the current heel-to-toe roll at the new release
                # phase. A fixed stance duration otherwise releases a bent leg.
                if ph < prev or prev >= previous_duty:
                    st["stance_t"] = ph / duty
                else:
                    left = (duty - ph) / max(previous_duty - prev, 1e-6)
                    st["stance_t"] = 1.0 - (1.0 - st["stance_t"]) * min(1.0, left)
            elif mv:
                st["stance_t"] = st.get("stance_t", ph / max(duty, 1e-6)) + dt * self.gait_freq / max(duty, 1e-6)

    def _swing_foot(self, st, progress, moving):
        # A coarse sample can overshoot touchdown. Predict from the actual
        # contact time inside that step instead of advancing the plant again.
        ahead = (1.0 - st["swing_t"]) * st["swing_dur"]
        if moving:
            ahead += .5 * self.duty / self.gait_freq
        target = self._rest_footprint(st, ahead)
        # A broad paw settles onto its pads with zero vertical speed and
        # acceleration.
        lift_phase = progress
        if "pad_roll_surface" in st:
            lift_phase = progress ** 3 * (10 + progress * (-15 + 6 * progress))
            if self.humanoid and len(st["lengths"]) == 2 and self.profile in ("walk", "run"):
                # As the pelvis vaults onto the other foot, the unloaded paw
                # must rise immediately or the trailing knee locks straight.
                # Recover on the ordinary swing arc and blend back by its apex.
                pickup = (1. - self.run_weight) * (1. - smooth(min(2 * progress, 1.)))
                lift_phase += pickup * (progress - lift_phase)
        arc_height = math.sin(math.pi * lift_phase)
        if "knuckle_level" in st:
            # Lift off and settle with zero vertical velocity at the knuckles.
            arc_height *= arc_height
        st["foot"] = st["lift"].lerp(target, smooth(progress)) + UPV * st["lift_h"] * arc_height
        return target

    def _gait_bob(self, legs):
        """Body height change over the step cycle, for any number of legs.

        A walk (most legs down) vaults over its planted legs: the body is highest when
        they stand under it at mid-stance and lowest when the feet are spread. A run
        (duty under a half) compresses onto each planted leg, lowest at mid-stance, and
        rises while no foot is down (the flight phase).
        """
        planted = [math.sin(math.pi * clamp(st.get("stance_t", 0.0), 0.0, 1.0)) for st in legs if not st["swinging"]]
        L = self.leg_len
        def bob(duty):
            if duty >= .5:
                return .05 * L * (sum(planted) / len(planted) - 2.0 / math.pi) if planted else 0.
            if planted:
                return -.05 * L * min(sum(planted), 1.0)
            return .05 * L * min(math.sin(math.pi * clamp(st["swing_t"], 0.0, 1.0)) for st in legs)

        if 0 < self.run_progress < 1:
            weight = self.run_weight
            return (1 - weight) * bob(self._duty("walk")) + weight * bob(self._duty("run"))
        return bob(self.duty)

    def _neighbor_swinging(self, st):
        if any(o is not st and o["swinging"] and o["l"]["uid"] == st["l"]["uid"] for o in self.legs):
            return True
        return sum(1 for o in self.legs if o["swinging"]) >= max(1, len(self.legs) // 2)

    def _rest_footprint(self, st, ahead):
        fb = self.world.b @ rot(UPV, self.turn * ahead)
        fo = self.world.o + (self.world.b @ self.move_dir) * self.speed * ahead
        return self._ground(fb @ self._home(st) + fo)

    @staticmethod
    def _knuckle_wrist_z(st, shoulder_y, angle):
        """Fore–aft wrist reach from the shoulder for a planted hand, on its fitted elbow side."""
        shoulder, elbow, wrist = st["rest_j"]
        upper = elbow - shoulder
        fore = rot(RIGHTV, angle) @ st["knuckle_level"] @ (wrist - elbow)
        rise = shoulder_y + st["sole_local"].y + fore.y
        across = wrist.x - shoulder.x - fore.x
        sweep = math.sqrt(max(0., upper.length_squared - rise * rise - across * across))
        chord = (wrist - shoulder).normalized()
        bend = upper - chord * upper.dot(chord)
        return fore.z + math.copysign(sweep, bend.z)

    def _home(self, st):
        """A foot's footprint in the body frame. The moving stance centers under
        the hip, except that a sprawling leg retains its authored fore/aft offset."""
        rj = st["rest_j"]
        home = rj[-1] + st["sole_local"]
        speed = self.walk_speed if hasattr(self, "walk_speed") else 0.0
        center_sole = "stance_ankles" in st and self.profile in ("walk", "run")
        if center_sole and self.profile == "run":
            speed = min(speed, self.run_speed)
        weight = clamp(abs(self.speed) / max(speed, 1e-6), 0.0, 1.0) if speed else 0.0
        centered = rj[-1].z - rj[0].z
        if "knuckle_level" in st and len(st["lengths"]) == 2:
            # Center the stance where a level hand continues the fitted forearm.
            # The upper arm takes the remaining reach on its elbow's bend side.
            settle = self.run_settle if self.profile == "run" else self.walk_settle
            hub = self.rest[self.rig["spine"][self.rig["hub"]]]
            pitch = .05 * clamp(self.speed / max(speed, .01), -1., 2.) * self.move_dir.z
            shoulder_y = rj[0].y - settle - pitch * (rj[0].z - hub.z)
            home.z += self._knuckle_wrist_z(st, shoulder_y, 0.) - centered
            return home
        if center_sole:
            # Place the loaded sole under the pelvis at midstance. Centering
            # the ankle puts the foot's full forefoot offset ahead of the hip.
            run_center = st["sole_local"].z
            walk_center = st["l"].get("walk_sole_z", 0.)
            centered += walk_center + self.run_weight * (run_center - walk_center)
        # Carry the torso between the walking tripods. Retain half the
        # splayed ankle's offset at a walk and its full recovery arc at a run.
        sprawl = st.get("sprawl_z", 0.)
        if len(self.legs) >= 6:
            sprawl *= .5 + .5 * self.run_weight
        home.z -= weight * (centered - sprawl)
        home.z += weight * st.get("footprint_shift", 0.)
        return home

    # -------------------------------------------------------------- tracks
    def track(self, name):
        if not self.action:
            return 0.0
        keys = ACTIONS[self.action]["tracks"].get(name)
        if not keys:
            return 0.0
        t = self.action_t
        if t <= keys[0][0]:
            return keys[0][1]
        for i in range(1, len(keys)):
            if t <= keys[i][0]:
                a, b = keys[i - 1], keys[i]
                f = smooth((t - a[0]) / max(b[0] - a[0], 1e-4))
                return a[1] + (b[1] - a[1]) * f
        return keys[-1][1]

    def _single_leg_hop(self, leg):
        """Vertical travel of the trunk and sole, relative to their standing pose."""
        length = leg["length"]
        # Leave some bend at release even on a nearly straight fitted chain.
        hip = leg["rest_j"][0] - UPV * self.walk_settle
        ankle = self.world.inv() @ leg["foot"] - leg["sole_local"]
        offset = hip - ankle
        reach = .975 * leg["reach"]
        vertical = math.sqrt(max(0.0, reach * reach - offset.x ** 2 - offset.z ** 2))
        extension = min(.10 * length, max(0.0, vertical - offset.y))
        preload, absorption = .14 * length, .12 * length
        release, contact = 16 / 30, 32 / 30
        apex = .30 * length
        # The planted push and absorption meet the ballistic arc at its vertical speed.
        speed = 4 * apex / (contact - release)
        push = 2 * (preload + extension) / speed
        catch = 2 * (absorption + extension) / speed
        t = self.action_t
        if t < release - push:
            return -preload * smooth(min(1.0, t / min(.35, release - push))), 0.0
        if t <= release:
            phase = (t - release + push) / push
            return -preload + (preload + extension) * phase ** 2, 0.0
        if t < contact:
            phase = (t - release) / (contact - release)
            flight = 4 * apex * phase * (1 - phase)
            tuck = .18 * length * math.sin(math.pi * phase) ** 2
            return extension + flight, flight + tuck
        if t < contact + catch:
            phase = (t - contact) / catch
            return -absorption + (absorption + extension) * (1 - phase) ** 2, 0.0
        recovery = clamp((t - contact - catch) / .23, 0.0, 1.0)
        return -absorption * (1 - smooth(recovery)), 0.0

    def osc(self, n, phase=0.0):
        return math.sin(TAU * n * self.otime / IDLE_LOOP + phase)

    # ---------------------------------------------------------------- pose
    def _rest_rel(self, i):
        p = self.parents[i]
        return self.rest[i] - (self.rest[p] if p >= 0 else Vector())

    def _carry(self, i, r=None):
        p = self.parents[i]
        gp = self.G[p] if p >= 0 else X()
        return X(gp.b @ r if r is not None else gp.b.copy(), gp @ self._rest_rel(i))

    def _set(self, i, x):
        self.G[i] = x
        self.flag[i] = True

    def _spine_progress(self):
        distances = [0.0]
        bones = self.rig["spine"]
        for rear, front in zip(bones, bones[1:]):
            distances.append(distances[-1] + (self.rest[front] - self.rest[rear]).length)
        return {bone: distance / max(distances[-1], 0.0001) for bone, distance in zip(bones, distances)}

    def _axial_angle(self, progress, phase):
        aft = 1.0 - progress
        return (.045 + .42 * min(aft, 1.2) ** 1.4) * math.sin(phase - 2.8 * aft)

    def _pose_chain(self, st, rotations=(), root_shift=None):
        gp = self.G[st["l"]["parent_bone"]]
        for k, bone in enumerate(st["bones"]):
            posed = self._carry(bone, rotations[k] if rotations else None)
            if k == 0 and root_shift is not None:
                posed.o += gp.b @ root_shift
            if 0 < k < len(st["bones"]) - 1:
                previous = self.G[st["bones"][k - 1]].o
                outgoing = posed.b @ (st["rest_j"][k + 1] - st["rest_j"][k])
                posed.b = self._limit_bend(st, k, posed.o - previous, outgoing, gp) @ posed.b
            self._set(bone, posed)
        self._pose_joint_support(st)

    def _pose_joint_support(self, st):
        bones = st["bones"]
        for k, bone in enumerate(st["l"].get("joint_support", ()), 1):
            incoming = self.G[bones[k - 1]].b.to_quaternion()
            outgoing = self.G[bones[k]].b.to_quaternion()
            self._set(bone, X(incoming.slerp(outgoing, .5).to_matrix(), self.G[bones[k]].o.copy()))

    @staticmethod
    def _paddle_rotation(phase, side, amount):
        # The return stroke feathers the blade while the powered stroke sweeps aft.
        sweep = .46 * math.sin(phase) + .08 * math.sin(2 * phase)
        recover = .25 * math.cos(phase)
        return euler(amount * recover, side * amount * sweep, side * amount * .6 * recover)

    @staticmethod
    def _wing_rotation(mode, phase, side):
        if mode == "glide":
            # Hold the wings open with a shallow dihedral and slow trim.
            return euler(.025 * math.sin(phase), side * -.16, side * (.08 + .025 * math.sin(phase)))
        stroke = .66 * math.sin(phase) + .11 * math.sin(2 * phase)
        return euler(.13 * math.cos(phase), .14 * side * math.cos(phase), side * stroke)

    @staticmethod
    def _hinge_delta(st, joint, amount, axis):
        """Flex toward the authored bend without straightening through it."""
        joints = st["rest_j"]
        if joint < len(joints) - 1:
            incoming = (joints[joint] - joints[joint - 1]).normalized()
            outgoing = (joints[joint + 1] - joints[joint]).normalized()
            hinge = incoming.cross(outgoing)
            if hinge.length_squared > 1e-8:
                bend = incoming.angle(outgoing)
                return rot(hinge, clamp(amount, -.65 * bend, max(0.0, 2.3 - bend)))
        return rot(axis, amount)

    def _state_rotations(self, st, state):
        """Local rotations bending each inner joint to its bend in `state` (motion.states).

        None where the state keeps the rest bend, and for the whole chain when the limb
        has no motion data or the state is its rest pose.
        """
        bends = (st["l"].get("states") or {}).get(state)
        n = len(st["bones"])
        if not bends or all(b is None for b in bends):
            return None
        rj, out = st["rest_j"], [None] * n
        for k, bend in enumerate(bends, 1):
            if bend is None or k >= len(rj) - 1:
                continue
            incoming, outgoing = rj[k] - rj[k - 1], rj[k + 1] - rj[k]
            axis = incoming.cross(outgoing)
            if axis.length_squared < 1e-12:
                axis = st["bend_ref"][k - 1] if k - 1 < len(st["bend_ref"]) else None
                if axis is None:
                    continue
            out[k] = rot(axis.normalized(), math.radians(bend) - incoming.angle(outgoing))
        return out

    def _wing_chain(self, st, mode, phase, side):
        shoulder = self._wing_rotation(mode, phase, side)
        if mode == "fly" and "flight_sweep" in st:
            # Keep the trailing feathers out of the flank and let a high
            # shoulder carry its ventral mantle around the bottom of the beat.
            down = .5 * (1 - math.sin(phase))
            shoulder = (rot(BACKV, side * st["flight_lift"] * down ** 2)
                        @ rot(UPV, -side * st["flight_sweep"]) @ shoulder)
        rotations = [shoulder]
        strength = .018 if mode == "glide" else .31
        for k in range(1, len(st["bones"])):
            lag = phase - min(.45 * k, 1.6)
            rotations.append(self._hinge_delta(st, k, -strength * math.sin(lag) / k, BACKV * side))
        return rotations

    def _wing_fold(self, st):
        """Local rotations that fold a wing chain flat against the body's flank (cached per limb).

        The spans zig-zag down and up the flank (up and down where hanging down would reach
        the ground), standing off the flank by the shoulder's radius plus its own and lying
        outward of the span it doubles back over by the two spans' radii. The trailing edge
        points aft along the body, as a bird holds its
        folded wing, so the folded wing stays within a few limb radii of the body side.
        """
        if "fold" in st:
            return st["fold"]
        if st["l"].get("membrane_guides"):
            folded = self._state_rotations(st, "stowed")
            if folded:
                rotations = [r if r is not None else Matrix.Identity(3) for r in folded]
                if st["l"].get("finger_guides"):
                    # Lay the humerus aft along the flank, bringing the folded hand
                    # back toward the body without crossing the opposite wing.
                    upper = st["rest_j"][1] - st["rest_j"][0]
                    side = st["side"] or 1.0
                    heading = math.atan2(side * upper.x, -upper.z)
                    sweep = rot(UPV, side * (heading - math.radians(30)))
                    rotations[0] = rot(BACKV, -side * math.radians(16)) @ sweep
                st["fold"] = rotations
                return rotations
        J, lengths = st["rest_j"], st["lengths"]
        n = len(J)
        radii = [*(st["l"].get("radii") or ()), *[0.0] * n][:n]
        side = st["side"] or (1.0 if J[-1].x >= J[0].x else -1.0)
        hub = self.rest[self.rig["spine"][self.rig["hub"]]]
        width, height = max(self.rig["body_w"], 1e-3), max(self.rig["body_h"], 1e-3)
        level = clamp((J[0].y - hub.y) / height, -1.0, 1.0)
        surface = Vector((side * width * math.sqrt(1.0 - level * level), J[0].y, J[0].z))
        normal = Vector((surface.x / width ** 2, (surface.y - hub.y) / height ** 2, 0.0))
        normal = normal.normalized() if normal.length_squared > 1e-12 else Vector((side, 0.0, 0.0))
        up = side * Vector((-normal.y, normal.x, 0.0))
        out = [(J[0] - surface).dot(normal)]
        for k in range(1, n):
            floor = radii[0] + radii[k]
            out.append(max(floor, out[0]) if k == 1 else max(floor, out[k - 2] + radii[k - 2] + radii[k]))

        def zigzag(first, axis):
            along = [(J[0] - surface).dot(axis)]
            for k in range(1, n):
                rise = math.sqrt(max(lengths[k - 1] ** 2 - (out[k] - out[k - 1]) ** 2, (.3 * lengths[k - 1]) ** 2))
                along.append(along[-1] + rise * first * (-1) ** (k - 1))
            return [surface + normal * o + axis * a for o, a in zip(out, along)]

        # Hang the wing down the flank, its spans leaning back 30 degrees so the trailing
        # edge rises toward the tail, if it clears the ground with the body at its lowest
        # (the deepest crouch of any action). Otherwise fold it upward, elbow high, as a
        # bat on the ground does, with the trailing edge level. Every wing folds on the ground.
        crouch = max(v for action in ACTIONS.values() for _, v in action["tracks"].get("crouch", [[0, 0]]))
        lowest = crouch * max(self.leg_len, self.rig["body_h"]) + max(self.walk_settle, self.run_settle, 0.0)
        points = zigzag(-1.0, up * math.cos(math.radians(30)) + BACKV * math.sin(math.radians(30)))
        if min(p.y - r for p, r in zip(points, radii)) - lowest < .02 * st["length"]:
            points = zigzag(1.0, up)
        points[0] = J[0].copy()
        frame = lambda u, c: Matrix((u, c, u.cross(c))).transposed()
        rotations, previous = [], Matrix.Identity(3)
        incoming = None
        folded_tip = Vector()
        for k in range(len(st["bones"])):
            if k >= n - 1:
                rotations.append(Matrix.Identity(3))
                continue
            u_rest = (J[k + 1] - J[k]).normalized()
            u_fold = (points[k + 1] - points[k]).normalized()
            if incoming is not None:
                # First constrain the shaft direction. Applying the hinge correction
                # after aligning the feather chord also turns the vanes into the trunk.
                u_fold = self._limit_bend(st, k, incoming, u_fold, X()) @ u_fold
            incoming = u_fold
            folded_tip += lengths[k] * u_fold
            c_rest = -BACKV + u_rest * u_rest.z
            c_fold = -BACKV + u_fold * u_fold.z
            if c_rest.length_squared < 1e-8 or c_fold.length_squared < 1e-8:
                basis = arc(previous @ u_rest, u_fold) @ previous
            else:
                basis = frame(u_fold, c_fold.normalized()) @ frame(u_rest, c_rest.normalized()).transposed()
            rotations.append(previous.transposed() @ basis)
            previous = basis
        # Roll the gathered wing up onto its flank. Turning the folded arm
        # about the body length preserves the aft direction of long primaries.
        # Use only the roll needed to bring the hand within two root radii
        # of the fitted torso, with a 45-degree upper-flank limit.
        lateral = side * folded_tip.x
        transverse = math.hypot(lateral, folded_tip.y)
        available = width + 2 * radii[0] - side * J[0].x
        if lateral > available and transverse > 1e-6:
            angle = math.acos(clamp(available / transverse, -1, 1)) - math.atan2(folded_tip.y, lateral)
            rotations[0] = rot(BACKV, side * clamp(angle, 0, math.pi / 4)) @ rotations[0]
        st["fold"] = rotations
        return rotations

    def _wing_points(self, st, rotations):
        """Joint positions of a wing chain posed with local `rotations` under its posed parent."""
        parent = st["l"]["parent_bone"]
        gp, J = self.G[parent], st["rest_j"]
        basis, point = gp.b.copy(), gp @ (J[0] - self.rest[parent])
        points = [point]
        for k in range(len(J) - 1):
            basis = basis @ rotations[k]
            point = point + basis @ (J[k + 1] - J[k])
            points.append(point)
        return points

    def _wing_clearance(self, st, rotations):
        """Lowest height of the wing's surface above the ground for local `rotations`."""
        radii = [*(st["l"].get("radii") or ()), *[0.0] * len(st["rest_j"])]
        return min((self.world @ p).y - self._ground(self.world @ p).y - r
                   for p, r in zip(self._wing_points(st, rotations), radii))

    def _wing_drop_limit(self, st, stroke, most):
        """The deepest downstroke, up to `most` radians, that keeps the wing a small margin
        (2% of its length) above the ground. `stroke(a)` gives the chain's rotations."""
        margin = .02 * st["length"]
        if self._wing_clearance(st, stroke(0.0)) <= margin:
            return 0.0
        if self._wing_clearance(st, stroke(-most)) >= margin:
            return most
        low, high = 0.0, most
        for _ in range(12):
            mid = .5 * (low + high)
            low, high = (mid, high) if self._wing_clearance(st, stroke(-mid)) >= margin else (low, mid)
        return low

    @staticmethod
    def _soft_limit(x, limit):
        """x unchanged up to 60% of `limit`, then easing smoothly toward `limit`."""
        knee = .6 * limit
        if x <= knee:
            return x
        return knee + (limit - knee) * math.tanh((x - knee) / max(limit - knee, 1e-9))

    def _pose_ground_wing(self, st, moving, idle_w):
        """On the ground a wing rests folded against the body. A flap action spreads and
        beats it, the downstroke eased so the wing never reaches the ground."""
        side, bones = st["side"] or 1.0, st["bones"]
        settle = .02 * self.osc(1.0, 0.2) * idle_w + .03 * math.sin(TAU * self.gait_clock) * moving
        # A wing whose part keeps it spread when standing (motion.states) is not folded.
        folds = st["l"].get("states") is None or self._state_rotations(st, "move" if moving > .5 else "stand")
        rest = self._wing_fold(st) if folds else [Matrix.Identity(3)] * len(bones)
        rotations = [rot(BACKV, side * settle) @ r if k == 0 else r for k, r in enumerate(rest)]
        spread = clamp(self.track("flap"), 0.0, 1.0)
        if spread > 0.0:
            stroke = lambda a: [rot(BACKV, side * a / (1 + 2 * k)) for k in range(len(bones))]
            beat = spread * .65 * math.sin(self.time * 9.0)
            if beat < 0.0:
                beat = -self._soft_limit(-beat, self._wing_drop_limit(st, stroke, .65))
            rotations = [self._mix_orientation(f, s, spread) for f, s in zip(rotations, stroke(beat))]
        self._pose_chain(st, rotations)

    def _air_height(self):
        """How far the air clips raise the body: enough that the lowest point over the fly
        and glide cycles clears the ground by 2% of the wing span (computed once)."""
        if self.air_height is not None:
            return self.air_height
        self.air_height = 0.0
        clip, at, flags = self.clip, self.motion_time, self.flag
        wings = [st for st in self.apps if st["l"]["role"] == "wing"]
        span = max((2 * abs(st["rest_j"][-1].x) for st in wings), default=self.rig["body_len"])
        lowest = math.inf
        for mode, (length, _) in AIR_MOTION.items():
            self.clip = mode
            for k in range(32):
                self.motion_time = length * k / 32
                self.pose()
                for st in (*self.legs, *self.arms, *self.apps):
                    radii = [*(st["l"].get("radii") or ()), *[0.0] * len(st["bones"])]
                    lowest = min(lowest, *(self.G[b].o.y - r for b, r in zip(st["bones"], radii)))
                    if st["l"].get("has_foot"):
                        surface = st.get("knuckle_local", st["sole_local"])
                        lowest = min(lowest, (self.G[st["bones"][-1]] @ surface).y)
                    tip = self.G[st["bones"][-1]] @ (st["rest_j"][-1] - self.rest[st["bones"][-1]])
                    lowest = min(lowest, tip.y - radii[len(st["rest_j"]) - 1])
                lowest = min(lowest, *(self.G[b].o.y - self.rig["body_h"] for b in self.rig["spine"]))
        self.clip, self.motion_time, self.flag = clip, at, flags
        self.air_height = max(0.0, .02 * span - lowest)
        return self.air_height

    @staticmethod
    def _air_trim(mode, phase, height):
        if mode == "fly":
            return -.035 + .045 * math.sin(phase - .5), .11 * height * math.sin(phase - .65)
        return .06 + .024 * math.sin(phase), .04 * height * math.cos(phase)

    @staticmethod
    def _mix_orientation(first, second, weight):
        return first.to_quaternion().slerp(second.to_quaternion(), weight).to_matrix()

    def _air_modes(self):
        if self.clip in AIR_TRANSITIONS:
            source, target = AIR_TRANSITIONS[self.clip]
            target_time = self.motion_time - AIR_TRANSITION_LENGTH
            weight = smooth(clamp(self.motion_time / AIR_TRANSITION_LENGTH, 0.0, 1.0))
        else:
            source = target = self.clip
            target_time = self.motion_time
            weight = 0.0
        phase_a = TAU * (self.motion_time / AIR_MOTION[source][0] % 1.0)
        phase_b = TAU * (target_time / AIR_MOTION[target][0] % 1.0)
        return (source, phase_a), (target, phase_b), weight

    def _pose_free(self):
        if self.clip == "rim_retract":
            t = min(1., self.motion_time / self.cycle_length())
            curl = smooth(t / .22) if t < .22 else smooth((1. - t) / .78)
            rim = self.rig["bell_rim"]
            for i in range(1, len(self.rest)):
                self._set(i, self._carry(i, rot(BACKV, .8 * curl) if i == rim else None))
            return
        if self.clip == "bell_pulse":
            # Squeeze about the fitted bell axis. Radial displacement grows
            # toward the rim, while the longer dome keeps its approximate volume.
            t = self.motion_time / self.cycle_length() % 1
            compression = smooth(t / .32) if t < .32 else smooth((1 - t) / .68)
            width = 1 - .16 * compression
            basis = Matrix.Diagonal((width, 1 / width**2, width))
            center = Vector(self.rig["bell_center"])
            self._set(0, X(basis, center + basis @ (self.rest[0] - center)))
            self._carry_unposed()
            return
        swim = self.clip in SWIM_CLIPS
        if swim:
            phase = TAU * (self.motion_time / WATER_MOTION[self.locomotion][0] % 1.0)
        else:
            air_a, air_b, air_weight = self._air_modes()
            phase = air_a[1]
        axial = swim and self.locomotion != "paddling"
        lateral = self.locomotion == "axial_lateral"
        axis = UPV if lateral else RIGHTV
        spine = self.rig["spine"]
        hub = self.rig["hub"]
        center = spine[hub]
        height = self.rig["body_h"]
        if axial:
            angles = {bone: self._axial_angle(progress, phase) for bone, progress in self.spine_progress.items()}
            basis = rot(axis, angles[center])
            lift = 0.0 if lateral else .11 * height * math.sin(phase)
        elif swim:
            basis = rot(RIGHTV, .055 * math.sin(phase))
            lift = .09 * height * math.cos(phase)
        else:
            pitch_a, lift_a = self._air_trim(*air_a, height)
            pitch_b, lift_b = self._air_trim(*air_b, height)
            basis = rot(RIGHTV, (1 - air_weight) * pitch_a + air_weight * pitch_b)
            lift = (1 - air_weight) * lift_a + air_weight * lift_b
        if self.clip == "swim_turn":
            pulse = math.sin(math.pi * clamp(self.motion_time / self.cycle_length(), 0.0, 1.0)) ** 2
            basis = euler(0.0, .08 * pulse, -.20 * pulse) @ basis

        if not swim:
            lift += self._air_height()
        self._set(center, X(basis, self.rest[center] + UPV * lift))
        for bone in (*spine[hub + 1:], *reversed(spine[:hub])):
            rotation = rot(axis, angles[bone] - angles[self.parents[bone]]) if axial else None
            self._set(bone, self._carry(bone, rotation))

        for st in (*self.legs, *self.arms, *self.apps):
            limb, bones = st["l"], st["bones"]
            role, side = limb["role"], st["side"] or 1.0
            rotations = []
            root_shift = None
            if swim and role == "tail" and axial:
                progress = self.spine_progress[limb["parent_bone"]]
                previous = angles[limb["parent_bone"]]
                for k in range(len(bones)):
                    # Each tail span carries the wave farther aft. A half-span
                    # offset makes the terminal bone articulate rigid flukes.
                    distance = sum(st["lengths"][:k]) + .5 * st["lengths"][min(k, len(bones) - 2)]
                    angle = self._axial_angle(progress - distance / max(self.rig["body_len"], .05), phase)
                    rotations.append(rot(axis, clamp(angle - previous, -.32, .32)))
                    previous = angle
            elif swim and _paddles(limb):
                stroke_phase = phase - .45 * (1 - st["u"])
                amount = .25 if axial else 1.0
                if role == "leg":
                    # Webbed feet row with the leg and feather at the ankle.
                    if side < 0:
                        stroke_phase += math.pi
                    rotations = [rot(RIGHTV, amount * .42 * math.sin(stroke_phase))]
                    rotations += [self._hinge_delta(st, k, amount * .20 * math.cos(stroke_phase) / k, RIGHTV)
                                  for k in range(1, len(bones))]
                else:
                    rotations = [self._paddle_rotation(stroke_phase - .35 * k, side, amount / (1 + 3 * k))
                                 for k in range(len(bones))]
            elif not swim and role == "wing":
                rotations = self._wing_chain(st, *air_a, side)
                if air_weight:
                    target = self._wing_chain(st, *air_b, side)
                    rotations = [self._mix_orientation(a, b, air_weight) for a, b in zip(rotations, target)]
                if "flight_sweep" in st:
                    # Roll over the underside of the fitted shoulder cap on the
                    # downstroke. Its rim stays seated as the shaft swings below it.
                    upper = (st["rest_j"][1] - st["rest_j"][0]).normalized()
                    elevation = math.asin(clamp((rotations[0] @ upper).y, -1., 1.))
                    drop = min(0., elevation - math.asin(upper.y))
                    rim = -UPV * limb["radii"][0]
                    root_shift = rim - rot(BACKV, side * drop) @ rim
            elif self.clip == "glide" and role == "leg" and _membrane_glider(self.rig):
                span = (st["rest_j"][-1] - st["rest_j"][0]).normalized()
                leading = .5 if st["u"] >= .5 else -.5
                target = Vector((side, -.12, leading)).normalized()
                rotations = [arc(span, target)] + [None] * (len(bones) - 1)
            elif not swim and role in ("leg", "tail"):
                tuck = .32 if role == "leg" else -.04
                trim = (1 - air_weight) * math.sin(air_a[1] + .65) + air_weight * math.sin(air_b[1] + .65)
                rotations = [rot(RIGHTV, tuck + .025 * trim)] + [None] * (len(bones) - 1)
                # Legs whose part tucks them in flight (motion.states.air) fold their joints too.
                folded = self._state_rotations(st, "air")
                if folded:
                    rotations = rotations[:1] + folded[1:]
            elif swim and role == "wing":
                # In water a wing takes its part's water pose; folded wings fold against the flank.
                if self._state_rotations(st, "water"):
                    rotations = self._wing_fold(st)
            else:
                rotations = self._state_rotations(st, "water" if swim else "air") or []
            self._pose_chain(st, rotations, root_shift)

        for p in self.rig["parts"]:
            side = -1.0 if p["mirrored"] else 1.0
            rotation = None
            if swim and p["cap"] == "paddle":
                rotation = self._paddle_rotation(phase - .45 * (1 - p["u"]), side, .25 if axial else 1.0)
                if self.clip == "swim_turn":
                    trim = -.14 if side > 0 else -.06
                    rotation = rot(BACKV, trim * pulse) @ rotation
            elif swim and self._stow_rotation(p, "water") is not None:
                rotation = self._stow_rotation(p, "water")
            elif not swim and p["cap"] == "flap":
                rotation = self._wing_rotation(*air_a, side)
                if air_weight:
                    rotation = self._mix_orientation(rotation, self._wing_rotation(*air_b, side), air_weight)
            self._set(p["bone"], self._carry(p["bone"], rotation))
            if swim:
                for hinge in p["jaws"]:
                    role = hinge.get("role")
                    if role not in ("fin", "gill"):
                        continue
                    # Feather after the proximal stroke. Gill ventilation uses
                    # a slower excursion and returns to its rest angle each cycle.
                    extent = .45 if role == "fin" else .18
                    fraction = extent * (.5 - .5 * math.cos(phase - .45 * (1 - p["u"])))
                    local = rot(hinge["axis"], math.radians(hinge["angle"]) * fraction)
                    self._set(hinge["bone"], self._carry(hinge["bone"], p["_F"] @ local @ p["_Fi"]))
        self._carry_unposed()

    def _carry_unposed(self):
        for i in range(len(self.rest)):
            if not self.flag[i]:
                self._set(i, self._carry(i))

        # Carry the sheet's rim with the limb landmarks, preserving trunk
        # orientation so the edge between limbs does not twist like a wrist.
        for guide, seat in self.membrane_guides:
            self._set(guide, X(self.G[self.parents[guide]].b.copy(), self.G[seat].o.copy()))

    def _pose_regrip(self):
        """Hold the supporting contacts in their captured stance, including the wrist."""
        hold = self.track("hold")
        release, lift = self.track("release"), self.track("lift_hand")
        shoulders, hinges = {}, {}
        for st in self.arms:
            if not _grasps(st["l"]):
                continue
            opening = release if st["side"] > 0 else 0.
            if st["side"] > 0:
                shoulders[st["bones"][0]] = rot(BACKV, .14 * lift)
            F = st["tip_frame"]
            for hinge in st["jaws"]:
                amount = 1. - opening if hinge.get("role") == "digit" else opening
                local = rot(hinge["axis"], math.radians(hinge["angle"]) * amount)
                hinges[hinge["bone"]] = F @ local @ F.inverted_safe()

        # Rebuild from captured local transforms so mounted details follow the
        # free hand, and all other contacts retain their world positions.
        for bone, captured in enumerate(self.grip_pose):
            parent = self.parents[bone]
            if parent < 0:
                self.G[bone] = captured.copy()
            else:
                local = self.grip_pose[parent].inv() @ captured
                if bone in hinges:
                    local.b = self._mix_orientation(local.b, hinges[bone], hold)
                self.G[bone] = self.G[parent] @ local
                if bone in shoulders:
                    self.G[bone].b = shoulders[bone] @ self.G[bone].b

    def pose(self):
        if self.action == "regrip":
            self._pose_regrip()
            return
        rig, G = self.rig, self.G
        self.flag = [False] * len(self.rest)
        self._set(0, X())
        if self.clip in FREE_CLIPS:
            self._pose_free()
            return
        inv = self.world.inv()
        moving = clamp(abs(self.speed) / max(self.walk_speed, 0.01), 0.0, 1.5)
        idle_w = clamp(1.0 - moving * 1.5, 0.0, 1.0)
        spine, hub = rig["spine"], rig["hub"]
        hub_bone = spine[hub]
        off = Vector()
        pitch = roll = 0.0
        legs = self.legs
        if self.action == "hop" and self.hop_from_plant:
            off.y, sole_lift = self._single_leg_hop(legs[0])
            crouch = jump = 0.0
        else:
            crouch = self.track("crouch") * max(self.leg_len, rig["body_h"])
            jump = self.track("jump") * max(self.leg_len * 0.6, rig["body_h"] * 0.8)
            sole_lift = .85 * jump
        curve = None
        if not legs:
            # With no legs to fold, a crouch sinks no farther than the body's clearance.
            crouch = min(crouch, max(0.0, min(self.rest[b].y for b in spine) - rig["body_h"]))
            curve = self._slither_curve()
        if legs:
            swinging, lateral = 0, 0.0
            for st in legs:
                if st["swinging"]:
                    swinging += 1
                    sway = math.sin(math.pi * st["swing_t"])
                    lateral -= st["side"] * sway
            sf = swinging / len(legs)
            if len(legs) == 1:
                st0 = legs[0]
                off.y += math.sin(math.pi * clamp(st0["swing_t"], 0, 1)) * self.leg_len * 0.25 if st0["swinging"] else 0.0
            elif self.moving():
                off.y += self._gait_bob(legs)
            if len(legs) == 2:
                # A modest shift of the pelvis over the supporting foot: a third of the
                # stance half-width, but never leaning the legs more than 2 degrees, with
                # the matching roll about the feet.
                width = self._stance_half_width() or .1 * self.leg_len
                shift = lateral * min(.32 * width, math.tan(math.radians(2)) * self.leg_len)
                off.x += shift
                roll += .75 * shift / max(self.leg_len, 1e-6)
            pace = .05 * clamp(self.speed / max(self.walk_speed, 0.01), -1.0, 2.0)
            pitch += pace * self.move_dir.z
            roll -= pace * self.move_dir.x
            roll += -self.turn * 0.06
            if self.ground:
                # Quadrupeds and wider stances follow the slope; upright bodies stay nearly level.
                follow = .25 if self.humanoid or len(legs) <= 2 else .75
                pitch -= follow * self.ground_pitch
                roll += follow * self.ground_roll
        off.y += 0.012 * rig["body_h"] * self.osc(2.0) * idle_w
        off.y += -crouch + jump
        hb = euler(pitch, math.radians(.25 * self.track("head_yaw")), roll)
        pivot = self.rest[hub_bone]
        if legs:
            # The standing settle fades out over the start of a jump (and back in on
            # landing) instead of switching off in one frame.
            grounded = clamp(1.0 - jump / max(.1 * self.leg_len, 1e-6), 0.0, 1.0)
            # The body lowers to the height its gait's stride needs as it speeds up. Upright
            # bipeds stand tall when still; other bodies keep their walking height.
            weight = self.run_weight
            walk = self.walk_settle * clamp(abs(self.speed) / max(self.walk_speed, 1e-6), 0, 1)
            run = self.run_settle * clamp(abs(self.speed) / max(self.run_speed, 1e-6), 0, 1)
            gait = (1 - weight) * walk + weight * run
            off.y -= max(0.0 if self.humanoid else self.walk_settle, gait) * grounded
        if curve:
            heading, point = curve[hub_bone]
            self._set(hub_bone, X(hb @ rot(UPV, heading), pivot + off + hb @ (point - pivot)))
        else:
            self._set(hub_bone, X(hb, pivot + off))
        self.bob_vel = off.y - self.prev_bob
        self.prev_bob = off.y
        # neck / head
        n = len(spine)
        front = n - 1 - hub
        look_yaw = math.radians(22.0 * self.osc(1.0) + 9.0 * self.osc(3.0, 1.0)) * idle_w
        if self.look_point is not None:
            d = inv @ self.look_point - self.rest[spine[-1]]
            look_yaw = clamp(math.atan2(d.x, d.z), -0.9, 0.9)
        look_yaw += math.radians(self.track("head_yaw"))
        head_pitch = math.radians(self.track("head_pitch")) + .04 * math.sin(TAU * self.gait_clock * 2.0) * moving
        shake = math.radians(14.0) * self.track("shake") * math.sin(self.time * 18.0)
        tilt = math.radians(self.track("head_tilt"))
        # Looking around turns mostly the neck and head: each bone's share grows with
        # the cube of its distance from the hub, so an upright torso stays square.
        look_weights = [((i - hub) / max(front, 1)) ** 3 for i in range(hub + 1, n)]
        look_total = sum(look_weights) or 1.0
        for i in range(hub + 1, n):
            share = 1.0 / max(front, 1)
            lag = (i - hub) / max(front, 1)
            look_share = look_weights[i - hub - 1] / look_total
            walk_yaw = -0.03 * math.sin(TAU * self.gait_clock) * moving * lag if legs else 0.0
            q = euler(head_pitch * share, (look_yaw + shake) * look_share + walk_yaw, tilt * share)
            if curve:
                self._set(spine[i], self._carry_curve(spine[i], curve, q))
                continue
            if self.clip == "crawl":
                q = rot(UPV, self._crawl_bend(i)) @ q
            self._set(spine[i], self._carry(spine[i], q))
        # Rear torso inherits the hub. Undulation belongs to crawling and legless bodies and tail chains.
        for i in range(hub - 1, -1, -1):
            if curve:
                self._set(spine[i], self._carry_curve(spine[i], curve))
                continue
            q = rot(UPV, self._crawl_bend(i) if self.clip == "crawl" else 0.0)
            self._set(spine[i], self._carry(spine[i], q))
        if curve:
            lift = self._ground_lift()
            if lift:
                for b in spine:
                    self.G[b] = X(self.G[b].b, self.G[b].o + UPV * lift)
        # limbs
        for st in legs:
            target = inv @ st["foot"]
            if sole_lift > 0.0:
                target = target + UPV * sole_lift
            self._solve(st, target, True)
        for ai, st in enumerate(self.arms):
            base = self._rest_end(st)
            L = st["length"]
            sweep = math.sin(TAU * (self.gait_clock + (0.0 if st["side"] > 0 else 0.5)))
            leg = st["gait_leg"]
            if leg is not None:
                phase = leg["phase"]
                progress = phase / self.duty if phase < self.duty else 1 + (phase - self.duty) / (1 - self.duty)
                side_sign = -1 if leg["side"] * st["side"] < 0 else 1
                sweep = -math.cos(math.pi * progress) * side_sign * math.copysign(1, self.speed)
            # The paired stride sets the amplitude. The mount and resting arm set the plane.
            weight = self.run_weight
            speed = (1 - weight) * self.walk_speed + weight * self.run_speed
            half_stride = speed * self.duty / max(self.gait_freq, 1e-6) * .5
            swing = sweep * math.atan2(half_stride, self.leg_len) * min(moving, 1.2)
            # Keep hanging hands outside the knees' forward swing envelope.
            clearance = st["side"] * self._hand_clearance(st, .20 * L) * min(moving, 1.0) if self.legs else 0.0
            # Sway the hanging arm about its shoulder. Shortening the reach
            # vertically would flex a nearly straight elbow into the rib cage.
            shoulder = self._hip_now(st)
            idle_turn = rot(RIGHTV, .03 * self.osc(2.0, ai) * idle_w)
            gp = self.G[st["l"]["parent_bone"]]
            outward = gp.b @ self._arm_info(st)["out"]
            along_flank = self.move_dir - outward * self.move_dir.dot(outward)
            offset = base - shoulder
            swing_axis = offset.normalized().cross(along_flank)
            # Only travel tangent to both the trunk and the arm produces a shoulder sweep.
            if swing_axis.length_squared > 1e-10:
                angle = swing * swing_axis.length
                if st["l"].get("root_range"):
                    low, high = map(math.radians, st["l"]["root_range"])
                    angle = clamp(angle, low, high)
                offset = rot(swing_axis, angle) @ offset
            t = shoulder + idle_turn @ offset + Vector((clearance, 0.0, 0.0))
            if self.humanoid and weight > 0 and st["run_hinge"] is not None:
                forward = G[hub_bone].b @ self.move_dir
                running = self._running_arm(st, gp, forward, outward, swing, sweep, clearance)
                run_target = t.lerp(shoulder + running, min(moving, 1.0))
                t = self._swing_toward(st, t, run_target, weight) if weight < 1 else run_target
            up_w = self.track("arms_up")
            if up_w > 0.0:
                head = G[spine[-1]].o
                hip = self._hip_now(st)
                raised = hip + Vector((st["side"] * 0.35 * L, 0.85 * L, 0.15 * L))
                raised.y = max(raised.y, head.y + 0.1 * L)
                t = self._swing_toward(st, t, self._away_from_trunk(st, raised), up_w)
            reach = self.track("reach")
            if reach > 0.0 and self.reach_target is not None:
                if st is self.reach_arm:
                    t = self._swing_toward(st, t, inv @ self.reach_target, reach)
            elif reach > 0.0 and (self.action != "grasp" or _grasps(st["l"])):
                hip = self._hip_now(st)
                reaching = hip + Vector((st["side"] * .43, .08, .76)) * L
                t = self._swing_toward(st, t, reaching, reach)
            feed = self.track("hand_to_mouth")
            if feed and ai == 0:
                muzzle = next(p for p in self.rig["parts"] if p["cap"] == "mouth" and p["jaws"])
                parent = self.G[muzzle["parent"]]
                target = parent @ self._rest_rel(muzzle["bone"])
                t = self._swing_toward(st, t, target, feed)
            wv = self.track("wave")
            if wv > 0.0 and ai == 0:
                hip = self._hip_now(st)
                wave = math.sin(self.time * 9.0)
                if self.humanoid:
                    raised_hand = Vector((st["side"] * (.69 + .10 * wave), .53, .20))
                else:
                    raised_hand = Vector((st["side"] * (.45 + .25 * wave), .75, .20))
                t = self._swing_toward(st, t, self._away_from_trunk(st, hip + raised_hand * L), wv)
            self._solve(st, self._clear_hand(st, t), False, clear_flank=moving > 0 and not self.action)
        for ai, st in enumerate(self.apps):
            if st["l"]["role"] == "tail":
                for k, bone in enumerate(st["bones"]):
                    phase = TAU * self.tail_clock - k * 0.65
                    wag = math.sin(phase) * (0.11 + 0.09 * moving)
                    self._set(bone, self._carry(bone, euler(0.035 * math.cos(phase), wag, 0)))
                continue
            if self.action == "suction_feed" and st["l"]["role"] == "fin":
                self._pose_chain(st, [self._feeding_fin(st["side"])] + [None] * (len(st["bones"]) - 1))
                continue
            if st["l"]["role"] == "wing":
                self._pose_ground_wing(st, moving, idle_w)
                continue
            L = st["length"]
            sway = Vector((self.osc(1.0, ai), 0.5 * self.osc(2.0, ai * 2.0 + 1.5), self.osc(1.0, ai + 0.7))) * 0.08 * L
            sway += Vector((0, 0.06 * L * self.bob_vel * 30.0, -0.15 * L * moving))
            sway += Vector((st["side"] * 0.3, 0.6, 0.2)) * L * self.track("arms_up")
            self._solve(st, self._rest_end(st) + sway, False)
        for p in rig["parts"]:
            self._pose_part(p, moving, idle_w)
        self._carry_unposed()
        if self.action == "takeoff" and self.action_t > .44:
            self._release_to_flight()

    def _release_to_flight(self):
        """Blend local joint transforms from perch release into the first flight pose."""
        launch = self.G[:]
        clip, motion_time = self.clip, self.motion_time
        self.clip = "fly"
        self.motion_time = self.action_t - ACTIONS["takeoff"]["length"]
        self.pose()
        flight = self.G[:]
        self.clip, self.motion_time = clip, motion_time
        weight = smooth(clamp((self.action_t - .44) / .56, 0., 1.))
        for i, parent in enumerate(self.parents):
            a, b = launch[i], flight[i]
            if parent >= 0:
                a, b = launch[parent].inv() @ a, flight[parent].inv() @ b
            local = X(self._mix_orientation(a.b, b.b, weight), a.o.lerp(b.o, weight))
            self.G[i] = self.G[parent] @ local if parent >= 0 else local

    def _slither_wave(self):
        """Wavelength and peak curvature of a legless body's lateral wave.

        The body carries up to a wave and a half along its length: fewer when it is too
        stubby to bend that tightly, or when its spine has too few joints to draw a wave
        smoothly (at least eight spans per wavelength). Peak curvature gives a lateral
        amplitude of a tenth of the wavelength, but never bends the body tighter than
        three times its half-width, nor any spine joint by more than 0.3 radians.
        """
        spine = self.rig["spine"]
        length = max(self.rig["body_len"], .05)
        girth = max(self.rig["body_w"], self.rig["body_h"], .01)
        spans = [(self.rest[b] - self.rest[a]).length for a, b in zip(spine, spine[1:])] or [length]
        amplitude = .1                              # lateral amplitude per wavelength
        # A sinusoid of amplitude e*w over wavelength w peaks at curvature 4 pi^2 e / w.
        wavelength = max(length / 1.5, 4 * math.pi ** 2 * amplitude * 3 * girth, 8 * length / len(spans))
        curvature = min(4 * math.pi ** 2 * amplitude / wavelength, 1 / (3 * girth), .3 / max(max(spans), 1e-4))
        return wavelength, curvature

    def _slither_curve(self):
        """Posed heading and position of each spine node of a legless body, in the rest frame.

        Curvature along the body is A sin(2 pi phase + k s), with s running from the tail
        (0) to the head (1), so crests travel tail-ward as the phase advances. Headings
        integrate the curvature and node positions integrate the headings, so every
        joint (the hub's included) bends with the wave. Headings are measured from the
        axis of the path the wave traces (zero mean over a whole wavelength), so the body
        lies along a travelling sinusoid, and its centroid stays where it was at rest.
        """
        spine = self.rig["spine"]
        length = max(self.rig["body_len"], .05)
        wavelength, curvature = self._slither_wave()
        pace = clamp(abs(self.speed) / max(self.walk_speed, 0.01), 0.0, 1.0)
        amplitude = curvature * (.3 + .7 * pace)
        k = TAU * length / wavelength
        phase = TAU * self.slither_phase

        coil = self.track("coil")
        coil_angle = min(.80 * TAU, length / max(3 * self.rig["body_w"], .05))
        def heading(s):
            wave = -amplitude * length / k * math.cos(phase + k * s)
            return (1 - coil) * wave + coil * coil_angle * (s - .5)
        progress = [self.spine_progress[b] for b in spine]
        nodes = [heading(s) for s in progress]
        spans = [heading(.5 * (a + b)) for a, b in zip(progress, progress[1:])]
        weights = [b - a for a, b in zip(progress, progress[1:])]
        points = [self.rest[spine[0]].copy()]
        for i, h in enumerate(spans):
            points.append(points[-1] + rot(UPV, h) @ (self.rest[spine[i + 1]] - self.rest[spine[i]]))
        # Keep the length-weighted centroid where it was at rest.
        mid = lambda pts, j: .5 * (pts[j] + pts[j + 1])
        total = max(sum(weights), 1e-6)
        rest = [self.rest[b] for b in spine]
        shift = Vector()
        for j, w in enumerate(weights):
            shift += (mid(rest, j) - mid(points, j)) * (w / total)
        shift.y = 0.0
        return {b: (h, p + shift) for b, h, p in zip(spine, nodes, points)}

    def _carry_curve(self, i, curve, q=None):
        """Pose spine bone i from its posed parent along the slither curve, then turn it by q."""
        p = self.parents[i]
        gp = self.G[p]
        hp, pp = curve[p]
        h, pos = curve[i]
        offset = rot(UPV, -hp) @ (pos - pp)
        r = rot(UPV, h - hp)
        return X(gp.b @ (r @ q if q is not None else r), gp.o + gp.b @ offset)

    def _ground_lift(self):
        """Height to raise a legless body so the underside of its posed spine stays above
        the ground it rested on (head pitch and crouch would otherwise dig it in).

        The underside is sampled along each span and half a span past each end, posed by
        the two nearest spine bones blended as the skin blends them.
        """
        spine, depth = self.rig["spine"], self.rig["body_h"]
        room = max(0.0, min(self.rest[b].y for b in spine) - depth)
        posed = lambda bone, point: self.G[bone].b @ (point - self.rest[bone]) + self.G[bone].o
        samples = []
        for a, b in zip(spine, spine[1:]):
            for t in (0.0, .25, .5, .75, 1.0):
                point = self.rest[a].lerp(self.rest[b], t) - UPV * depth
                w = smooth(t)
                samples.append((point, posed(a, point) * (1 - w) + posed(b, point) * w))
        for end, inner in ((spine[0], spine[min(1, len(spine) - 1)]), (spine[-1], spine[max(-2, -len(spine))])):
            point = self.rest[end] + .5 * (self.rest[end] - self.rest[inner]) - UPV * depth
            samples.append((point, posed(end, point)))
        drop = max((point.y - moved.y for point, moved in samples), default=0.0)
        return max(0.0, drop - room)

    def _crawl_bend(self, i):
        """Lateral trunk bend of a crawling legged body (legless bodies follow _slither_curve)."""
        n = len(self.rig["spine"]) - 1
        strain = .035 * min(1.0, 4.0 / max(n, 1))
        return strain * math.sin(TAU * self.gait_clock + 4.2 * i / max(n, 1))

    def _hip_now(self, st):
        p = st["l"]["parent_bone"]
        return self.G[p] @ (st["rest_j"][0] - self.rest[p])

    def _running_arm(self, st, gp, forward, outward, swing, sweep, clearance):
        """Swing the upper arm around a torso-relative neutral, flexing its fitted elbow."""
        root, elbow, wrist = st["rest_j"]
        upper, lower = gp.b @ (elbow - root), gp.b @ (wrist - elbow)
        hinge = gp.b @ st["run_hinge"]
        limits = st["l"].get("joint_limits") or [None]
        low, high = map(math.radians, limits[0] or (0, 180))
        # A forward arm folds as the returning arm opens. A narrow fitted hinge
        # uses a smaller excursion inside the same phase interval.
        excursion = min(math.radians(16), .4 * (high - low))
        middle = clamp(math.radians(72), low + excursion, high - excursion)
        flex = middle + sweep * excursion
        lower = rot(hinge, flex - upper.angle(lower)) @ lower
        # Preserve the fitted lateral set of the upper arm. Removing its neutral
        # fore/aft tilt lets a swept-back mount still carry the elbow forward.
        tangent = forward - outward * forward.dot(outward)
        if tangent.length_squared > 1e-8:
            direction = tangent.normalized()
            neutral = upper - direction * upper.dot(direction)
            if neutral.length_squared > 1e-8:
                axis = neutral.cross(direction).normalized()
                rest_angle = math.atan2(upper.dot(direction), neutral.length)
                turn = 1.9 * swing * tangent.length - rest_angle
                if st["l"].get("root_range"):
                    low, high = map(math.radians, st["l"]["root_range"])
                    turn = clamp(turn, low, high)
                rotation = rot(axis, turn)
                upper, lower = rotation @ upper, rotation @ lower
        chord = upper + lower
        chord = (chord + RIGHTV * clearance).normalized() * chord.length
        # Flexion about an oblique elbow can draw the hand toward the thigh
        # even when the hanging hand clears it. Use the posed wrist and leg,
        # preserving reach so lateral clearance does not straighten the elbow.
        side = st["side"]
        leg = st["gait_leg"]
        if leg is not None and side * leg["side"] > 0:
            edge = max(side * self.G[b].o.x + r for b, r in zip(leg["bones"][:2], leg["l"]["radii"]))
            width = st["l"].get("hand_width", .05 * st["length"])
            lateral = min(.9 * chord.length, edge + width - side * self._hip_now(st).x)
            if lateral > side * chord.x:
                sagittal = Vector((0.0, chord.y, chord.z)).normalized()
                chord = RIGHTV * (side * lateral) + sagittal * math.sqrt(chord.length_squared - lateral ** 2)
        return chord

    def _hand_clearance(self, st, limit):
        """How far a hanging hand must move outward to clear the knees' forward swing.

        Only a hand that rests inside the outer edge of the same side's knees moves out,
        by the shortfall, at most `limit`.
        """
        side = st["side"]
        knees = [leg for leg in self.legs if leg["side"] * side > 0]
        if not side or not knees:
            return 0.0
        # The proximal thigh also passes beside the hanging hand during recovery.
        # Include the breadth of the fitted palm or claw beyond the wrist centre.
        edge = max(abs(joint.x) + radius for leg in knees
                   for joint, radius in zip(leg["rest_j"][:2], leg["l"]["radii"]))
        width = st["l"].get("hand_width", .05 * st["length"])
        hand = abs(st["rest_j"][-1].x)
        return clamp(edge + width - hand, 0.0, limit)

    def _rest_end(self, st):
        p = st["l"]["parent_bone"]
        return self.G[p] @ (st["rest_j"][-1] - self.rest[p])

    # ------------------------------------------------------------ arm clearance
    def _trunk(self, posed=True):
        """The trunk at each spine bone: (centre, across axis, half-width, half-height)."""
        rig = self.rig
        radii = rig.get("spine_radii") or [[rig["body_w"], rig["body_h"]]] * len(rig["spine"])
        if posed:
            return [(self.G[b].o, (self.G[b].b @ RIGHTV).normalized(), w, h) for b, (w, h) in zip(rig["spine"], radii)]
        return [(self.rest[b], RIGHTV, w, h) for b, (w, h) in zip(rig["spine"], radii)]

    @staticmethod
    def _trunk_gap(trunk, p):
        """How far `p` lies outside the trunk surface (negative inside) and the outward direction.

        The trunk is a chain of elliptical tubes between spine bones, rounded at the joins and ends.
        """
        best = (float("inf"), None)
        for (a, ea, wa, ha), (b, eb, wb, hb) in (list(zip(trunk, trunk[1:])) or [(trunk[0], trunk[0])]):
            d = b - a
            span = d.length_squared
            s = clamp((p - a).dot(d) / span, 0.0, 1.0) if span > 1e-12 else 0.0
            tangent = d.normalized() if span > 1e-12 else UPV
            r = p - (a + d * s)
            across = ea.lerp(eb, s)
            across = across - tangent * across.dot(tangent)
            if across.length_squared < 1e-12:
                continue
            across.normalize()
            w, h = wa + (wb - wa) * s, ha + (hb - ha) * s
            dist = r.length
            if dist < 1e-9:
                gap, out = -min(w, h), None
            else:
                out = r / dist
                x, y = out.dot(across), out.dot(tangent.cross(across))
                q = math.hypot(x, y)
                radius = min(w, h) if q < 1e-6 else 1.0 / math.hypot(x / q / w, y / q / h)
                gap = dist - radius
            if gap < best[0]:
                best = (gap, out)
        return best

    def _arm_info(self, st):
        """Per-arm clearances, measured once from the rest pose."""
        info = st.get("clear")
        if info is None:
            L, rj = st["length"], st["rest_j"]
            hand = st["l"]["radii"][-1] if st["l"].get("radii") else .05 * L
            # A hand keeps its radius plus a share of the arm clear of the trunk, or as close
            # as it is built to rest.
            trunk = self._trunk(False)
            rest_gap, _ = self._trunk_gap(trunk, rj[-1])
            radii = st["l"].get("radii") or [.05 * L] * len(rj)
            # The rooted upper arm may blend into the shoulder by design. Protect its
            # distal half and each following span up to the wrist at their fitted radii.
            clearance = []
            for k in range(len(rj) - 1):
                for fraction in (.5, 1.0):
                    p = rj[k].lerp(rj[k + 1], fraction)
                    radius = (1 - fraction) * radii[k] + fraction * radii[k + 1]
                    gap, _ = self._trunk_gap(trunk, p)
                    clearance.append((k, fraction, min(radius, gap)))
            # The trunk's outward direction at the mount, carried by the parent bone.
            _, out = self._trunk_gap(trunk, rj[0])
            if out is None:
                out = Vector((st["side"], 0, 0)) if st["side"] else UPV.copy()
            stand = rj[-1].y - (0.0 if self.humanoid else self.walk_settle)
            info = st["clear"] = {
                "hand": max(0.0, min(hand + .15 * L, rest_gap)),
                "span_clearance": clearance,
                # A hand low on the body keeps near its standing height above the ground
                # (see _clear_hand). Hands that hang higher than half the arm's length are left free.
                "floor": max(0.0, min(stand, .5 * L), st["l"].get("hand_reach", 0.) / .75),
                "curl": self._curl_table(rj),
                "out": out,
            }
        return info

    def _clear_arm_spans(self, st, joints):
        """Turn the solved chain out of the flank while retaining its joint angles."""
        trunk = self._trunk()
        root = joints[0]
        info = self._arm_info(st)
        for _ in range(4):
            worst = .0001 * st["length"]
            correction = None
            for k, fraction, required in info["span_clearance"]:
                point = joints[k].lerp(joints[k + 1], fraction)
                gap, out = self._trunk_gap(trunk, point)
                if required - gap <= worst:
                    continue
                if out is None:
                    out = self.G[st["l"]["parent_bone"]].b @ info["out"]
                # Rotation about this axis gives the greatest outward displacement
                # per radian at the interfering point, with the shoulder fixed.
                axis = (point - root).cross(out)
                if axis.length > .001 * st["length"]:
                    worst = required - gap
                    correction = rot(axis, min(worst / axis.length, math.radians(15)))
            if correction is None:
                break
            joints = [root + correction @ (p - root) for p in joints]
        return joints

    def _swing_toward(self, st, target, goal, weight):
        """Blend a hand target toward `goal` by turning about the shoulder and changing reach
        separately, so a rising hand sweeps round instead of cutting in close to the shoulder
        (which would fold the elbow into the body on the way)."""
        root = self._hip_now(st)
        a, b = target - root, goal - root
        if a.length_squared < 1e-12 or b.length_squared < 1e-12:
            return target.lerp(goal, weight)
        turn = Quaternion().slerp(a.rotation_difference(b), weight)
        return root + (turn @ a.normalized()) * (a.length + (b.length - a.length) * weight)

    def _away_from_trunk(self, st, target):
        """Turn a raised-hand target about the shoulder so the arm leaves the trunk.

        The shoulder-to-hand line keeps at least 20 degrees out from the trunk surface at the
        mount, so an arm mounted low or at the front swings out round the body rather than
        through it.
        """
        root = self._hip_now(st)
        offset = target - root
        out = (self.G[st["l"]["parent_bone"]].b @ self._arm_info(st)["out"]).normalized()
        if offset.length_squared < 1e-12:
            return target
        least = math.sin(math.radians(20))
        along = offset.normalized().dot(out)
        if along >= least:
            return target
        tangent = offset - out * offset.dot(out)
        if tangent.length_squared < 1e-12:
            tangent = UPV - out * UPV.dot(out)
        direction = out * least + tangent.normalized() * math.sqrt(1 - least * least)
        return root + direction * offset.length

    def _clear_hand(self, st, t):
        """Keep an arm's target outside the trunk and above the ground."""
        info = self._arm_info(st)
        trunk = self._trunk()
        for _ in range(3):
            gap, out = self._trunk_gap(trunk, t)
            if gap >= info["hand"] - 1e-6:
                break
            if out is None:
                out = (self.G[st["l"]["parent_bone"]].b @ info["out"]).normalized()
            t = t + out * (info["hand"] - gap)
        # Below its standing height a hand sinks ever more slowly, never losing more than
        # a quarter of its standing clearance.
        world = self.world @ t
        stand = info["floor"]
        drop = self._ground(world).y + stand - world.y
        if drop > 0.0 and stand > 1e-6:
            band = .25 * stand
            world.y += drop - band * (1.0 - math.exp(-drop / band))
            t = self.world.inv() @ world
        return t

    # ------------------------------------------------------------ arm chains
    @staticmethod
    def _curl_table(rj):
        """A chain curled about its rest bends, each bend angle scaled by one factor s.

        Returns the rest bends, the rest segment frames and (s, root-to-tip distance)
        samples over the range where curling shortens the chain, or None for a chain that
        is straight at rest or too short to curl.
        """
        if len(rj) < 3:
            return None
        v = [rj[k + 1] - rj[k] for k in range(len(rj) - 1)]
        bends, frames = [], [Matrix.Identity(3)]
        for k in range(1, len(v)):
            a, b = v[k - 1].normalized(), v[k].normalized()
            axis = a.cross(b)
            angle = math.atan2(axis.length, a.dot(b))
            axis = axis.normalized() if axis.length > 1e-9 else RIGHTV.copy()
            bends.append((axis, angle))
            frames.append(rot(axis, angle) @ frames[-1])
        top = max(angle for _, angle in bends)
        if top < math.radians(2):
            return None
        table = {"v": v, "bends": bends, "frames": frames, "samples": [], "rest": (rj[-1] - rj[0]).length}
        high = math.radians(165) / top if len(v) == 2 else min(3.0, math.radians(165) / top)
        for i in range(65):
            s = high * i / 64
            d = Animator._curl_points(table, s)[-1].length
            if table["samples"] and d >= table["samples"][-1][1]:
                break
            table["samples"].append((s, d))
        return table if len(table["samples"]) > 1 else None

    @staticmethod
    def _curl_points(table, s):
        """Joint offsets from the root, in rest space, with every rest bend scaled by s."""
        v, bends, F = table["v"], table["bends"], table["frames"]
        points = [Vector(), v[0].copy()]
        curled = Matrix.Identity(3)
        for k in range(1, len(v)):
            axis, angle = bends[k - 1]
            curled = curled @ F[k - 1].inverted() @ rot(axis, s * angle) @ F[k - 1]
            points.append(points[-1] + curled @ (F[k].inverted() @ v[k]))
        return points

    def _curl_chain(self, table, gp, root, target):
        """Joints of a bent chain reaching for `target`.

        The chain curls about its own rest bends just enough to span the distance, then
        swings rigidly about its root by the shortest turn onto the target. The pose is a
        smooth function of the target, so the elbow never jumps between solutions from one
        frame to the next, and the rest target gives back the rest pose exactly.
        """
        samples = table["samples"]
        d = (target - root).length
        # Ease into full extension over the outer half of the span between rest and straight,
        # so the elbow doesn't snap as the arm locks or unlocks.
        full = samples[0][1]
        band = .5 * (full - table["rest"])
        if band > 1e-6 and d > full - band:
            d = full - band * math.exp(-(d - full + band) / band)
        if d >= samples[0][1]:
            s = samples[0][0]
        elif d <= samples[-1][1]:
            s = samples[-1][0]
        else:
            i = next(i for i in range(1, len(samples)) if samples[i][1] <= d)
            (s0, d0), (s1, d1) = samples[i - 1], samples[i]
            # Interpolate the table, then refine against the exact shape (false position).
            for _ in range(3):
                s = s0 + (s1 - s0) * (d0 - d) / max(d0 - d1, 1e-12)
                ds = self._curl_points(table, s)[-1].length
                if abs(ds - d) < 1e-6:
                    break
                if ds > d:
                    s0, d0 = s, ds
                else:
                    s1, d1 = s, ds
        points = [gp.b @ p for p in self._curl_points(table, s)]
        chord = points[-1]
        aim = target - root
        if aim.length_squared > 1e-12 and chord.length_squared > 1e-12:
            turn = arc(chord.normalized(), aim.normalized())
        else:
            turn = Matrix.Identity(3)
        return [root + turn @ p for p in points]

    def _solve(self, st, target, is_leg, clear_flank=False):
        """Solve rigid spans, individual hinges, or multi-bend chains."""
        pb = st["l"]["parent_bone"]
        gp = self.G[pb]
        rj, lens = st["rest_j"], st["lengths"]
        n = len(rj)
        j = [gp @ (rj[k] - self.rest[pb]) for k in range(n)]
        root = j[0].copy()
        if is_leg and "knuckle_level" in st:
            # Place the wrist above the measured row. The unloaded hand can follow the forearm.
            end_b = st["knuckle_level"]
            target = target - end_b @ st["knuckle_local"]
        elif is_leg:
            angle, pivot = self._foot_roll(st)
            st["pivot"] = pivot
            end_b = self._foot_basis(st, angle)
            target = target - st["sole_local"] + pivot - end_b @ pivot
        if len(lens) == 1:
            d = target - root
            j[1] = root + (d if d.length_squared > 1e-10 else j[1] - root).normalized() * lens[0]
        elif not is_leg and self._arm_info(st)["curl"] is not None:
            j = self._curl_chain(self._arm_info(st)["curl"], gp, root, target)
        elif len(lens) == 2:
            d = target - root
            distance = clamp(d.length, abs(lens[0] - lens[1]) + 1e-5, sum(lens) - 1e-5)
            axis = d.normalized() if d.length_squared > 1e-10 else (j[-1] - root).normalized()
            rest_axis = (rj[2] - rj[0]).normalized()
            rest_bend = rj[1] - rj[0]
            rest_bend -= rest_axis * rest_bend.dot(rest_axis)
            # Ordinary knees bend fore or aft, the way they do at rest; a sprawling leg's
            # knee keeps its whole rest bend direction.
            if is_leg and "knuckle_level" not in st and not leg_pose.sprawls(rj, st["side"], st["length"], SPRAWL_LIMIT):
                rest_bend = Vector((0, 0, 1 if rest_bend.z >= 0 else -1))
            elif not is_leg and st["bend_ref"][0] is not None:
                # For a straight fitted arm the hinge axis defines the elbow plane.
                rest_bend = rest_axis.cross(st["bend_ref"][0])
            bend_hint = gp.b @ rest_bend
            knee = two_span(root, axis, distance, lens, bend_hint)
            if is_leg and "knuckle_level" not in st:
                # Keep the knee at its rest sideways offset, as longer legs do (see _leg_joint).
                along = (knee - root).dot(axis)
                pole = knee - root - axis * along
                if pole.length_squared > 1e-12:
                    knee = self._leg_joint(st, gp, root, root, axis, along, pole.length,
                                           pole.normalized(), rj[1] - rj[0], self._lean(gp, rj, axis))
            j = [root, knee, root + axis * distance]
        elif is_leg and n > 3 and leg_pose.sprawls(rj, st["side"], st["length"], SPRAWL_LIMIT):
            j = self._sprawl_chain(st, gp, root, target)
        elif is_leg and n == 4:
            j = self._hock_chain(st, gp, root, target)
        elif (target - root).length >= sum(lens) * 0.999:
            d = (target - root).normalized()
            for k in range(1, n):
                j[k] = j[k - 1] + d * lens[k - 1]
        else:
            for _ in range(12):
                j[-1] = target.copy()
                for k in range(n - 2, -1, -1):
                    j[k] = j[k + 1] + (j[k] - j[k + 1]).normalized() * lens[k]
                j[0] = root.copy()
                for k in range(1, n):
                    j[k] = j[k - 1] + (j[k] - j[k - 1]).normalized() * lens[k - 1]
                if (j[-1] - target).length < 0.001:
                    break
            self._settle_joints(st, gp, root, j, is_leg)
        aim = j[-1].copy()
        held = set()
        for k in range(1, min(n - 1, len(st["l"].get("joint_limits") or ()) + 1)):
            correction = self._limit_bend(st, k, j[k] - j[k - 1], j[k + 1] - j[k], gp)
            if correction != Matrix.Identity(3):
                held.add(k)
                for i in range(k + 1, n):
                    j[i] = j[k] + correction @ (j[i] - j[k])
        limited = bool(held)
        if limited:
            j = self._restore_length(st, j, gp, (aim - root).length, held)
        if limited and (j[-1] - root).length_squared > 1e-12 and (aim - root).length_squared > 1e-12:
            # A limited joint moved the end: swing the chain at its root back toward where it was.
            swing = arc((j[-1] - root).normalized(), (aim - root).normalized())
            j = [root + swing @ (p - root) for p in j]
        if clear_flank:
            j = self._clear_arm_spans(st, j)
        bones = st["bones"]
        prev = gp.b
        for k in range(n - 1):
            d0 = (gp.b @ (rj[k + 1] - rj[k])).normalized()
            d1 = (j[k + 1] - j[k]).normalized()
            b = arc(d0, d1) @ gp.b
            self._set(bones[k], X(b, j[k]))
            prev = b
        if not is_leg:
            end_b = prev
        elif "knuckle_level" in st and st["swinging"]:
            # Once unloaded, the hand follows its forearm until the next strike.
            follow = math.sin(math.pi * clamp(st["swing_t"], 0., 1.))
            end_b = self._mix_orientation(end_b, prev, follow)
        self._set(bones[-1], X(end_b.copy(), j[-1]))
        self._pose_joint_support(st)
        grasping = self.action == "grasp" and _grasps(st["l"])
        F = st["tip_frame"]
        for jw in st["jaws"]:
            role = jw.get("role", "grip")
            open_ = self._hinge_open(role, self.moving(), 1.0 - self.moving(), st["side"], grasping)
            r = F @ rot(jw["axis"], math.radians(jw["angle"]) * open_) @ F.inverted_safe()
            self._set(jw["bone"], self._carry(jw["bone"], r))

    @staticmethod
    def _foot_basis(st, pitch):
        basis = rot(RIGHTV, pitch)
        if st["l"].get("socket"):
            frame = st["tip_frame"]
            basis = frame @ basis @ frame.inverted_safe()
        return basis

    def _foot_roll(self, st, stance_phase=None, profile=None):
        pitch, pivot = self._roll_profile(st, stance_phase, profile)
        surface = st.get("pad_roll_surface")
        if surface and abs(pitch) > 1e-5:
            # A forward toe landmark can sit above the floor. Find the effective
            # pivot from the lowest point of the fitted pad at this orientation.
            local_up = self._foot_basis(st, pitch).transposed() @ UPV
            response = UPV - local_up
            if response.length_squared > 1e-12:
                rise = st["sole_local"].y - min(p.dot(local_up) for p in surface)
                pivot += response * ((rise - pivot.dot(response)) / response.length_squared)
        return pitch, pivot

    def _roll_profile(self, st, stance_phase=None, profile=None):
        """Pitch of a leg's foot (about the creature's side axis; positive lowers the toe)
        and the point of the foot it turns about, which stays put on the ground.

        From the part's stance (motion.stance): a plantigrade foot lands on its heel with
        the toe raised, rolls flat, then lifts the heel and turns on its toe; digitigrade and
        unguligrade feet stay flat until they turn on the toe. The swing starts from the
        toe-off pitch, raises the toe mid-swing and lands at the stance's strike pitch.
        """
        contacts = st.get("contacts")
        stance = st["l"].get("stance")
        moving = stance_phase is not None or self.moving()
        strike = math.radians(12) if stance == "plantigrade" else 0.0
        toe_off = {"plantigrade": 30, "digitigrade": 22, "unguligrade": 15}.get(stance, 0.0)
        roll_weight = .6 if profile == "walk" else 1.
        if stance_phase is None and self.profile in ("walk", "run"):
            roll_weight = .6 + .4 * self.run_weight
        toe_off = math.radians(toe_off) * roll_weight
        clearance = .20 if self.humanoid else .35
        if stance_phase is None and st["swinging"]:
            s = clamp(st["swing_t"], 0.0, 1.0)
            angle = -clearance * math.sin(math.pi * s)
            if contacts and moving:
                # The foot leaves the ground from its toe, turning about it until the
                # toe-off pitch has faded.
                fade = 1.0 - smooth(clamp(s / .35, 0.0, 1.0))
                landing = smooth(clamp((s - .6) / .4, 0.0, 1.0)) if strike else 0.0
                angle += toe_off * fade - strike * landing
                toe = contacts["toe"] - contacts["sole"] + st["sole_local"]
                heel = contacts["heel"] - contacts["sole"] + st["sole_local"]
                return angle, toe * fade + heel * landing
            return angle, Vector()
        if not contacts or not moving:
            return 0.0, Vector()
        t = stance_phase if stance_phase is not None else clamp(st.get("stance_t", st["phase"] / max(self.duty, 1e-6)), 0.0, 1.0)
        if t < .15 and strike:
            return -strike * (1.0 - smooth(t / .15)), contacts["heel"] - contacts["sole"] + st["sole_local"]
        if t > .6 and toe_off:
            return toe_off * smooth((t - .6) / .4), contacts["toe"] - contacts["sole"] + st["sole_local"]
        return 0.0, Vector()

    def _hock_chain(self, st, gp, root, target):
        """Joints of a three-span leg (hip, knee, hock, foot) reaching for `target`.

        The lower segment keeps its rest angle to the hip-to-foot line, carried as that
        line swings and leans, so the hock stays folded the way it is built instead of
        straightening or flipping forward. If that puts the hock out of the upper two
        spans' reach, the lower segment eases toward the hip-to-foot line until it fits.
        The knee then solves as two spans to the hock, held at its rest sideways offset.
        """
        rj, lens = st["rest_j"], st["lengths"]
        a, b, c = lens
        line = target - root
        lean = self._lean(gp, rj, line)
        rest_lower = (lean @ (gp.b @ (rj[3] - rj[2]))).normalized()
        straight = line.normalized() if line.length_squared > 1e-12 else rest_lower
        if st["swinging"] and (target - rest_lower * c - root).length > a + b - 1e-4:
            # A swinging foot reaching past the leg falls a little short instead of
            # straightening the hock: pull the target back along the hip-to-foot line.
            near, far = 0.0, line.length
            for _ in range(30):
                mid = (near + far) * .5
                if (root + straight * mid - rest_lower * c - root).length > a + b - 1e-4:
                    far = mid
                else:
                    near = mid
            target = root + straight * near
            line = target - root
        hock, blend = target - rest_lower * c, 0.0
        for _ in range(24):
            reach = (hock - root).length
            if abs(a - b) + 1e-4 <= reach <= a + b - 1e-4:
                break
            # Too far: straighten the hock toward the line; too near: fold it the other way.
            blend += 1.0 / 24
            toward = straight if reach > a + b - 1e-4 else -straight
            hock = target - rest_lower.lerp(toward, blend).normalized() * c
        upper = hock - root
        distance = clamp(upper.length, abs(a - b) + 1e-5, a + b - 1e-5)
        axis = upper.normalized() if upper.length_squared > 1e-12 else (gp.b @ (rj[2] - rj[0])).normalized()
        rest_axis = (rj[2] - rj[0]).normalized()
        rest_bend = rj[1] - rj[0]
        rest_bend -= rest_axis * rest_bend.dot(rest_axis)
        hint = lean @ (gp.b @ Vector((0, 0, 1 if rest_bend.z >= 0 else -1)))
        knee = two_span(root, axis, distance, (a, b), hint)
        along = (knee - root).dot(axis)
        pole = knee - root - axis * along
        if pole.length_squared > 1e-12:
            knee = self._leg_joint(st, gp, root, root, axis, along, pole.length, pole.normalized(),
                                   rj[1] - rj[0], lean)
        return [root, knee, root + axis * distance, target.copy()]

    def _sprawl_chain(self, st, gp, root, target):
        """Joints of a sprawling leg (an arthropod's) reaching for `target`.

        The rest chain turns about the body's up axis through the hip until it faces the
        foot, keeping its arch. The joints before the most bent one stay rigid; the
        femur and everything after the bend (carried rigidly) then solve as two spans
        in that turned bend plane. No joint flattens, folds back or drops under the hip.
        """
        rj, n = st["rest_j"], len(st["rest_j"])
        up = gp.b @ UPV
        heading = gp.b @ (rj[-1] - rj[0])
        heading -= up * heading.dot(up)
        wanted = target - root
        wanted -= up * wanted.dot(up)
        turn = Matrix.Identity(3)
        if heading.length_squared > 1e-12 and wanted.length_squared > 1e-12:
            a, b = heading.normalized(), wanted.normalized()
            turn = rot(up, math.atan2(a.cross(b).dot(up), a.dot(b)))
        R = [turn @ (gp.b @ (p - rj[0])) for p in rj]
        line = R[-1]
        bend = max(range(1, n - 1), key=lambda i: (R[i] - line * (R[i].dot(line) / max(line.length_squared, 1e-12))).length)
        base = root + R[bend - 1]
        a, b = (R[bend] - R[bend - 1]).length, (R[-1] - R[bend]).length
        reach = target - base
        distance = clamp(reach.length, abs(a - b) + 1e-5, a + b - 1e-5)
        axis = reach.normalized() if reach.length_squared > 1e-12 else (R[-1] - R[bend - 1]).normalized()
        rest_chord = (R[-1] - R[bend - 1]).normalized()
        hint = R[bend] - R[bend - 1]
        hint -= rest_chord * hint.dot(rest_chord)
        knee = two_span(base, axis, distance, (a, b), hint)
        j = [root + R[i] for i in range(bend)] + [knee]
        carry = arc((R[-1] - R[bend]).normalized(), (base + axis * distance - knee).normalized())
        j += [knee + carry @ (R[i] - R[bend]) for i in range(bend + 1, n)]
        return j

    def _settle_joints(self, st, gp, root, j, is_leg):
        """Place each inner joint between its neighbours on the authored bend side.

        Legs keep their knees at the rest sideways offset (see _leg_joint) and repeat
        the pass so joints placed later don't leave earlier ones off their plane.
        Other chains bent at rest are curled instead (see _curl_chain); a chain straight
        at rest has no authored side and is left as the solver placed it.
        """
        rj, n = st["rest_j"], len(j)
        lean = self._lean(gp, rj, j[-1] - root) if is_leg else None
        for k in [*range(1, n - 1)] * (4 if is_leg else 1):
            rest_axis = (rj[k + 1] - rj[k - 1]).normalized()
            rest_bend = rj[k] - rj[k - 1]
            authored = gp.b @ (rest_bend - rest_axis * rest_bend.dot(rest_axis))
            chord = (j[k + 1] - j[k - 1]).normalized()
            offset = j[k] - j[k - 1]
            radial = offset - chord * offset.dot(chord)
            pole = authored - chord * authored.dot(chord)
            if chord.length_squared <= 1e-10 or pole.length_squared <= 1e-12:
                continue
            if is_leg:
                j[k] = self._leg_joint(st, gp, root, j[k - 1], chord, offset.dot(chord), radial.length,
                                       pole.normalized(), rj[k] - rj[0], lean)

    @staticmethod
    def _lean(gp, rj, line):
        """Rotation carrying a leg's rest hip-to-foot line onto its current line."""
        rest_line = gp.b @ (rj[-1] - rj[0])
        if rest_line.length_squared < 1e-12 or line.length_squared < 1e-12:
            return Matrix.Identity(3)
        return arc(rest_line.normalized(), line.normalized())

    def _leg_joint(self, st, gp, root, previous, chord, along, radius, pole, rest_offset, lean):
        """Place an inner leg joint so the leg swings and leans as one piece, without its knee
        wandering sideways out of the leg.

        The joint can sit anywhere on the circle that keeps both neighbouring segment
        lengths. Ordinary legs take the point on that circle at the joint's rest
        sideways offset, carried with the leg's hip-to-foot line as it swings or leans
        (`lean`), on the authored bend side. A foot placed sideways therefore tilts the
        whole leg rather than kinking it at the knee. Sprawling legs, whose knees
        naturally sweep around the hip, take the authored bend direction.
        """
        center = previous + chord * along
        side = st["side"] or 1.0
        if leg_pose.sprawls(st["rest_j"], side, st["length"], SPRAWL_LIMIT):
            return center + pole * radius
        across = gp.b @ RIGHTV
        other = chord.cross(pole)
        a, b = pole.dot(across), other.dot(across)
        reach = math.hypot(a, b) * radius
        want = (lean @ (gp.b @ rest_offset)).dot(across) - (center - root).dot(across)
        if reach < 1e-9:
            return center + pole * radius
        # When the rest offset is out of reach, the closest point on the circle is used.
        base, spread = math.atan2(b, a), math.acos(clamp(want / reach, -1.0, 1.0))
        angle = min((base + spread, base - spread), key=lambda t: abs(math.atan2(math.sin(t), math.cos(t))))
        return center + (pole * math.cos(angle) + other * math.sin(angle)) * radius

    def _feeding_fin(self, side):
        # Fan the pectorals out and pitch the blades to brake through the strike.
        brace = self.track("fin_brace")
        return euler(.18 * brace, side * .32 * brace, side * .18 * brace)

    def _pose_part(self, p, moving, idle_w):
        b, F, Fi = p["bone"], p["_F"], p["_Fi"]
        rloc = Matrix.Identity(3)
        ph = b * 0.37
        cap = p["cap"]
        if cap == "look":
            tl = self.otime % IDLE_LOOP
            blink = 1.0
            if idle_w > 0.5:
                for bt in (1.6, 4.3):
                    d = abs(tl - bt)
                    if d < 0.09:
                        blink = min(blink, 0.1 + 0.9 * d / 0.09)
            rloc = rot(BACKV, math.radians(10.0 * self.osc(1.0, 0.3)) * idle_w) @ Matrix.Diagonal((1, 1, blink))
        elif p.get("part") == "ear_pinna" and self.action == "scan":
            side = -1. if p["mirrored"] else 1.
            rloc = rot(UPV, side * math.radians(self.track("head_yaw")))
        elif p.get("part") == "cervical_rib_hood" and self.action == "display":
            # Stretch in the local rib plane about the cervical mount.
            rloc = Matrix.Diagonal((1 + .30 * self.track("spread"), 1, 1))
        elif cap == "paddle" and self.action == "suction_feed":
            rloc = Fi @ self._feeding_fin(-1. if p["mirrored"] else 1.) @ F
        elif cap == "flop":
            a = 0.12 * self.osc(2.0, ph) * (0.5 + idle_w * 0.5) + clamp(self.bob_vel * 25.0, -0.4, 0.4) + 0.15 * moving * math.sin(TAU * self.gait_clock * 2.0)
            rloc = rot(RIGHTV, a)
        elif cap == "flap":
            a = 0.08 * self.osc(1.0, ph) * idle_w + 0.06 * math.sin(TAU * self.gait_clock) * moving + self.track("flap") * 0.75 * math.sin(self.time * 9.0)
            rloc = rot(BACKV, a)
            stow = self._stow_rotation(p, "move" if moving > .5 else "stand")
            if stow is not None:
                spread = clamp(self.track("flap"), 0.0, 1.0)
                stow = Matrix.Identity(3).to_quaternion().slerp(stow.to_quaternion(), 1.0 - spread).to_matrix()
                rloc = Fi @ stow @ F @ rloc
        elif cap == "sway":
            rloc = rot(RIGHTV, 0.18 * self.osc(2.0, ph)) @ rot(BACKV, 0.12 * self.osc(1.0, ph * 2.0))
        self._set(b, self._carry(b, F @ rloc @ Fi))
        for k, jw in enumerate(p["jaws"]):
            open_ = self._hinge_open(jw.get("role", "jaw"), moving, idle_w, ph + .6 * k)
            r = F @ rot(jw["axis"], math.radians(jw["angle"]) * open_) @ Fi
            self._set(jw["bone"], self._carry(jw["bone"], r))

    @staticmethod
    def _stow_rotation(p, state):
        """Rotation laying a rigid wing part back along the body (motion.states), or None
        when the part keeps its built pose in `state`."""
        if "span" not in p or state not in p.get("stows", ()):
            return None
        span = Vector(p["span"])
        if span.length_squared < 1e-12:
            return None
        span.normalize()
        back = Vector((.25 * span.x, .25 * max(span.y, 0.0), -1.0)).normalized()
        return arc(span, back)

    def _hinge_open(self, role, moving, idle_w, phase, grasping=False):
        """How far a hinged piece swings through its range (0 as built, 1 at its angle).

        Each hinge's role (motion.hinges in its part file) picks what drives it.
        """
        swimming = self.clip in SWIM_CLIPS
        if role == "jaw":
            return self.track("mouth") + .06 * (.5 + .5 * self.osc(1.0, 2.0 + phase)) * idle_w
        if role == "digit":
            return self.track("finger_curl") if grasping else 0.
        if role == "grip":
            if grasping:
                return self.track("grasp")
            return max(self.track("mouth"), self.track("arms_up")) * .8 + .15 * (.5 + .5 * self.osc(3.0, phase))
        if role == "fin":
            stroke = max(moving, 1.0 if swimming else 0.0)
            return (.15 + .35 * stroke) * (.5 + .5 * math.sin(TAU * self.gait_clock * (1 + stroke) + phase)) \
                + .1 * idle_w * (.5 + .5 * self.osc(2.0, phase))
        if role == "spine":
            # Raised as built; folds down along the body while travelling fast.
            top = max(getattr(self, "run_speed", 0.0), 1e-6)
            return .7 * clamp(abs(self.speed) / top, 0.0, 1.0) * (1.0 - self.track("arms_up"))
        if role == "gill":
            ventilation = .5 + .5 * math.sin(TAU * self.otime / (1.4 if swimming or moving > .5 else 2.6) + phase)
            if self.action == "suction_feed":
                brace = self.track("fin_brace")
                return (1 - brace) * ventilation + brace * self.track("operculum")
            return ventilation
        if role == "lure":
            return .5 + .5 * self.osc(3.0, phase)
        if role == "eye":
            return .3 * idle_w * self.osc(1.0, phase)
        return 0.0


    # ------------------------------------------------------------ blender
    def deform_matrices(self):
        """Per bone 4x4 deformation in recipe space: v_posed = D @ v_rest."""
        out = []
        for i, g in enumerate(self.G):
            m = g.b.to_4x4()
            m.translation = g.o - g.b @ self.rest[i]
            out.append(m)
        return out

    def posed_tip(self, st):
        """World position of a limb chain's end joint."""
        end = st["bones"][-1]
        return self.world @ (self.G[end] @ (st["rest_j"][-1] - self.rest[end]))

    def posed_sole(self, st):
        return self.world @ self._contact(st)


C4 = Matrix(((1, 0, 0, 0), (0, 0, -1, 0), (0, 1, 0, 0), (0, 0, 0, 1)))   # recipe -> Blender
C4i = C4.inverted()


def write_pose(arm_ob, anim, names=None, root_motion=False):
    """Apply the animator's pose to a Blender armature object (pose bones' matrix_basis).

    With root_motion, the creature's travel (world transform) is carried by the root
    bones, so a baked clip moves through space instead of playing in place.
    """
    names = names or anim.rig["names"]
    bones = arm_ob.data.bones
    pbs = arm_ob.pose.bones
    D = anim.deform_matrices()
    if root_motion:
        world = anim.world.b.to_4x4()
        world.translation = anim.world.o
        D = [world @ d for d in D]
    M = []
    for i, nm in enumerate(names):
        M.append(C4 @ D[i] @ C4i @ bones[nm].matrix_local)
    for i, nm in enumerate(names):
        p = anim.parents[i]
        R = bones[nm].matrix_local
        if p >= 0:
            Rp = bones[names[p]].matrix_local
            basis = R.inverted() @ Rp @ M[p].inverted() @ M[i]
        else:
            basis = R.inverted() @ M[i]
        pbs[nm].matrix_basis = basis
    return M
