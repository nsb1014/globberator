"""Build-local coupled, veined samara wing with an independent posterior ribbon."""
import math
from .parts import Part
from .kit import V
from .parts.research_locomotion import _closed_rings, _tube

# Axial stations: lateral distance, leading and trailing chord coordinates.
FORE = [(0,.06,-.06),(.12,.13,-.19),(.32,.21,-.34),(.62,.28,-.37),
        (.93,.35,-.34),(1.28,.41,-.24),(1.60,.50,-.11),(1.83,.60,.05),
        (1.97,.65,.30),(2.04,.69,.58),(2.05,.69,.67)]
HIND = [(0,-.06,-.12),(.12,-.07,-.30),(.31,-.16,-.48),(.54,-.23,-.67),
        (.75,-.25,-.83),(.88,-.23,-.89),(1.03,-.18,-.76),(1.20,-.12,-.57),
        (1.37,-.07,-.30),(1.42,-.05,-.12),(1.43,-.05,-.07)]

def surface(rows, x, u):
    for i,(end,front,back) in enumerate(rows[1:],1):
        if x <= end + 1e-6:
            start,f0,b0 = rows[i-1]
            t = (x-start)/(end-start)
            f,b=f0+(front-f0)*t,b0+(back-b0)*t
            z=f*(1-u)+b*u
            h=.10*x + .085*math.sin(math.pi*x/rows[-1][0])*(1-.7*u)
            if rows is HIND:
                h -= .057
            return V(x,h+(f-b)*.055*math.sin(math.pi*u),z)
    raise ValueError(x)

def lobe(g, rows, n):
    rings=[]
    for x,lead,trail in rows:
        ring=[]
        for j in range(16):
            a=math.tau*j/16
            p=surface(rows,x,(1-math.cos(a))*.5)
            p.y += (.011+.021*(lead-trail))*math.sin(a)
            ring.append(p)
        rings.append(ring)
    g.slot("base")
    _closed_rings(g,rings)
    g.slot("detail")
    length=rows[-1][0]
    spot_x,spot_u,radius = (.96,.49,.21) if rows is FORE else (.73,.55,.13)
    for vein in range(n):
        end=length*(.28+.68*vein/(n-1))
        # Stop the relief just outside each ocellar ring, then resume beyond it.
        # March at a fine interval to land cut ends at the oval boundary.
        path=[]
        widths=[]
        for j in range(49):
            t=j/48
            x=.05+(end-.05)*t
            u=(.12+.13*(1-vein/(n-1)))*(1-t)+(.94-.04*t)*t**1.55
            dx=(x-spot_x)/radius
            du=(u-spot_u-.05*dx)/.19
            inside=dx*dx+du*du<1.17
            if inside or j==48:
                if len(path)>1:
                    _tube(g,path,widths,1,sides=7,density=1)
                path,widths=[],[]
                continue
            if j%3 and path and j<47:
                continue
            pt=surface(rows,x,u)
            pt.y+=(.011+.021*(surface(rows,x,0).z-surface(rows,x,1).z))*math.sqrt(1-(1-2*u)**2)
            path.append(pt)
            widths.append(.012*(1-t)+.002)
    # Closed low-relief ocellus, off-centre lenticular core.
    path=[]
    for j in range(33):
        a=math.tau*j/32
        x=spot_x+radius*math.cos(a)
        u=spot_u+.19*math.sin(a)+.05*math.cos(a)
        p=surface(rows,x,u)
        p.y+=.028
        path.append(p)
    _tube(g,path,[.012 for _ in path],1,sides=7,density=1)
    center=surface(rows,spot_x+.025,spot_u-.02)
    center.y+=.028
    g.oval(center,(radius*.38,.018,radius*.24),segs=20,rings=8)
    path=[surface(rows,x,.04) for x,_,_ in rows]
    _tube(g,path,[.019*(1-i/len(path))+.002 for i in range(len(path))],1,sides=8,density=1)

def build(g,p):
    g.setup(finish="subsurf")
    lobe(g,FORE,7)
    lobe(g,HIND,5)
    # Flattened ribbon grows from the broad hindwing, then turns edge-on at its spoon.
    rings=[]
    for x,z,width,rise,twist in [
        (.79,-.65,.105,.025,0),(.82,-.76,.127,.03,0),(.83,-.84,.100,.035,.08),
        (.79,-.96,.068,.04,.14),(.78,-1.12,.039,.064,.24),(.81,-1.28,.032,.095,.4),
        (.87,-1.40,.055,.11,.40),(.96,-1.52,.119,.105,.62),(1.00,-1.65,.127,.07,.88),
        (1.00,-1.72,.080,.04,1.05),(.984,-1.765,.009,.018,1.22)]:
        rings.append([V(x-.19*max(0,min(1,(-z-.84)/.8))+width*math.cos(a)*math.cos(twist),rise+width*math.cos(a)*math.sin(twist)+.012*math.sin(a),z)
                      for a in (math.tau*j/14 for j in range(14))])
    g.slot("base")
    _closed_rings(g,rings)

PART = Part("samara_wing","wing","Paired coupled seed wings with trailing spoons.",
            ["wing","moth"],{},build,orient="native",cap="flap",mirror=True)


def mantle(g,p):
    """Imbricated shoulder scales around a raised, narrow dorsal keel."""
    g.setup(finish="subsurf")
    for side in (-1,1):
        for i in range(5):
            t=i/4
            path=[V(side*(.018+.033*t),.017-.018*t,.15-.056*i),
                  V(side*(.084+.015*t),.029-.014*t,.094-.058*i),
                  V(side*(.122-.015*t),-.018,.023-.057*i),
                  V(side*(.14-.031*t),-.062,-.052-.057*i)]
            _tube(g,path,[(.026,.018),(.053,.026),(.047,.019),(.003,.003)],1,sides=12,density=2)
    _tube(g,[V(0,.005,.20),V(0,.04,.12),V(0,.044,-.05),V(0,-.018,-.23)],
          [(.025,.022),(.059,.034),(.042,.033),(.004,.004)],1,sides=12,density=2)

MANTLE=Part("samara_mantle","detail","Overlapping thoracic scale mantle.",["scale"],{},mantle,orient="native")

def tergite(g,p):
    """Imbricated abdominal saddle, with a shallow V along the trailing margin."""
    g.setup(finish="subsurf")
    rings=[]
    for j in range(17):
        a=-1.37+2.74*j/16
        x=.152*math.sin(a)
        h=.143*(math.cos(a)-1)
        ring=[]
        for k in range(12):
            b=math.tau*k/12
            u=(1-math.cos(b))*.5
            z=.067*(1-2*u)-.025*(1-abs(math.sin(a)))**1.5*u
            ring.append(V(x,h+.012+.017*math.sin(b)-.011*(1-u),z))
        rings.append(ring)
    _closed_rings(g,rings)

TERGITE=Part("samara_tergite","detail","Thin abdominal saddle.",["scale"],{},tergite,orient="native")
