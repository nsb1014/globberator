"""Generate Beagle landmark-fit operations; run with Blender from the runtime root."""
import json
import sys
from pathlib import Path
from mathutils import Vector

sys.path.insert(0, str(Path.cwd()))
from globberator.spine import Spine

out = Path(sys.argv[sys.argv.index("--") + 1])
revision = int(sys.argv[sys.argv.index("--") + 2])
height = 323.7

def photo(x, y, lateral=0):
    # Remove projected fore-to-hind floor slope before constructing a level stance.
    floor = 549 + (x - 236) * 24 / 372
    return Vector((lateral, (floor-y)/height, (309-x)/height))

# Each pair (x,y) is the centre of a transverse ring in the side photograph.
# Width is inferred from the supplementary view; thickness is perpendicular to the axis.
stations = [
    (563,330,.120,.170), (545,330,.189,.209), (507,326,.193,.212),
    (465,328,.165,.210), (411,330,.175,.231), (351,326,.192,.253),
    (304,318,.206,.270), (270,303,.199,.274), (248,272,.171,.210),
    (237,232,.148,.155), (231,196,.130,.134), (228,180,.115,.113),
]
rings = []
for x,y,w,h in stations:
    p = photo(x,y)
    rings.append(dict(y=p.y,z=p.z,w=w,h=h))
sp = Spine(rings)
ops = [dict(op="set_spine",spine=rings)]

def limb(uid, proximal, distal, radii, paw_size):
    # Search the full surface for the centre of the buried proximal joint.
    target = photo(*proximal)
    options = []
    for s in sp.samples:
        for theta in range(-60, 41, 2):
            surf = sp.surface(s["u"],theta)
            joint = surf["p"]-surf["n"]*radii[0]*.5
            options.append(((joint-target).length,s["u"],theta,joint))
    _,u,theta,joint = min(options,key=lambda p:p[0])
    chain = [joint]+[photo(*pt) for pt in distal]
    chain[-1].y = .08 * radii[-1]/.039 * paw_size
    ops.append(dict(op="add_limb",uid=uid,u=u,theta=theta,
        segments=[list(b-a) for a,b in zip(chain,chain[1:])],
        radii=radii, root_blend=.9,tip="paw_digitigrade",
        socket=dict(kind="foot",normal=[0,-1,0],forward=[0,0,1]),
        tip_params=dict(size=paw_size,dewclaw=int(uid=="fore"))))

# The lateral silhouette places the carpal landmark above the compact
# toe pad. The first fit left a long, swollen pastern above a splayed paw.
if revision >= 5:
    elbow = (273,397,.116)
elif revision >= 4:
    elbow = (262,395,.116)
elif revision >= 3:
    elbow = (259,399,.116)
elif revision >= 2:
    elbow = (260,395,.116)
else:
    elbow = (270,395,.138)
carpus = (247,518,.116) if revision >= 3 else (249,510,.116)
limb("fore",(229,317,.140),[elbow,carpus,(245 if revision >= 3 else 247,534,.119)],
     [.124,.065 if revision >= 3 else .067,.039,.036],.75 if revision >= 3 else .80)
limb("hind",(546,321,.138),[(528,405,.146),(619,477,.142),(619,555,.136)],
     [.158,.112,.049,.039],.78)
# The tail is lifted in the photograph. Pivot and tip agree in projection;
# successive segments describe the slight forward crook in its distal third.
root = photo(547,270)
best = min(sp.samples,key=lambda s:(sp.surface(s["u"],90)["p"]-root).length)
surf=sp.surface(best["u"],90)
tail=[surf["p"]-surf["n"]*.027]+[photo(x,y) for x,y in [(558,229),(566,179),(564,133),(556,96),(541,62)]]
ops.append(dict(op="add_limb",uid="stern",u=best["u"],theta=90,mirror=False,motion="tail",
    segments=[list(b-a) for a,b in zip(tail,tail[1:])],radii=[.061,.053,.048,.041,.031,.020],
    tip="",root_blend=.95))
if revision:
    mount = Vector((0,1.232,.275))
    candidates = [(sp.surface(i/1000,t)["p"],i/1000,t) for i in range(850,1001) for t in (-90,90)]
    pos,u,theta=min(candidates,key=lambda v:(v[0]-mount).length)
    print("Head mount",tuple(pos),"target",tuple(mount))
    ops.append(dict(op="add_part",uid="head",part="beagle_head",u=u,theta=theta,mirror=False))
out.write_text(json.dumps(ops,indent=2)+"\n")
