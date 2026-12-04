"""Reference-fitted thoracic limb envelope. Coordinates are normalized to withers height."""
from math import cos, pi, sin
import numpy as np
from scipy.interpolate import PchipInterpolator
from mathutils import Vector

def upper_foreleg(builder, leg):
    # Transverse slices through the scapular cap and cranial/caudal brachium.
    # y, front and back edge in the primary photograph, medial and lateral X.
    # Covered borders and transverse breadth are inferred. The standing profile
    # supplies an external envelope, not exact internal origins or insertions.
    outline = [
        (238,292,314,.012,.035), (247,279,316,.028,.073), (260,262,316,.051,.117),
        (279,244,316,.064,.158), (301,227,313,.073,.184),
        (323,216,308,.075,.196), (347,218,305,.070,.208),
        (369,225,301,.067,.201), (387,230,298,.070,.188),
        (397,233,296,.073,.177), (406,236,290,.077,.164),
        (417,237,281,.079,.157), (433,237,278,.080,.155),
    ]
    stations=[]
    for py,front,back,medial,lateral in outline:
        px=(front+back)*.5
        y=(549+(px-236)*24/372-py)/323.7
        center=(309-px)/323.7
        stations.append((y,center,(back-front)/647.4,(lateral+medial)/2,(lateral-medial)/2))
    j=leg["joints"]
    for seg,t,depth,width,offset in [(1,.48,.054,.041,0),(1,.65,.046,.037,0),
             (1,.88,.035,.031,0),(1,.96,.037,.033,.005),(2,0,.040,.035,.011),
             (2,.25,.037,.033,.007),(2,.62,.031,.029,0),(2,1,.032,.029,0)]:
        p=j[seg].lerp(j[seg+1],t)
        stations.append((p.y-builder.shift_y,p.z-offset,depth,abs(p.x),width))
    # Sections are horizontal across the entire near-vertical distal shaft.
    # Rounding only the sidewall preserves the cranial extension and rear elbow.
    st=np.asarray(stations)
    ys=st[:,0]
    sample=np.linspace(ys[0],ys[-1],90)
    rows=PchipInterpolator(-ys,st[:,1:],axis=0)(-sample)
    verts=[]; faces=[];count=48;side=leg["side"]
    for y,(center,depth,xmid,width) in zip(sample,rows):
        for i in range(count):
            a=2*pi*i/count; sagittal=cos(a); lateral=sin(a)
            # The broader caudal belly converges on the olecranon. Its flank
            # rolls into the smaller cranial belly without an engraved sulcus.
            caudal=.012*np.exp(-((y-.58)/.14)**2-((sagittal+.43)/.42)**2)
            shoulder=.008*np.exp(-((y-.76)/.10)**2-((sagittal-.30)/.44)**2)
            x=xmid+width*lateral+(caudal+shoulder)*max(0,lateral)**2
            verts.append(Vector((x*side,y+builder.shift_y,center+depth*sagittal)))
    for k in range(len(sample)-1):
        for i in range(count):
            h=(i+1)%count
            face=(k*count+i,k*count+h,(k+1)*count+h,(k+1)*count+i)
            faces.append(face if side==-1 else face[::-1])
    cap1=tuple(range(count-1,-1,-1));cap2=tuple(range((len(sample)-1)*count,len(sample)*count))
    faces.extend((cap1,cap2) if side==-1 else (cap1[::-1],cap2[::-1]))
    builder.skin_prims.append((verts,faces))

def relax_shoulder(builder, skin):
    """Relax the lateral scapular border into the continuous chest wall."""
    coords=np.array([v.co[:] for v in skin.data.vertices])
    side, height, forward=abs(coords[:,0]), coords[:,2]-builder.shift_y, -coords[:,1]
    medial=np.clip((side-.085)/.06,0,1)
    width=np.exp(-((forward-.136)/.206)**4)
    vertical=np.exp(-((height-.751)/.198)**4)
    builder.smooth_socket_group(skin,medial*width*vertical,31)
