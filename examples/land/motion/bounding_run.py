"""Author a four-beat canine gallop on the Beagle's fitted limb chains."""
import json
from math import cos, pi, radians, sin

from mathutils import Vector
from scipy.interpolate import CubicSpline

from globberator import baker, file_format
from globberator.animator import Animator, RIGHTV, X, rot, write_pose
from gallop_cycle import paw_phase as sample_paw, solve_reach

FRAMES = 16
SUBSTEPS = 8
DURATION = FRAMES / baker.FPS
STRIDE = 1.91  # normalized withers heights per complete cycle
TAU = 2 * pi


def periodic(values):
    """The first pose and its velocity agree at both ends of the loop."""
    count = len(values)
    phases = [i / count for i in range(count + 1)]
    return CubicSpline(phases, [*values, values[0]], bc_type="periodic")


# Phase zero is the first hind touchdown. Positive pitch lowers the muzzle.
PITCH = periodic([-7, -11, -6, 1, 9, 11, 7, -1])
HEIGHT = periodic([-.085, -.130, -.114, -.067, -.088, -.116, -.058, -.030])
FLEX = periodic([9, 5, -3, -9, -10, -2, 10, 16])
HIND_PASTERN = periodic([40, 44, 12, -27, -38, 2, 38, 45])
FORE_PASTERN = periodic([34, 26, -31, -62, -22, 25, 40, 34])
# Sagittal orientations in the filmed Dog S trial, sampled from touchdown to
# the next ipsilateral touchdown. Only unloaded reach/recovery follows these
# directions; the Beagle controls its own stance, segment lengths and ground.
FORE_UPPER = periodic([-28,-44,-56,-61,-60,-57,-53,-46,-33,-17,-2,8,12,13,9,-5])
FORE_LOWER = periodic([14,8,-4,-18,-21,-7,16,33,41,49,58,65,64,54,37,20])
HIND_UPPER = periodic([54,44,31,16,5,1,0,-3,-2,8,23,36,45,49,51,51])
HIND_LOWER = periodic([8,-9,-28,-37,-41,-43,-44,-47,-57,-69,-67,-52,-32,-11,7,12])
NECK_CARRIAGE = {"spine_7": 14, "spine_8": 19, "spine_9": 8, "spine_10": -11, "spine_11": -20}


class Bound(Animator):
    def _foot_roll(self, leg, stance_phase=None, profile=None):
        # Keep the same pad material point in contact through support. The paw
        # follows the unloaded wrist and levels before the next touchdown.
        if not leg["swinging"]:
            return 0., Vector()
        swing = leg["swing_t"]
        if leg["l"]["uid"] == "fore":
            # Flex carpus and digits together during pickup. The toes trail
            # before the paw opens again for the next loading interval.
            pitch = 80 * sin(pi * swing) ** 2 * (1.35 - swing)
        else:
            pitch = 29 * sin(pi * swing) ** 2
        return radians(pitch), Vector()

    def _hock_chain(self, leg, parent, root, target):
        """Fit the reference pastern direction and solve two proximal segments."""
        if "bound_phase" not in leg:
            return super()._hock_chain(leg, parent, root, target)
        upper, middle, lower = leg["lengths"]
        phase = leg["bound_phase"]
        hind = leg["l"]["uid"] == "hind"
        if not hind:
            # The humerus rides the scapula through reach and retracts beneath
            # the chest under load. The rib cage remains on the spine.
            root = root + Vector((.040 * leg["side"], .010 * cos(TAU * phase),
                                  .035 * cos(TAU * (phase + .18))))
        angle_curve = HIND_PASTERN if hind else FORE_PASTERN
        angle = radians(float(angle_curve(phase)))
        pastern = Vector((0., -cos(angle), sin(angle)))
        if leg["swinging"]:
            # Film-guided orientation gives the radius a discernible advance
            # while the hand trails it, and the hock folds under the pelvis.
            # Near release and plant use the exact original ground trajectories.
            upper_curve, lower_curve = (HIND_UPPER,HIND_LOWER) if hind else (FORE_UPPER,FORE_LOWER)
            alpha = radians(float(upper_curve(phase)))
            beta = radians(float(lower_curve(phase)))
            free = root + Vector((0, -upper*cos(alpha)-middle*cos(beta)-lower*cos(angle),
                                  upper*sin(alpha)+middle*sin(beta)+lower*sin(angle)))
            swing_weight = .5 * sin(pi*leg["swing_t"])**2
            target = target.copy()
            target.z += swing_weight*(free.z-target.z)
            target.y += swing_weight*(max(free.y, target.y-.025)-target.y)
        bend = Vector((0. if hind else .18 * leg["side"], 0., 1. if hind else -1.))
        return solve_reach(root, target, leg["lengths"], pastern, bend,
                           radians(150 if hind else 154), .09 if leg["swinging"] else 0., .10)

    def bound_pose(self, phase):
        self.flag = [False] * len(self.rest)
        self._set(0, X())
        spine = self.rig["spine"]
        hub = self.rig["hub"]
        pivot = spine[hub]
        pitch = float(PITCH(phase))
        flex = float(FLEX(phase))
        # Leave the ground as one body after the last forepaw releases.
        # Move both trunk and paw goals together through the gathered flight.
        flight = .023 * sin(pi * (phase-.795)/.205)**2 if phase > .795 else 0.
        load_height = .040 * (.5-.5*cos(TAU*phase))**3
        height = float(HEIGHT(phase)) + .026 + flight + load_height
        origin = self.rest[pivot] + Vector((0, height, 0))
        self._set(pivot, X(rot(RIGHTV, radians(pitch)), origin))
        for j in range(hub - 1, -1, -1):
            # Lumbar flex brings the pelvis forward as the hind paws gather.
            self._set(spine[j], self._carry(spine[j], rot(RIGHTV, radians(-flex / max(1, hub)))))
        for j in range(hub + 1, len(spine)):
            # Lower the base of the neck and counter the pitch at the poll.
            angle = (flex * .19 - pitch * .66) / (len(spine) - hub - 1)
            angle += NECK_CARRIAGE.get(self.rig["names"][spine[j]], 0)
            self._set(spine[j], self._carry(spine[j], rot(RIGHTV, radians(angle))))

        standing = []
        for leg in self.legs:
            hind = leg["l"]["uid"] == "hind"
            near = leg["side"] > 0
            touchdown = (.10 if near else 0.) if hind else (.42 if near else .52)
            duty = .29 if hind else .275
            paw_phase, leg["swinging"], swing = sample_paw(phase, touchdown, duty)
            leg["bound_phase"] = paw_phase
            leg["swing_t"] = swing
            # Travel-corrected footprints stay fixed throughout support.
            advance = swing * swing * (3 - 2 * swing)
            rest = leg["rest_j"][0]
            lead = duty * STRIDE * (.57 if hind else .52)
            # Author the ankle path. The solver consumes a sole landmark: a
            # change to the pad mesh can move that landmark along the paw.
            # Adding its measured offset retains the mechanical limb reach.
            ankle_offset = -.148 if hind else -.025
            forward = rest.z + lead + STRIDE * (advance - paw_phase) + ankle_offset + leg["sole_local"].z
            clearance = (.182 if hind else .163) * sin(pi * swing) ** 1.65
            # During gathering, hind paws pass on a wider track than forepaws.
            lane = (.017 + .021 * sin(pi * swing) ** 2 if hind else -.018) * leg["side"]
            target = Vector((leg["rest_j"][-1].x + lane, clearance + flight, forward))
            self._solve(leg, target, True)
            if not leg["swinging"]:
                standing.append(self.rig["names"][leg["bones"][-1]])

        for limb in [*self.apps, *self.arms]:
            if limb["l"]["uid"] != "stern":
                continue
            for j, bone in enumerate(limb["bones"]):
                angle = (-32 if j == 0 else -4) + 2.8 * cos(TAU * phase - j * .30)
                self._set(bone, self._carry(bone, rot(RIGHTV, radians(angle))))
        self._carry_unposed()
        return standing


def bake(arm, rig):
    animal = Bound(rig)
    frames, poses, travel = [], [], []
    for sample in range(SUBSTEPS * FRAMES + 1):
        frame = sample / SUBSTEPS
        phase = frame / FRAMES
        standing = animal.bound_pose(phase % 1)
        write_pose(arm, animal)
        snapshot = baker._snapshot(arm)
        if poses:
            for name, (_, rotation, _) in snapshot.items():
                if rotation.dot(poses[-1][name][1]) < 0:
                    rotation.negate()
        poses.append(snapshot)
        travel.append([0., 0., phase * STRIDE, 0.])
        frames.append({"time": frame / baker.FPS, "travel": travel[-1][:3], "stance": standing})

    action = baker._keyframe(arm, "run", poses)
    for curve in baker._action_curves(action, getattr(arm.animation_data, "action_slot", None)):
        for key in curve.keyframe_points:
            key.co.x = 1 + (key.co.x - 1) / SUBSTEPS
            key.interpolation = "LINEAR"
    action[file_format.ACTION_LOOP] = True
    action[file_format.ACTION_LENGTH] = DURATION
    action[file_format.ACTION_ROOT_TRAVEL] = json.dumps({
        "fps": SUBSTEPS * baker.FPS, "columns": ["x", "y", "z", "yaw_degrees"], "samples": travel,
    })
    baker._add_track(arm, "run", action)
    lengths = {rig["names"][leg["bones"][-1]]: leg["length"] for leg in animal.legs}
    return DURATION, {"legs": lengths, "frames": frames}
