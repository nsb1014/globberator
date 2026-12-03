"""Refit the library's four-pad canine paw with a dorsal toe and pastern bridge."""
from .kit import V, UP, RIGHT

def fit(g, p):
    # All additions stay above the measured distal sole. Keep the original
    # support pads and contact landmarks for the delivered walk/run probes.
    if not p["dewclaw"]:
        g.loft([V(0,.033,-.007),V(0,.009,.018),V(0,-.011,.053),V(0,-.024,.093),
                V(0,-.036,.131),V(0,-.045,.146)],
               [(.033,.030),(.051,.036),(.073,.038),(.078,.031),(.063,.021),(.033,.012)],
               up=UP,sides=24)
        for i,reach in enumerate((.116,.137,.138,.114)):
            x=(i-1.5)*.048
            g.loft([V(x*.78,-.017,.072),V(x*.94,-.026,reach-.023),V(x,-.041,reach+.027)],
                   [.027,.028,.020],up=RIGHT,sides=16)
        return
    # The broad library palmar oval reads like a spherical heel in profile.
    # Narrow the upper heel and set its rear wall under the pastern. Preserve
    # the bottom of the pad and the loaded toe and contact landmarks.
    for vertex in g.current.prims[0].v:
        top = max(0., min(1., (vertex.y+.080)/.068))
        top = top*top*(3-2*top)
        heel = max(0., min(1., (.105-vertex.z)/.13))
        vertex.x *= 1-.43*top*heel
        if vertex.z < .057:
            vertex.z += (.057-vertex.z)*.27*top
        vertex.y -= .013*top*heel
    # Pull only the dorsal digit shoulders inward; the lower supporting
    # toe surfaces still meet the same level, compacted neutral sole.
    for toe in g.current.prims[1:5]:
        for vertex in toe.v:
            top = max(0., min(1., (vertex.y+.079)/.070))
            vertex.x *= 1-.10*top
            # Share the load between the digital and palmar pads. Lower
            # only the plantar tip of each digit into the existing sole band.
            plantar = max(0., min(1., (-vertex.y-.047)/.025))
            vertex.y -= .006*plantar*plantar*(3-2*plantar)
    # A narrow caudal strip blends the lowered palmar cushion up the back
    # of the pastern. It ends inside the pad above the level sole.
    g.loft([V(0,.039,-.003),V(0,.013,-.006),V(0,-.015,-.004),
            V(0,-.039,.003),V(0,-.057,.021)],
           [(.025,.023),(.038,.025),(.044,.029),(.048,.029),(.037,.024)],
           up=RIGHT,sides=24)
    # Preserve the library's loaded sole across a roll through stance:
    # every fillet vertex stays above the four toes and palmar support.
    for vertex in g.current.prims[-1].v:
        vertex.y = max(vertex.y, -.050)
    g.loft([V(0,.049,-.010),V(0,.022,.004),V(0,.003,.040),V(0,-.009,.084),
            V(0,-.020,.122),V(0,-.037,.155)],
           [(.027,.024),(.043,.033),(.069,.043),(.079,.040),(.070,.029),(.035,.014)],
           up=UP,sides=24)
    for i,reach in enumerate((.116,.137,.138,.114)):
        x=(i-1.5)*.045
        g.loft([V(x*.75,-.010,.069),V(x*.94,-.019,reach-.023),V(x,-.038,reach+.026)],
               [.032,.031,.019],up=RIGHT,sides=16)
