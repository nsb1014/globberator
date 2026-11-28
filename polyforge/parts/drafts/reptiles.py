"""Reptile and amphibian drafts.

Draft parts are hidden from the palette, search and automatic selection. They
remain available by explicit ID for inspection and qualification.
"""
import math

from scipy.interpolate import PchipInterpolator

from .. import Part
from ...kit import BACK, RIGHT, UP, V, lerp, rot, smoothstep
from ..research_locomotion import _closed_rings


# --------------------------------------------------------------------------
# Reptile queue drafts in the standard +Y dorsal, +Z forward part frame
# --------------------------------------------------------------------------

SIZE = {"size": (.65, 1.5, 1.)}


def lamellar_climbing_digit(g, p):
    g.setup(finish="direct")
    # Pad occupies most of the digit, with a narrow recurved claw beyond it.
    size, peel = p["size"], p["release"]
    widths = PchipInterpolator((0., .11, .28, .52, .73, .87, .97, 1.),
                              (.0021, .0025, .0041, .0038, .0031, .0022, .0011, .0005))
    rings = []
    for i in range(85):
        t = i / 84
        z = -.002 + .024 * t
        y = .010 * peel * smoothstep(.38, 1., t)
        x = -.0025 * t**1.7
        envelope = smoothstep(.12, .29, t) * (1. - smoothstep(.84, .98, t))
        ring = []
        for j in range(20):
            a = math.tau * j / 20
            c, d = math.cos(a), math.sin(a)
            lamella = max(0., math.cos(math.tau * (21 * t - .42 * c * c)))**3
            edge = .00070 * envelope * max(0., -d)**2 * lamella
            ring.append(V(x + c * float(widths(t)), y + .0016 * d - edge, z) * size)
        rings.append(ring)
    _closed_rings(g, rings)
    g.loft([V(-.0023, .010 * peel + y, z) * size for y, z in
            ((.0003, .0199), (.0008, .0222), (.0006, .0234), (-.0005, .024), (-.0012, .0241))],
           [size * radius for radius in (.0009, .00073, .00049, .00024, .00006)],
           sides=14, density=2)


def opposed_toe_bundles(g, p):
    size, grip = p["size"], p["grip"]
    g.setup(finish="voxel", voxel=.00062, smooth=.30)
    g.oval(V(0., 0., .003) * size, (.0070 * size, .0038 * size, .0089 * size),
           segs=24, rings=14)
    for side, lengths in ((-1, (.019, .023, .0195)), (1, (.020, .0165))):
        # Fused interdigital tissue spans each bundle. A true cleft stays between them.
        for i, length in enumerate(lengths):
            rank = i - (len(lengths) - 1) / 2
            base = V(side * (.0028 + rank * .0020), -.0008, .0064 + rank * .0027)
            middle = base + V(side * length * (.58 - .25 * grip), -.004 - .004 * grip, length * .43)
            tip = base + V(side * length * (.76 - .52 * grip), -.008 - .009 * grip, length * .68 + rank*.0061)
            g.loft([point * size for point in (base, middle, tip)], [
                (.0041 * size, .0037 * size), (.0037 * size, .0028 * size),
                (.0021 * size, .00185 * size)], sides=18, density=4)
    # Claws are separate regions. They remain readable against the soft fused base.
    g.slot("claws")
    g.setup(slot_finish={"claws": "direct"})
    for side, lengths in ((-1, (.019, .023, .0195)), (1, (.020, .0165))):
        for i, length in enumerate(lengths):
            rank = i - (len(lengths) - 1) / 2
            base = V(side * (.0028 + rank * .0020), -.0008, .0064 + rank * .0027)
            tip = base + V(side * length * (.76 - .52 * grip), -.008 - .009 * grip, length * .68 + rank*.0061)
            g.loft([point * size for point in (tip + V(0,.001,-.002), tip + V(0,-.001,.003),
                                               tip + V(-side * .001,-.004,.005))],
                   [radius * size for radius in (.00142,.00092,.00011)], sides=12, density=3)


def interlocking_caudal_rattle(g, p):
    size, count = p["size"], int(p["count"])
    g.setup(finish="subsurf_low")
    # Per-segment wall loops preserve the open proximal and distal lips.
    # Captive joint play is a separate validation task.
    side_count = 20
    for i in range(count):
        center = -.0081 * i
        taper = 1. - .42 * i / max(count - 1, 1)
        profile = ((-.0048,.72),(-.0039, .99),(-.0015,1.06),(.0016,.98),(.0045,.72),
                   (.0045,.55),(.0014,.77),(-.0014,.84),(-.0041,.57),(-.0048,.56))
        verts = []
        for shift, factor in profile:
            for j in range(side_count):
                a = math.tau * j / side_count
                width = .0092 * taper * factor * (1. -.095 * math.sin(a)**6)
                height = .0056 * taper * factor
                verts.append(V(width * math.cos(a), height * math.sin(a) + .00024 * i**1.25,
                               center + shift) * size)
        faces = []
        for ring in range(len(profile)):
            following = (ring + 1) % len(profile)
            for j in range(side_count):
                k = (j + 1) % side_count
                faces.append((ring * side_count+j, following*side_count+j,
                              following*side_count+k,ring*side_count+k))
        # The profile runs from distal exterior to proximal interior.
        signed = sum(verts[face[0]].dot(verts[face[j]].cross(verts[face[j+1]]))
                     for face in faces for j in (1,2))
        if signed < 0:
            faces = [face[::-1] for face in faces]
        g._add(verts, faces)
        if i == count - 1:
            # Leave the preceding segment sockets hollow and close the visible tip.
            g.oval(V(0, .00024 * i**1.25, center - .0039) * size,
                   (.0068*taper*size, .0043*taper*size, .0019*size), segs=20, rings=9)


def hinged_plastral_lobe(g, p):
    size = p["size"]
    hinge = rot(RIGHT, math.radians(p["opening"]))
    g.setup(finish="subsurf_low")
    profile = ((-.002,.063,.0033),(.001,.065,.0036),(.013,.067,.0046),
                (.035,.067,.0062),(.055,.056,.0055),(.070,.037,.0042),
                (.079,.014,.0029),(.081,.003,.0015))
    widths = PchipInterpolator([p[0] for p in profile], [p[1] for p in profile])
    depths = PchipInterpolator([p[0] for p in profile], [p[2] for p in profile])
    sections = [(z, float(widths(z)), float(depths(z))) for z in
                (-.002,.001,*[.004 + .0025*i for i in range(30)],.079,.081)]
    rings = []
    for z, width, thickness in sections:
        ring = []
        for i in range(28):
            a = math.tau * i / 28
            c,d = math.cos(a),math.sin(a)
            x = width*c
            dome = .006 * (1.-c*c) * smoothstep(.005,.036,z)
            scutes = math.exp(-((z-.028-.14*abs(x))/.0027)**2)
            scutes += .85*math.exp(-((z-.056+.15*abs(x))/.0027)**2)
            seam = .0015 * (math.exp(-(x/.0032)**2)+scutes) * max(0.,-d)
            ring.append(hinge @ (V(x, dome + thickness*d + seam, z)*size))
        rings.append(ring)
    _closed_rings(g, rings)


def flattened_leaf_tail(g, p):
    g.setup(finish="subsurf_low")
    size, width = p["size"], p["width"]
    # Deliberate unequal margin bites on the adult male leaf blade.
    left = ((0.,.0036),(.013,.0046),(.021,.012),(.028,.019),(.038,.023),
            (.046,.025),(.051,.0205),(.056,.023),(.064,.0185),(.072,.016),
            (.077,.0115),(.080,.009),(.093,.0008))
    right = ((0.,.0034),(.013,.0042),(.021,.009),(.029,.017),(.035,.014),
             (.041,.021),(.050,.023),(.058,.021),(.064,.015),(.068,.017),
             (.076,.010),(.084,.005),(.093,.0008))
    perimeter = [V(-w*width,.0018*math.sin(math.pi*z/.093),-z-.010*smoothstep(.002,.022,z))*size for z,w in left]
    perimeter += [V(w*width,.0028*math.sin(math.pi*z/.093),-z-.010*smoothstep(.002,.022,z))*size for z,w in reversed(right)]
    g.leaf(perimeter, UP, .0041 * size, cup=.12)


_PARTS_1 = [
    Part("lamellar_climbing_digit","manipulation","Single broad adhesive digit with transverse lamellae and tip claw.",
         ["reptile","gecko","adhesion","digit"], {**SIZE,"release":(0.,1.,.15)},
         lamellar_climbing_digit,attach="tip",orient="native",host="limb_end"),
    Part("opposed_toe_bundles","manipulation","Five chameleon toes arranged in opposed three- and two-digit bundles.",
         ["reptile","chameleon","branch","grip"], {**SIZE,"grip":(.05,.78,.27)},
         opposed_toe_bundles,attach="tip",orient="native",host="limb_end"),
    Part("interlocking_caudal_rattle","aesthetics","Tapered series of hollow terminal keratin segment walls.",
         ["snake","rattle","tail"], {**SIZE,"count":(3,10,7)},interlocking_caudal_rattle,
         orient="native",symmetry="center",discrete=("count",),hint={"u":.02,"theta":90.}),
    Part("hinged_plastral_lobe","aesthetics","Anterior plastron door with transverse pivot edge and broad thin plate.",
         ["shell","turtle","underside","plastron"], {**SIZE,"opening":(0.,40.,12.)},
         hinged_plastral_lobe,orient="native",symmetry="center",hint={"u":.68,"theta":-90.}),
    Part("flattened_leaf_tail","aesthetics","Thin caudal leaf with irregular margins and a narrow stem.",
         ["tail","gecko","leaf","camouflage"], {**SIZE,"width":(.72,1.24,1.)},
         flattened_leaf_tail,orient="native",symmetry="center",hint={"u":.04,"theta":90.}),
]

_TRAITS_1 = {
    "lamellar_climbing_digit": {"function":"grasp","construction":"deformable"},
    "opposed_toe_bundles": {"function":"grasp","construction":"deformable"},
    "interlocking_caudal_rattle": {"function":"display"},
    "hinged_plastral_lobe": {"function":"protect"},
    "flattened_leaf_tail": {"function":"display","construction":"deformable"},
}


# --------------------------------------------------------------------------
# Isolated substrate, shielding and brood anatomy in the common part frame
# --------------------------------------------------------------------------

SIZE_2 = {"size": (.75, 1.35, 1.)}


def sand_fringe_digit(g, p):
    size, fringe = p["size"], p["fringe"]
    g.setup(finish="subsurf_low")
    g.loft([V(0, 0, z) * size for z in (-.003, .002, .012, .026, .036, .041)],
           [(w*size, h*size) for w,h in ((.002,.0018),(.0024,.0019),(.00215,.0015),
                                         (.0016,.0013),(.00115,.001),(.0003,.0005))],
           sides=16, density=3)
    for sign, n in ((-1, 11), (1, 13)):
        for i in range(n):
            t = i / (n-1)
            z = lerp(.004, .037, t)
            a = lerp(.0019,.00105,t)
            x = sign * a
            width = .0032 * fringe * (.66 + .34 * math.sin(math.pi*t))
            outline = [(x*.68,-.00065,z-.0011),(x*.82,-.00065,z+.00165),
                       (x+sign*width*.67,-.0011,z+.0024),(x+sign*width,-.0013,z+.0031),
                       (x+sign*width*.6,-.00088,z+.0001)]
            g.leaf([V(*point)*size for point in outline], UP, .00054*size, cup=.1)


def hindfoot_excavation_spade(g, p):
    size, curvature = p["size"], p["bevel"]
    g.setup(finish="subsurf_low")
    outline = ((-.006,.001,-.010),(.002,.001,-.010),(.010,.001,-.005),(.012,.001,.004),
               (.010,0,.008),(.004,-.001,.006),(.001,-.002,.001),(-.003,-.003,-.004),
               (-.008,-.005,-.007),(-.011,-.006,-.009))
    g.leaf([V(x, y * curvature, z)*size for x, y, z in outline],
           V(0, -1, 0), .0037*size, cup=.28)


def ventral_traction_scute_row(g, p):
    size, count = p["size"], int(p["count"])
    g.setup(finish="subsurf_low")
    for i in range(count):
        z = (i-(count-1)/2)*.012
        contour = [(-.025,.003,z-.004),(-.021,-.002,z-.0085),(-.010,-.006,z-.0088),
                   (.009,-.006,z-.0082),(.022,-.002,z-.007),(.027,.003,z-.004),
                   (.026,.004,z+.004),(.016,-.003,z+.006),(-.013,-.003,z+.006),
                   (-.025,.003,z+.004)]
        g.leaf([V(*point)*size for point in contour],V(0,-1,0),.0021*size,cup=.08)


def raised_trunk_annuli(g, p):
    size, bend = p["size"], p["bend"]
    g.setup(finish="direct")
    profile = []
    for i in range(13*5+1):
        phase, t = i%5, i/(13*5)
        outer = .0137 * (1. - .18*(t-.5)**2)
        radius = outer * (.91 if phase == 0 else .985 if phase in (1,4) else 1.0)
        profile.append((t,radius))
    profile += [(1.,.0107),(0.,.0107)]
    sides = 28
    verts = []
    for t,radius in profile:
        along = .15*(t-.5)
        center = V(bend*.032*(2*t-1)**2, 0, along)
        axis = V(bend*.128*(2*t-1),0,.150).normalized()
        lateral = V(axis.z,0,-axis.x)
        for j in range(sides):
            angle = math.tau * j / sides
            point = center + lateral * radius * math.cos(angle) + UP * .87 * radius * math.sin(angle)
            verts.append(point * size)
    faces = []
    for i in range(len(profile)):
        m = (i+1)%len(profile)
        for j in range(sides):
            k = (j+1)%sides
            faces.append((i*sides+j, i*sides+k,m*sides+k,m*sides+j))
    signed = sum(verts[f[0]].dot(verts[f[j]].cross(verts[f[j+1]])) for f in faces for j in (1,2))
    if signed < 0:
        faces = [face[::-1] for face in faces]
    g._add(verts,faces)


def dorsal_brood_cell_patch(g, p):
    size = p["size"]
    g.setup(voxel=.00093 * size, smooth=.25)
    g.oval(V(0,0,0),(.039*size,.009*size,.049*size),segs=36,rings=22)
    for row in range(-3,4):
        for column in range(-3,4):
            x = .0092 * (column + (row%2)*.49)
            z = .0114 * row
            ell = (x/.037)**2+(z/.046)**2
            if ell > .79:
                continue
            y = .009 * math.sqrt(max(0.,1.-ell))
            radius = .0039 + .00038 * math.sin(2.3*column+row)
            g.oval(V(x,y+.0009,z)*size,(1.23*radius*size,.0021*size,1.24*radius*size),
                   segs=12,rings=8)
            g.oval(V(x,y+.0038,z)*size,(radius*size,.0058*size,radius*size),
                   segs=16,rings=10,negative=True)


_PARTS_2 = [
    Part("sand_fringe_digit","locomotion","Long toe with two rows of individually pointed sand-fringe scales.",
         ["reptile","toe","sand","fringe"],{**SIZE_2,"fringe":(.55,1.22,1.)},
         sand_fringe_digit,attach="tip",orient="native",host="limb_end"),
    Part("hindfoot_excavation_spade","locomotion","Recurved medial metatarsal spade for backward excavation.",
         ["amphibian","heel","digging","spade"],{**SIZE_2,"bevel":(.62,1.25,1.)},
         hindfoot_excavation_spade,orient="surface",host="limb"),
    Part("ventral_traction_scute_row","locomotion","Overlapping broad belly plates arranged transverse to the trunk.",
         ["snake","traction","belly","scale"],{**SIZE_2,"count":(4,14,8)},
         ventral_traction_scute_row,orient="native",discrete=("count",),hint={"u":.5,"theta":-90.}),
    Part("raised_trunk_annuli","aesthetics","Continuous folded skin sleeve with shallow annular valleys.",
         ["worm lizard","annuli","skin"],{**SIZE_2,"bend":(-1.,1.,.25)},
         raised_trunk_annuli,orient="native",symmetry="center"),
    Part("dorsal_brood_cell_patch","aesthetics","Dorsal integument patch with distinct recessed brood-cell rims.",
         ["toad","skin","brood"],SIZE_2,dorsal_brood_cell_patch,orient="native",symmetry="center"),
]


# --------------------------------------------------------------------------
# Local protective, respiratory and gliding surface parts
# --------------------------------------------------------------------------

def spiny_tail_whorls(g, p):
    size, count = p["size"], int(p["rings"])
    g.setup(finish="direct")
    rings = []
    for i in range(21):
        t = i / 20
        r = lerp(.028,.014,t)
        z = -.16*t
        rings.append([V(r*math.cos(math.tau*j/28),r*.84*math.sin(math.tau*j/28),z)*size
                      for j in range(28)])
    _closed_rings(g,rings)
    for row in range(count):
        t = (row+.5)/count
        z = -.16*t
        base = lerp(.028,.014,t)
        for j in range(11):
            angle = math.tau*j/11
            x, y = math.cos(angle), math.sin(angle)
            radial = V(x,.84*y,0)
            root = radial*base + V(0,0,z)
            spine = (.006 + .005*max(0,y))*(1.-.29*t)
            small = (.0065-.0023*t)
            g.loft([v*size for v in (root-radial*.0024+V(0,0,.005),
                                       root+radial*(spine*.52),root+radial*spine+BACK*.009)],
                   [size*r for r in (small,small*.66,.00028)],sides=12,density=2)


def flank_spike_fringe(g, p):
    size, reach = p["size"], p["reach"]
    g.setup(finish="subsurf_low")
    g.loft([V(0,0,z)*size for z in (-.080,-.050,0,.050,.080)],
           [(a*size,b*size) for a,b in ((.003,.002),(.008,.005),(.011,.006),
                                        (.008,.005),(.003,.002))],sides=16,density=3)
    for side, rise, spread in ((1,.004,.009),(-1,.008,.006)):
        for i in range(12):
            t = (i+.45)/12
            z = -.075+.15*t + side*.0017
            length = reach*spread*(.62+.38*math.sin(math.pi*t))
            root = V(side*.0035,.0018,z)
            g.loft([v*size for v in (root, root+V(side*length*.52,rise*.54,-.002),
                                      root+V(side*length,rise,-.0058))],
                   [r*size for r in (.0041,.0028,.00017)],sides=9,density=2)


def passive_lateral_glide_fringe(g, p):
    size, spread = p["size"], p["spread"]
    g.setup(finish="subsurf_low")
    margin = [
        (-.003,.000,-.047),(.002,.001,-.043),(.010,.003,-.038),
        (.021,.003,-.032),(.026,.002,-.019),(.024,.001,-.009),
        (.023,.001,0.),(.029,.000,.014),(.021,-.002,.026),
        (.012,-.001,.034),(.004,.001,.044),(-.003,.001,.047),
        (-.005,0,.016),(-.005,0,-.017),
    ]
    g.leaf([V(x*spread,y-.012*x/.03*(1.-spread),z)*size for x,y,z in margin],
           UP,.0024*size,cup=.42)


def vascular_flank_filaments(g, p):
    size, length = p["size"], p["reach"]
    g.setup(finish="direct")
    g.oval(V(0,0,0),(.031*size,.007*size,.051*size),segs=26,rings=14)
    for row in range(-3,4):
        for column in range(-4,5):
            x = .0063*(column+.45*(row%2))
            z = .0108*row
            rel = (x/.030)**2+(z/.048)**2
            if rel > .80:
                continue
            root = V(x,.0068*math.sqrt(1.-rel),z)
            reach = length*(.0092+.0041*(.5+.5*math.sin(1.7*column+1.9*row)))
            curl = V(.32*x/.03,.46,-.83)
            g.loft([v*size for v in (root-UP*.002, root+curl*(reach*.52)+UP*.0018,
                                     root+curl*reach+BACK*.0022)],
                   [size*r for r in (.0012,.00080,.00014)],sides=8,density=2)


_PARTS_3 = [
    Part("spiny_tail_whorls","aesthetics","Backward-pointing scale whorls seated around a tapering tail section.",
         ["agama","armor","tail","spines"],{**SIZE,"rings":(4,10,7)},spiny_tail_whorls,
         orient="native",symmetry="center",discrete=("rings",),hint={"u":.04,"theta":90.}),
    Part("flank_spike_fringe","aesthetics","Offset paired rows of lateral flank fringe scales.",
         ["lizard","fringe","spines","armor"],{**SIZE,"reach":(.54,1.28,1.)},flank_spike_fringe,
         orient="surface",symmetry="pair",hint={"u":.50,"theta":0.}),
    Part("passive_lateral_glide_fringe","locomotion","Shallow compliant skin fringe without projecting rib spars.",
         ["gecko","glide","skin membrane"],{**SIZE,"spread":(.28,1.,.88)},passive_lateral_glide_fringe,
         orient="native",symmetry="pair",hint={"u":.48,"theta":0.}),
    Part("vascular_flank_filaments","aesthetics","Tapered outer skin papillae on a curved local flank patch.",
         ["frog","respiration","flank","filaments"],{**SIZE,"reach":(.55,1.3,1.)},vascular_flank_filaments,
         orient="surface",symmetry="pair",hint={"u":.3,"theta":20.}),
]
_TRAITS_3={"passive_lateral_glide_fringe":{"function":"fly","construction":"deformable"},
        "vascular_flank_filaments":{"function":"breathe","construction":"deformable"}}


# --------------------------------------------------------------------------
# Expandable cervical hood in a vertical local neck frame
# --------------------------------------------------------------------------

_HALF_WIDTH = PchipInterpolator((0., .11, .30, .51, .69, .85, 1.),
                                 (.026,.031,.060,.080,.088,.068,.027))


def cervical_rib_hood(g, p):
    g.setup(finish="direct")
    opening, size = p["spread"], p["size"]
    slices, sides = 40, 40
    sections = [(i/slices,False) for i in range(slices+1)]
    sections += [(1.,True),(0.,True)]
    vertices = []
    for t, interior in sections:
        y = -.125 + .29*t
        thickness = .0205 + .006*math.sin(math.pi*t)
        center = .013*(t-.40)**2
        spread = .024 + opening*(float(_HALF_WIDTH(t))-.024)
        for j in range(sides):
            azimuth = math.tau*j/sides
            c,d = math.cos(azimuth),math.sin(azimuth)
            if interior:
                vertices.append(V(.017*c,y,center+.0148*d)*size)
            else:
                depth = thickness*(.56+.44*(1-c*c))
                curve = -.012*opening*math.sin(math.pi*t)*(abs(c)**2)
                ribs = .0011*opening*(abs(c)**2)*math.sin(math.tau*12*t)
                vertices.append(V(spread*c,y,center + depth*d + curve + ribs*d)*size)
    faces = []
    for i in range(len(sections)):
        n = (i+1)%len(sections)
        for j in range(sides):
            k = (j+1)%sides
            faces.append((i*sides+j,n*sides+j,n*sides+k,i*sides+k))
    volume = sum(vertices[f[0]].dot(vertices[f[j]].cross(vertices[f[j+1]]))
                 for f in faces for j in (1,2))
    if volume < 0:
        faces = [face[::-1] for face in faces]
    g._add(vertices,faces)


_PARTS_4 = [
    Part("cervical_rib_hood","aesthetics","One tapered cervical collar with a continuous spread hood.",
         ["snake","hood","rib supported","display"],{"size":(.64,1.5,1.),"spread":(.12,1.,.84)},
         cervical_rib_hood,orient="native",symmetry="center",hint={"u":.84,"theta":90.}),
]
_TRAITS_4={"cervical_rib_hood":{"function":"display","construction":"deformable"}}


PARTS = [
    *_PARTS_1,
    *_PARTS_2,
    *_PARTS_3,
    *_PARTS_4,
]
TRAITS = {
    **_TRAITS_1,
    **_TRAITS_3,
    **_TRAITS_4,
}
