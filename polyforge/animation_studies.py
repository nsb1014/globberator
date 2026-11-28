"""Original, in-place motion schematics for the creature motion catalog.

Frames use normalized screen coordinates, with y increasing downward. The
diagrams are authored pose studies. They do not contain source video pixels.
"""

from dataclasses import dataclass
import math

from .animation_transitions import (
    AIR_KEYS, FISH_KEYS, GROUND_KEYS, bird_u_turn, channel, ground_foot, turn_fish,
)

TAU = math.tau
AERIAL = {"bird", "bat", "flying_insect", "glider"}
AQUATIC = {"fish", "cetacean", "paddler", "radial"}
FOOTFALLS = {
    "walk": ((0, .50, .25, .75), .64),
    "trot": ((0, .50, .50, 0), .48),
    "run": ((0, .50, .50, 0), .36),
    "gallop": ((0, .17, .44, .61), .26),
    "crawl": ((0, .55, .28, .83), .76),
    "climb": ((0, .50, .75, .25), .64),
}


@dataclass
class Pose:
    x: float = 0
    y: float = 0
    pitch: float = 0
    head: float = 0
    jaw: float = 0
    wing: float = 0
    tail: float = 0
    reach: float = 0
    fold: float = 0


def ease(x):
    x = max(0., min(1., x))
    return x * x * (3 - 2 * x)


def track(t, *keys):
    for (a, x), (b, y) in zip(keys, keys[1:]):
        if t <= b:
            return x + (y-x)*ease((t-a)/(b-a))
    return keys[-1][1]


def motion(entry, t):
    pattern = entry["pattern"]
    action = entry["action"]
    beat = TAU*t
    direction = -1 if "left" in action.split("_") else 1
    settings = entry.get("style", {})
    stride = settings.get("stride", 1)
    lift = settings.get("lift", 1)
    pitch = settings.get("pitch", 1)
    tilt = settings.get("tilt", 1)
    reach = settings.get("reach", 1)
    p = Pose()
    if pattern in FOOTFALLS:
        p.y = -.009 * lift * math.cos(2*beat)
        if pattern == "gallop":
            p.y -= .027 * lift * math.cos(beat-.8)
        p.pitch = ({"walk": .025, "trot": .045, "run": .07, "gallop": .125,
                    "crawl": .018, "climb": .04}[pattern] * pitch * math.sin(beat))
        p.tail = .15 * math.sin(beat-.6)
        if "start" in action or "accelerat" in action:
            p.x = -.055 + .11 * ease(t)
            p.pitch += .14 * (1-ease(t))
        if "reverse" in action or "back" in action:
            p.pitch *= -1
    elif pattern == "hop":
        p.y = -.12*lift*math.sin(math.pi*t)**2
        p.fold = .6 * math.sin(math.pi*t) + .28 * math.cos(beat)**2
        p.x = .065 * stride * (math.sin(beat)*.45 if entry["loop"] else 2*t-1)
        p.pitch = -.13 * pitch * math.sin(beat)
    elif pattern == "dive":
        cetacean = entry["archetype"] == "cetacean"
        p.x = -.12 + .20 * ease(t)
        p.y = track(t, (0, 0), (.24, -.075 if cetacean else .028), (.57, .082), (1, .25))
        p.pitch = track(t, (0, 0), (.28, .53 if cetacean else .24),
                        (.56, .85 if cetacean else .48), (1, .08))
        p.tail = track(t, (0, 0), (.28, -.32), (.55, -.89), (.76, .49), (1, 0))
        p.wing = .45 * math.sin(beat)
    elif action == "surface_for_breath":
        p.x = -.10 + .18 * ease(t)
        p.y = track(t, (0, .15), (.39, -.095), (.55, -.11), (1, .04))
        p.pitch = track(t, (0, -.13), (.29, -.41), (.56, -.11), (1, .04))
        p.tail = .60 * math.sin(beat - .8)
    elif pattern in {"fly", "glide", "takeoff", "land"}:
        p.wing = -.23 if pattern == "glide" else math.sin(beat)
        p.pitch = .055 * pitch * math.sin(beat-.45)
        p.y = -.012*lift*math.cos(beat-.45)
        if pattern == "takeoff":
            p.y = .18-.28*ease(t)
            p.pitch -= .30 * (1-ease(t))
            p.wing *= .45 + .55*ease(t)
            p.fold = ease(t)
        elif pattern == "land":
            p.y = -.10+.28*ease(t)
            p.pitch = -.20*pitch*math.sin(math.pi*t)
            p.wing *= 1-.7*ease(t)
            p.fold = 1-ease(t)
        elif "hover" in action:
            p.wing = math.sin(2*beat)
            p.y *= .35
        elif "bank" in action or "turn" in action:
            p.wing += .19 * direction * math.sin(math.pi*t)
            p.pitch -= .15*tilt*direction*math.sin(math.pi*t)
    elif pattern in {"swim", "paddle", "undulate", "pulse"}:
        p.tail = math.sin(beat)
        p.wing = math.cos(beat)
        p.y = .018*lift*math.sin(beat-.65)
        p.pitch = .05*pitch*math.sin(beat)
        p.fold = .5+.5*math.cos(beat)
        p.reach = stride
        if "dive" in action or "sink" in action or "descend" in action:
            p.y += .16*ease(t)
            p.pitch += .32*pitch*math.sin(math.pi*t)
        elif "surface" in action or "ascend" in action:
            p.y -= .16*ease(t)
            p.pitch -= .32*pitch*math.sin(math.pi*t)
        elif "back" in action or "reverse" in action:
            p.tail *= -1
            p.wing *= -1
    elif pattern == "idle":
        p.y = .009*lift*math.cos(beat)
        p.head, p.tail, p.wing = .065*tilt*math.sin(beat), .26*math.sin(beat-.9), .10*math.sin(beat)
        if "groom" in action or "preen" in action or "scratch" in action:
            p.head = .52 * reach * math.sin(math.pi*t)**2
            p.reach = .65 * math.sin(2*beat)**2
    elif pattern == "look":
        p.head = direction * tilt * track(t,(0,0),(.22,-.45),(.46,-.45),(.73,.32),(1,0))
        p.pitch = direction * .08*math.sin(beat)
        if "prey" in action:
            p.reach = .7 * reach * math.sin(math.pi*t)**2
        elif "probe" in action:
            p.reach = .5 * reach * math.sin(2*beat)**2
    elif pattern == "rest":
        p.y = .15*lift*ease(t*2) if not entry["loop"] else .15+.008*math.cos(beat)
        p.fold, p.head = (.75 if entry["loop"] else .75*ease(t*2)), .29
        if action == "sit":
            p.y *= .55
            p.pitch -= .18*ease(t*2)
            p.head *= .5
        elif action == "shelter_rest":
            p.y *= .75
            p.pitch = -.075
            p.fold = .9
        elif "groom" in action or "preen" in action:
            p.y *= .42
            p.reach = .72*math.sin(beat)**2
            p.head = .35 + .44*math.sin(beat-.4)**2
            p.wing = -.28 + .25*math.sin(beat)
        elif "curl" in action:
            p.pitch = .24
            p.fold = .95
    elif pattern in {"feed", "drink"}:
        p.head = reach*track(t,(0,0),(.27,.82),(.70,.73),(1,0))
        p.jaw = .64 * math.sin(3*beat)**2 * ease(t*4)*(1-ease((t-.75)*4))
        p.pitch = pitch * (.15 if pattern == "feed" else .22)*math.sin(math.pi*t)**2
        p.reach = .6*math.sin(math.pi*t)**2
    elif pattern == "display":
        p.head = -.34*tilt*math.sin(math.pi*t)**2
        p.jaw = .88*math.sin(math.pi*t)**2
        p.pitch = -.22*pitch*math.sin(math.pi*t)**2
        p.wing = .85*math.sin(math.pi*t)
        p.tail = .6*math.sin(math.pi*t)
    elif pattern == "attack":
        p.x = stride*track(t,(0,0),(.25,-.075),(.51,.14),(1,.015))
        p.pitch = pitch*track(t,(0,0),(.25,-.23),(.52,.28),(1,0))
        p.reach = reach*track(t,(0,0),(.24,-.33),(.52,1),(1,0))
        p.jaw = track(t,(0,0),(.40,.69),(.54,.12),(1,0))
        p.head = .28*math.sin(math.pi*t)**2
        p.wing = .75*math.sin(math.pi*t)**2
    elif pattern in {"dodge", "hit"}:
        p.x = -.115*stride*track(t,(0,0),(.22,1),(.43,.86),(1,0))
        p.y = .065*lift*math.sin(math.pi*t)**2
        p.pitch = -.24*pitch*math.sin(math.pi*t)**2
        p.head = -.4*tilt*math.sin(math.pi*t)**2
        p.fold = .30*math.sin(math.pi*t)**2
    elif pattern in {"fall", "rise"}:
        f = ease(t) if pattern == "fall" else 1-ease(t)
        p.y, p.pitch, p.fold = .16*f, .48*pitch*f, .88*f
        p.head, p.wing = .32*f, -.28*f
    elif pattern == "turn":
        p.x = .055*stride*direction*math.sin(beat)
        p.head = .43*tilt*direction*math.sin(math.pi*t)
        p.pitch = -.15*pitch*direction*math.sin(math.pi*t)
        p.tail = .46*direction*math.sin(beat)
        p.wing = .6*direction*math.sin(beat)
    elif pattern == "stop":
        p.x = -.08+.13*stride*ease(t)
        p.pitch = .24*pitch*math.sin(math.pi*t)**2
        p.y = .045*lift*math.sin(math.pi*t)**2
        p.fold = .25*math.sin(math.pi*t)**2
    return p


def phase_label(entry, frame, count):
    if "phases" in entry:
        return entry["phases"][round(7 * frame / (count - 1))]
    if entry["loop"]:
        pattern = entry["pattern"]
        if pattern == "gallop":
            labels = ("Hind contact", "Hind transfer", "Hind drive", "Fore reach",
                      "Fore contact", "Fore transfer", "Fore release", "Gather")
        elif pattern in {"walk", "trot", "run", "crawl", "climb"}:
            labels = ("Contact", "Load", "Pass", "Push", "Opposite contact", "Load", "Pass", "Swing")
        elif pattern == "hop":
            labels = ("Load", "Drive", "Lift", "Flight", "Apex", "Descent", "Contact", "Absorb")
        elif pattern in {"swim", "paddle", "undulate", "pulse", "fly"}:
            labels = ("Prepare", "Reach", "Power", "Drive", "Release", "Recover", "Fold", "Reset")
        else:
            labels = ("Neutral", "Ease in", "Change", "Peak", "Hold", "Release", "Settle", "Return")
    else:
        if entry["action"] == "surface_for_breath":
            return ("Submerged", "Pitch up", "Approach surface", "Breathe",
                    "Travel at surface", "Head levels", "Set fins", "Glide")[min(7, frame*8//count)]
        labels = {
            "takeoff": ("Support", "Load", "Reach", "Push off", "Release", "Climb", "Stabilize", "Airborne"),
            "land": ("Approach", "Align", "Brake", "Extend", "Touch", "Load", "Settle", "Support"),
            "feed": ("Orient", "Lower", "Reach", "Contact", "Gather", "Process", "Withdraw", "Settle"),
            "drink": ("Orient", "Lower", "Reach", "Contact", "Sip", "Swallow", "Raise", "Settle"),
            "dive": (("Surface", "Gather", "Nose dips", "Flukes rise", "Flukes clear", "Tail follows",
                      "Flukes submerge", "Level at depth") if entry["archetype"] == "cetacean" else
                     ("Cruise", "Set fins", "Nose dips", "Stroke", "Descend", "Reduce pitch",
                      "Trim", "Level at depth")),
            "hit": ("Neutral", "React", "Recoil", "Brace", "Hold", "Release", "Recover", "Settle"),
            "fall": ("Upright", "Unsteady", "Yield", "Lower", "Catch", "Absorb", "Settle", "Down"),
            "rise": ("Down", "Brace", "Load", "Extend", "Rise", "Balance", "Settle", "Upright"),
        }.get(entry["pattern"], ("Start", "Prepare", "Windup", "Initiate", "Main pose", "Follow-through", "Recover", "End"))
    return labels[min(7, frame*8//count)]


class Drawing:
    def __init__(self, pose):
        self.paths = []
        self.pose = pose
        self.center = (.49, .51)
        self.foreshorten = 1

    def point(self, point):
        x, y = point
        cx, cy = self.center
        s, c = math.sin(self.pose.pitch), math.cos(self.pose.pitch)
        return (cx+self.pose.x + self.foreshorten*((x-cx)*c-(y-cy)*s),
                cy+self.pose.y + (x-cx)*s+(y-cy)*c)

    def path(self, points, role, closed=False, *, fixed=False):
        projected = points if fixed else [self.point(p) for p in points]
        self.paths.append({"points": [(round(x, 4), round(y, 4)) for x, y in projected],
                           "role": role, "closed": closed})

    def ellipse(self, x, y, rx, ry, role, angle=0):
        ca, sa = math.cos(angle), math.sin(angle)
        self.path([(x+rx*math.cos(a)*ca-ry*math.sin(a)*sa,
                    y+rx*math.cos(a)*sa+ry*math.sin(a)*ca)
                   for a in (TAU*i/24 for i in range(24))], role, True)

    def eye(self, x, y):
        self.ellipse(x,y,.009,.012,"accent")

    def leg(self, root, foot, bend, role, hoof=False, hind=False):
        x, y = self.point(root)
        fx, fy = foot
        knee = (x + (fx-x)*.44 + bend, y+(fy-y)*.46)
        joints = [(x,y), knee]
        if hoof and hind:
            stifle = (x + (fx-x)*.32 + .04, y+(fy-y)*.33)
            hock = (fx-.045, y+(fy-y)*.67)
            joints = [(x,y), stifle, hock]
        self.path([*joints,(fx,fy),(fx+(.044 if hoof else .027),fy)], role, fixed=True)
        if hoof:
            self.path([(fx-.016,fy-.021),(fx+.032,fy-.021),(fx+.044,fy),
                       (fx-.013,fy)], role, True, fixed=True)


def footprint(entry, pose, t, root_x, index, count):
    pattern = entry["pattern"]
    scale = entry.get("style", {})
    stride, lift = scale.get("stride",1), scale.get("lift",1)
    if pattern == "hop":
        return root_x-.015+pose.x*.35, .83 + pose.y*.82
    if pattern not in FOOTFALLS:
        if pattern in {"attack","dodge","hit","turn","stop"}:
            return root_x+(pose.x if index%2 else pose.x*.35), .83-.055*abs(pose.reach)*(index%2)
        return root_x, .83
    offsets, duty = FOOTFALLS[pattern]
    if count == 2:
        offset = index*.5
    elif count == 6:
        offset = .5 * ((index + index//3) % 2)
    else:
        offset = offsets[index]
    p = (t-offset) % 1
    z = 1-2*p/duty if p < duty else -1+2*ease((p-duty)/(1-duty))
    if "back" in entry["action"] or "reverse" in entry["action"]:
        z = -z
    h = 0 if p < duty else math.sin(math.pi*(p-duty)/(1-duty))**2
    step = {"walk":.058,"trot":.074,"run":.093,"gallop":.124,"crawl":.047,"climb":.055}[pattern]
    return root_x+step*stride*z, .83-.10*lift*h*(1 if pattern != "crawl" else .48)


def ground(d, entry, t):
    arch, p = entry["archetype"], d.pose
    action = entry["action"]
    keys = GROUND_KEYS.get(action) if arch == "hoofed_quadruped" else None
    if keys:
        p.x, p.y, p.pitch, p.head, p.tail, d.foreshorten = channel(keys["body"], t)
        p.fold = 0
    count = 2 if arch in {"biped","hopper"} else 6 if arch == "hexapod" else 4
    d.path([(.07,.855),(.93,.855)], "ground", fixed=True)
    if arch == "climber" and entry["pattern"] == "climb":
        # These views expose the support surface and alternate grips.
        ceiling = "ceiling" in entry["action"]
        traverse = "traverse" in entry["action"]
        start = len(d.paths)
        d.path([(.68,.15),(.68,.84)], "ground", fixed=True)
        d.path([(.46,.63),(.55,.73),(.65,.71-.13*math.sin(TAU*t)),
                (.68,.72-.13*math.sin(TAU*t))], "far", fixed=True)
        d.path([(.47,.42),(.58,.31),(.68,.31+.12*math.sin(TAU*t))],"far",fixed=True)
        d.ellipse(.48,.52,.10,.19,"body",-.38)
        d.ellipse(.56,.32,.071,.061,"head")
        d.eye(.584,.307)
        d.path([(.45,.61),(.53,.65),(.68,.60+.14*math.sin(TAU*t))],"limb",fixed=True)
        d.path([(.46,.46),(.56,.44),(.68,.42-.12*math.sin(TAU*t))],"limb",fixed=True)
        d.path([(.42,.63),(.29,.73),(.24,.67)],"tail")
        if ceiling or traverse:
            for path in d.paths[start:]:
                if ceiling:
                    path["points"] = [(.49+(y-.48)*.83, .61-(x-.45)*1.32)
                                      for x,y in path["points"]]
                else:
                    path["points"] = [(.49+(x-.49)*.83 + .07*math.sin(TAU*t), .26+y*.59)
                                      for x,y in path["points"]]
        return
    if arch == "biped":
        d.center = (.49,.55)
        for side in (1,0):
            x = .492 + (.02 if side else -.02)
            foot = footprint(entry,p,t,x+.02,side,2)
            d.leg((x,.53),foot, (.052 if side else .044)*(1-.45*p.fold), "far" if side else "limb")
            if side:
                swing = .075*math.sin(TAU*t) if entry["pattern"] in FOOTFALLS else .06*p.reach
                d.path([(.50,.36),(.56+swing,.46),(.55+swing,.56)],"far")
        d.ellipse(.49,.415,.069,.15,"body",-.18)
        d.ellipse(.51+.031*p.head,.225+.046*p.head,.057,.079,"head")
        d.eye(.535+.031*p.head,.21+.046*p.head)
        swing = -.08*math.sin(TAU*t) if entry["pattern"] in FOOTFALLS else .12*p.reach
        d.path([(.49,.35),(.42+swing,.47),(.48+swing,.56-.075*p.reach)],"limb")
        return
    buggy = arch == "hexapod"
    hopper = arch == "hopper"
    if hopper:
        roots = [(.44,.58),(.40,.59)]
    elif buggy:
        roots = [(.33,.56),(.47,.57),(.63,.56),(.35,.59),(.48,.62),(.66,.59)]
    else:
        roots = [(.34,.54),(.37,.58),(.61,.54),(.65,.58)]
    order = [0,2,1,3] if count==4 else list(range(count))
    if buggy:
        order = list(range(6))
    for stage in (0,1):
        for rank, idx in enumerate(order):
            if ((rank < count/2) != (stage==0)):
                continue
            x,y = roots[idx]
            foot = (ground_foot(keys, action, idx, x, t) if keys else
                    footprint(entry,p,t,x,idx,count))
            if idx == count-1 and "groom" in entry["action"]:
                foot = (foot[0]+.08*p.reach, foot[1]-.26*p.reach)
            if p.fold:
                foot = (foot[0]+.055*p.fold*(1 if idx%2 else -1),foot[1]-.02*p.fold)
            if buggy:
                knee = d.point((x + (x-.48)*.52, y-.105+.04*p.fold))
                d.path([d.point((x,y)),knee,(foot[0]+(x-.48)*.7,foot[1])],"far" if stage==0 else "limb",fixed=True)
            else:
                bend = -.042 if idx < 2 else .032
                d.leg((x,y), foot, bend, "far" if stage==0 else "limb",
                      hoof=arch=="hoofed_quadruped", hind=idx<2 and not hopper)
        if stage == 0:
            if buggy:
                d.ellipse(.38,.49,.18,.105,"body",-.02)
                d.ellipse(.57,.52,.10,.076,"body")
            elif hopper:
                d.ellipse(.45,.50,.118,.17,"body",.35)
                d.path([(.39,.54),(.28,.60),(.18,.64+.06*p.tail)],"tail")
            else:
                d.ellipse(.47,.463,.205,.112,"body")
                d.ellipse(.61,.464,.095,.112,"body",-.24)
                if arch == "pawed_quadruped" or arch == "climber":
                    d.path([(.27,.46),(.18,.49-.07*p.tail),(.10,.39-.08*p.tail)],"tail")
                else:
                    d.path([(.29,.47),(.22,.53-.07*p.tail),(.154,.60-.12*p.tail)],"tail")
    hx = .704 if not hopper else .61
    hy = .452 if not hopper else .325
    hy += .16*p.head
    hx += .08*p.reach
    d.ellipse(hx,hy,.089 if not buggy else .074,.063,"head",p.head)
    d.eye(hx+.025,hy-.014)
    if arch == "hoofed_quadruped":
        d.path([(hx-.05,hy-.044),(hx-.085,hy-.085),(hx-.04,hy-.101)],"accent")
    elif buggy:
        for offset in (-.03,.025):
            d.path([(hx+.025,hy+offset),(hx+.092,hy-.052+offset),(hx+.119,hy-.04+offset)],"accent")
    elif hopper:
        d.path([(hx-.025,hy-.047),(hx-.064,hy-.16),(hx-.038,hy-.181),(hx+.007,hy-.041)],"limb")
        d.path([(hx+.01,hy-.048),(hx+.003,hy-.17),(hx+.032,hy-.166),(hx+.038,hy-.046)],"limb")
        d.path([(.52,.40),(.59,.46),(.65+.045*p.reach,.48)],"limb")
    if p.jaw:
        d.path([(hx+.037,hy+.015),(hx+.081,hy+.022+.033*p.jaw)],"accent")


def hanging_bat(d, t, threat):
    d.path([(.16, .16), (.84, .16)], "ground", fixed=True)
    center = .5 + .037 * math.sin(TAU * t)
    spread = (track(t, (0, 0), (.18, .12), (.36, .72), (.54, 1),
                    (.69, .88), (.85, .29), (1, 0)) if threat else 0)
    d.path([(.456, .16), (.446, .20), (center - .062, .35)], "far", fixed=True)
    d.path([(.544, .16), (.554, .20), (center + .062, .35)], "limb", fixed=True)
    d.ellipse(center, .45, .072, .127, "body")
    for side, role in ((-1, "far"), (1, "limb")):
        d.path([(center + side * across, y) for across, y in (
            (.027, .39), (.077+.105*spread, .36-.075*spread),
            (.080+.297*spread, .54-.12*spread), (.06+.238*spread, .57+.015*spread),
            (.044+.155*spread, .57), (.034+.095*spread, .614), (.016, .547),
        )], role, True)
    d.ellipse(center, .599, .060, .05, "head")
    for side in (-1, 1):
        d.path([(center + side*.027, .627), (center + side*.049, .694),
                (center + side*.065, .617)], "head", True)
        d.eye(center + side*.021, .602)


def air(d, entry, t):
    arch, p = entry["archetype"], d.pose
    action = entry["action"]
    if arch == "bat" and action in {"hang_idle", "wing_threat"}:
        p.x = p.y = p.pitch = 0
        hanging_bat(d, t, action == "wing_threat")
        return
    if arch == "bird" and action == "flight_u_turn":
        bird_u_turn(d, t)
        return
    keys = AIR_KEYS.get((arch, action))
    if keys:
        p.x, p.y, p.pitch, wing, far_wing, tuck, d.foreshorten, step = channel(keys, t)
        p.tail = -p.pitch
    else:
        wing = far_wing = p.wing
    if action in {"perch_push_takeoff", "perch_flare_land", "leaf_release_takeoff"}:
        left, right = ((.23, .55) if action == "perch_push_takeoff" else
                       (.44, .71) if action == "perch_flare_land" else (.17, .58))
        d.path([(left, .88), (right, .88)], "ground", fixed=True)
    elif entry["pattern"] in {"takeoff","land","walk","idle","rest","feed","attack","display","hit","rise","fall"}:
        d.path([(.07,.88),(.93,.88)],"ground",fixed=True)
        if entry["pattern"] not in {"land","takeoff"}:
            d.pose.y += .11
    far_tip = (.20-.04*far_wing,.38+.16*far_wing)
    far_mid = (.35,.39+.09*far_wing)
    fold = (1 - ease(t * 5) if action == "perch_push_takeoff" else
            ease((t - .73) / .27) if action == "perch_flare_land" else 0)
    if fold:
        far_tip = (far_tip[0] + .13 * fold, far_tip[1] + .12 * fold)
    d.path([(.53,.48),far_mid,far_tip,(.38,.49),(.46,.54)],"far",True)
    if arch == "glider":
        d.path([(.27,.58),(.34,.40),(.58,.33-.11*wing),(.69,.47),(.55,.63),(.38,.67)],"far",True)
        d.path([(.31,.55),(.22,.59),(.12,.54+.06*p.tail)],"tail")
    if arch == "flying_insect":
        for x,y,r in ((.36,.535,.12),(.50,.515,.079),(.61,.51,.06)):
            d.ellipse(x,y,r,.057,"body")
        wingtip = (.21-.055*wing,.31+.19*wing)
        d.path([(.51,.51),(.365,.31+.09*wing),wingtip,(.30,.49+.13*wing),(.43,.55)],"limb",True)
        other_wing = far_wing if keys else wing
        d.path([(.50,.52),(.27,.48+.09*other_wing),(.23,.48+.18*other_wing),(.35,.605),(.46,.56)],"far",True)
        for k in range(3):
            x=.45+.06*k
            d.path([(x,.55),(x-.045,.62),
                    (x+.024,.68+.035*p.reach-.15*p.reach*(k==2)-(.08*tuck if keys else 0))],"limb")
        d.path([(.65,.49),(.73,.41),(.78,.42)],"accent")
        d.path([(.65,.50),(.75,.47),(.79,.49)],"far")
        d.eye(.628,.501)
        return
    d.ellipse(.47,.515,.162,.091,"body",-.14)
    if arch == "bird":
        tip = (.18-.06*wing,.28+.35*wing)
        feather = [(.52,.49),(.41,.35+.08*wing),(.30,.32+.18*wing),tip,
                   (.21,.36+.34*wing),(.27,.38+.30*wing),(.25,.43+.26*wing),
                   (.36,.43+.18*wing),(.43,.54)]
        if fold:
            closed_wing = [(.53,.47),(.49,.432),(.40,.435),(.30,.515),(.35,.56),
                           (.37,.557),(.40,.56),(.47,.544),(.52,.509)]
            feather = [(x + fold * (a - x), y + fold * (b - y))
                       for (x, y), (a, b) in zip(feather, closed_wing)]
        d.path(feather,"limb",True)
        d.path([(.35,.54),(.225,.49+.04*p.tail),(.18,.533+.06*p.tail),(.32,.587)],"tail",True)
    elif arch == "bat":
        d.path([(.53,.50),(.43,.39+.12*wing),(.34,.33+.2*wing),(.16,.29+.30*wing),
                (.22,.40+.25*wing),(.27,.41+.22*wing),(.30,.49+.18*wing),
                (.34,.46+.13*wing),(.36,.58),(.43,.56)],"limb",True)
    else:
        d.path([(.53,.47),(.43,.37+.09*wing),(.30,.43+.13*wing),
                (.28,.60),(.42,.60),(.57,.55)],"limb",True)
    groom = "groom" in entry["action"] or "preen" in entry["action"]
    hx = .609 + (-.13 if groom else .08)*p.reach
    hy = .446 + .13*p.head
    d.ellipse(hx,hy,.075,.069,"head")
    d.eye(hx+.025,hy-.014)
    if arch == "bird":
        d.path([(hx+.056,hy-.009),(hx+.136,hy+.017),(hx+.052,hy+.034+.033*p.jaw)],"accent",True)
    elif arch == "bat":
        d.path([(hx-.055,hy-.037),(hx-.07,hy-.146),(hx-.023,hy-.102),(hx-.012,hy-.05)],"head",True)
        d.path([(hx-.008,hy-.05),(hx+.021,hy-.13),(hx+.046,hy-.066)],"head",True)
    if not keys:
        tuck = p.fold if entry["pattern"] in {"takeoff","land"} else (
            1 if entry["pattern"] in {"fly","glide"} else .05)
        step = 0
    for i, role in enumerate(("far","limb")):
        x=.445+i*.070
        swing = step if i else -step
        y=.78-.17*tuck-.40*max(0, -swing)
        d.path([(x,.572),(x-.018-.058*tuck+.40*swing,.645-.065*tuck),
                (x+.021-.045*tuck+swing,y),(x+.062-.036*tuck+swing,y)],role)


def water(d, entry, t):
    arch, p = entry["archetype"], d.pose
    if arch == "fish" and entry["action"] in FISH_KEYS:
        turn_fish(d, entry["action"], t)
        return
    beat = TAU*t
    if entry["pattern"] == "dive" or entry["action"] == "surface_for_breath":
        surface = .43 if arch == "cetacean" else .34
        d.path([(.07, surface), (.93, surface)], "waterline", fixed=True)
    if arch == "radial":
        pulse = p.fold if entry["pattern"] == "pulse" else .25+.20*math.sin(beat)
        d.ellipse(.50,.425,.165+.075*pulse,.112-.049*pulse,"body")
        d.path([(.32,.445),(.39,.491),(.50,.505),(.61,.491),(.68,.445)],"accent")
        for k in range(7):
            x=.37+k*.043
            capture = min(.8, max(0, p.reach) * .7)
            endpoint = x + (.50-x)*capture + .050*math.sin(beat-k-.5)
            d.path([(x,.49),(x+.026*math.sin(beat-k)+.035*p.head,.60),
                    (endpoint,.75-.10*capture)],"far" if k%2 else "limb")
        return
    if arch == "serpentine":
        amplitude = .066*entry.get("style",{}).get("stride",1)
        running = entry["pattern"] in {"crawl","undulate","swim"}
        head_x = .76+.07*p.reach
        path = [(head_x-.036*k,.54+
                 (amplitude*(.52+.023*k)*math.sin(.43*k-beat)
                  if running else .025*math.sin(k*.3)+p.tail*.025))
                for k in range(18)]
        d.path(list(reversed(path)),"tail")
        d.ellipse(head_x,.54+.11*p.head,.077,.037,"head",p.head)
        d.eye(head_x+.034,.527+.11*p.head)
        if p.jaw:
            d.path([(head_x+.036,.552),(head_x+.090,.558+.04*p.jaw)],"accent")
        d.path([(.07,.765),(.93,.765)],"ground",fixed=True)
        return
    if arch == "paddler":
        far_stroke = near_stroke = p.wing
        if entry["pattern"] == "turn":
            inside_left = "left" in entry["action"].split("_")
            sweep = track(t, (0, 0), (.24, .86), (.67, -.82), (1, 0))
            far_stroke, near_stroke = ((.28*sweep, 1.12*sweep) if inside_left
                                       else (1.12*sweep, .28*sweep))
        # The head is at the right. The foreflippers pivot together in a
        # straight stroke, and the smaller hind flippers provide trim.
        d.path([(.58,.437),(.657+.055*far_stroke,.397),
                (.709+.09*far_stroke,.33+.027*far_stroke),
                (.642+.063*far_stroke,.343),(.53,.434)],"far",True)
        d.path([(.369,.434),(.301,.391),(.255+.024*far_stroke,.386),(.322,.465)],"far",True)
        d.ellipse(.49,.47,.195,.12,"body")
        d.path([(.398,.545),(.325,.602),(.267+.026*near_stroke,.623),(.375,.583)],"limb",True)
        d.path([(.61,.519),(.668+.073*near_stroke,.588),
                (.69+.125*near_stroke,.682-.033*near_stroke),
                (.62+.092*near_stroke,.66),(.552,.545)],"limb",True)
        d.ellipse(.682+.065*p.reach,.475+.11*p.head,.080,.057,"head")
        d.eye(.72+.065*p.reach,.46+.11*p.head)
        return
    if arch == "cetacean":
        stroke = p.tail
        if entry["pattern"] == "hop":
            # Finish the surface push before the flukes follow the nose in.
            stroke = track(t, (0, 0), (.2, .85), (.52, -.22), (.77, -.58), (1, 0))
        tail = .105*entry.get("style", {}).get("stride", 1)*stroke
        d.path([(.356,.492),(.263,.486+.52*tail),(.205,.49+tail),
                (.205,.512+tail),(.271,.524+.52*tail),(.357,.555)],"tail",True)
        # Slightly oblique projection of paired horizontal flukes, with
        # the center of the trailing edge notched between the two lobes.
        d.path([(.211,.497+tail),(.194,.472+tail),(.218,.449+tail),
                (.17,.451+tail),(.137,.473+tail),(.154,.491+tail),
                (.128,.491+tail),(.074,.525+tail),(.126,.521+tail),
                (.181,.522+tail)],"tail",True)
        d.path([(.50,.445),(.465,.341),(.543,.403),(.552,.467)],"limb",True)
        d.ellipse(.48,.497,.231,.095,"body",-.02)
        d.ellipse(.678+.064*p.reach,.48+.07*p.head,.111,.063,"head")
        d.path([(.60,.53),(.57+.069*p.wing,.595),(.50+.085*p.wing,.63)],"limb")
        d.eye(.697+.064*p.reach,.463+.07*p.head)
        d.path([(.719+.064*p.reach,.494),(.789+.064*p.reach,.507+.039*p.jaw)],"accent")
    else:
        tail = .1*p.tail
        d.path([(.354,.504),(.245,.49+tail*.56),(.194,.48+tail),(.127,.421+tail),
                (.149,.50+tail),(.104,.563+tail),(.206,.535+tail),(.307,.554)],"tail",True)
        d.path([(.425,.435),(.486,.359),(.553,.44)],"limb",True)
        d.ellipse(.505,.50,.238,.112,"body")
        d.path([(.55,.531),(.51+.082*p.wing,.588),(.46+.12*p.wing,.57)],"limb",True)
        d.eye(.66+.02*p.reach,.465+.05*p.head)
        d.path([(.688,.529),(.747,.528+.04*p.jaw)],"accent")


def frames(entry, count=8):
    """Return ordered paths and pose labels for an original frame study."""
    if count < 2:
        raise ValueError("At least two frames are required")
    result = []
    arch = entry["archetype"]
    for i in range(count):
        t = i/(count if entry["loop"] else count-1)
        d = Drawing(motion(entry,t))
        if arch in AERIAL:
            air(d,entry,t)
        elif arch in AQUATIC or arch == "serpentine":
            water(d,entry,t)
        else:
            ground(d,entry,t)
        # Retain the common framing when exaggerated authored controls push a
        # tip past the available canvas margin.
        for path in d.paths:
            path["points"] = [(max(.015,min(.985,x)),max(.015,min(.985,y))) for x,y in path["points"]]
        result.append({"phase": phase_label(entry,i,count), "paths": d.paths})
    return result
