"""Vesper-specific disc geometry. Recipe coordinates use Y dorsal, Z forward."""
from math import cos, exp, pi, sin, tau
from scipy.interpolate import PchipInterpolator
from . import Part
from ..kit import V
from .research_locomotion import _closed_rings


def build_disc(g, params):
    g.setup(finish="direct")
    g.slot("skin")
    # Dorsal stations from a normalized reading of Fig. 1a, with an
    # invented camber and thickness distribution. Span 4.4, axial length 2.03.
    stations = [
        (0, .95, -1.08, .180), (.16, .97, -.99, .177),
        (.34,.99,-.85,.163), (.44,.91,-.77,.146),
        (.57,.68,-.66,.120), (.76,.53,-.55,.098),
        (1.05,.38,-.43,.071), (1.34,.25,-.32,.049),
        (1.67,.13,-.23,.030), (1.95,.04,-.15,.015),
        (2.12,-.038,-.104,.007), (2.2,-.082,-.089,.002)
    ]
    shape = PchipInterpolator([s[0] for s in stations], [s[1:] for s in stations])
    rings = []
    for i in range(-56, 57):
        x = 2.2 * i / 56
        front, rear, depth = shape(abs(x))
        section = []
        for j in range(32):
            angle = tau*j/32
            fraction = (1+cos(angle))/2
            z = rear + (front-rear)*fraction
            # Smooth shoulder bulge and a wing with a broad leading edge and thin free edge.
            y = depth*sin(angle)*(.54 + .8*fraction)
            y += .036*(abs(x)/2.2)**2 - .035*exp(-((abs(x)-1.2)/.55)**2)
            y += .036*exp(-((abs(x)-.28)/.19)**2-((z-.55)/.46)**2)*max(0,sin(angle))
            # Recess the terminal snout itself into a shallow continuous gape.
            mouth=max(0.,1-(abs(x)/.39)**4)
            gape=exp(-(min(angle,tau-angle)/.155)**2)*mouth
            z-=.073*gape
            z+=.014*mouth*exp(-((min(angle,tau-angle)-.24)/.12)**2)
            # Two spiracular hollows sit behind and medial to the eyes.
            y-=.025*exp(-((abs(x)-.365)/.052)**2-((z-.63)/.105)**2)*max(0,sin(angle))
            section.append(V(x,y,z))
        rings.append(section)
    _closed_rings(g,rings)
    # Slender caudal whip, with a muscular peduncle buried inside the disc.
    g.loft([(0,.004,-.72),(0,.004,-.93),(.008,.014,-1.13),(.018,.018,-1.44),
            (.027,.008,-1.83),(.018,-.028,-2.25),(-.028,-.048,-2.67),(-.095,-.032,-3.03)],
           [(.16,.082),(.115,.072),(.072,.047),(.042,.031),(.027,.021),(.019,.015),(.014,.011),(.003,.003)],sides=16)
    # Small falcate dorsal at the tail base, formed from transverse sections.
    dorsals = []
    for y, x, front, rear in [(.02,.07,-.65,-1.23),(.085,.065,-.74,-1.19),
                             (.14,.040,-.81,-1.13),(.23,.02,-.94,-1.11),(.285,.003,-1.055,-1.078)]:
        dorsals.append([V(x*sin(tau*i/24),y,(rear+front)/2+(front-rear)/2*cos(tau*i/24)) for i in range(24)])
    _closed_rings(g,dorsals)
    # Bilateral ventral branchial apertures indicated by subtly raised rims.
    for s in (-1,1):
        for n in range(5):
            z=.49-n*.123
            points=[]; radii=[]
            for j in range(11):
                t=j/10
                x=.25+.265*t
                front,rear,depth=shape(x)
                f=(z-rear)/(front-rear)
                y=-depth*(1-(2*f-1)**2)**.5*(.54+.8*f)
                points.append((s*x,y+.002,z+.045*sin(pi*t)))
                radii.append(.002+.010*sin(pi*t)**.65)
            g.loft(points,radii,sides=8,density=2)


PARTS = [Part("vesper_pelagic_disc","locomotion","Measured traveling-manta planform with muscular wing roots and a fine caudal whip.",
              ["ray","pelagic","disc"],{},build_disc,attach="core",orient="native",symmetry="center")]
