"""Build-local fitted skin for the standing beagle.

Paired sagittal endpoints follow the primary profile. Transverse breadth is
estimated. The recipe carries pivots and library feet; this subclass only
changes their enclosing clay surface.
"""
from math import cos, pi, sin
import numpy as np
from scipy.interpolate import PchipInterpolator
from mathutils import Vector
from .builder import Builder
from . import kit

def photo(px, py):
    return (549 + (px - 236)*24/372 - py)/323.7, (309-px)/323.7

# Dorsal point, ventral point, transverse half-breadth. The ring planes turn
# through the neck; their endpoints progress monotonically on both contours.
OUTLINE = [
    ((587,329),(586,349),.052), ((571,283),(567,376),.144),
    ((545,264),(540,395),.180), ((502,260),(498,397),.165),
    ((468,260),(466,390),.160), ((420,256),(419,394),.164),
    ((364,248),(365,407),.190), ((318,234),(300,407),.201),
    ((294,222),(257,410),.193), ((277,205),(226,381),.179),
    ((264,183),(204,338),.163), ((250,165),(199,299),.155),
    ((240,151),(190,254),.151), ((230,141),(187,215),.135),
    ((219,135),(188,183),.108), ((216,140),(196,167),.076),
]
class BeagleBuilder(Builder):
    def body_prim(self):
        rows = [[*photo(*a),*photo(*b),width] for a,b,width in OUTLINE]
        samples = PchipInterpolator(range(len(rows)),rows)(np.linspace(0,len(rows)-1,82))
        verts, faces = [], []
        count = 48
        for station,(hi_y,hi_z,lo_y,lo_z,width) in enumerate(samples):
            for i in range(count):
                angle = 2*pi*i/count
                f = (1 + sin(angle))*.5
                # Ribcage widest just above mid-depth, ending in a narrow keel.
                # The Beagle has a broad forechest between the legs. Flatten its
                # lower cross-section before it rounds into the sternum.
                cross = cos(angle)
                exponent = 1-.43*np.exp(-((station/81*15-8.5)/3.8)**4)*max(0,-sin(angle))
                x = width*np.sign(cross)*abs(cross)**exponent*(.99+.05*sin(angle))
                height,forward=lo_y+(hi_y-lo_y)*f,lo_z+(hi_z-lo_z)*f
                # Broad, shallow scapular plane in the rib surface itself,
                # following the withers down and forward to the shoulder.
                scapular_axis = .175-.76*(height-.73)
                cap = np.exp(-((forward-scapular_axis)/.102)**2-((height-.76)/.148)**4)
                x += np.sign(x)*.029*cap*abs(cross)**3
                verts.append(Vector((x,self.shift_y+height,forward)))
        for j in range(len(samples)-1):
            for i in range(count):
                k = (i+1)%count
                faces.append((j*count+i,j*count+k,(j+1)*count+k,(j+1)*count+i))
        faces.append(tuple(range(count-1,-1,-1)))
        faces.append(tuple(range((len(samples)-1)*count,len(samples)*count)))
        self.skin_prims.append((verts,faces))

    def limb_prim(self, leg):
        # Longitudinal muscle profiles use the stock leg pivots. Profiles taper
        # smoothly into the metacarpus and metatarsus rather than swelling there.
        if leg["uid"] == "fore":
            from .fore_shape import upper_foreleg
            upper_foreleg(self, leg)
            return
        if leg["uid"] == "hind":
            from .hind_shape import hind_limb
            pc = hind_limb(leg)
        else:
            joints = leg["joints"]
            pc = kit.Piece()
            points = [joints[0]-Vector((0,.055,0)), *joints, joints[-1]+Vector((0,.014,.006))]
            pc.loft(points,[.060,.060,.052,.047,.041,.030,.014,.003],sides=24,density=5,up=kit.RIGHT)
        self.skin_prims.append(pc.cage())

    def fuse(self, col):
        from .nape import relax_nape
        skin = super().fuse(col)
        relax_nape(self, skin)
        from .fore_shape import relax_shoulder
        relax_shoulder(self, skin)
        return skin

    def projected_weights(self, positions):
        from .weights import field
        return field(self, positions)

    def place_region(self, part, piece, slot, vertices, faces, bone):
        from .parts import beagle_head
        beagle_head.mark_facial_material(self, part, slot, faces)
        super().place_region(part, piece, slot, vertices, faces, bone)

    def details_object(self, col, name):
        from .parts import beagle_head
        ob = super().details_object(col,name)
        beagle_head.apply_facial_materials(self,ob)
        return ob

    def clay_pattern(self, obj):
        """Low-contrast neutral slip: saddle, white stockings, muzzle and tail flag."""
        from . import finish
        p = np.array([v.co[:] for v in obj.data.vertices])
        x = 309 + 323.7*p[:,1]
        y = 549+(x-236)*24/372 - 323.7*(p[:,2]-self.shift_y)
        def edge(d, feather):
            return .5+.5*np.tanh(d/feather)
        def window(a,low,high,feather):
            return edge(a-low,feather)*edge(high-a,feather)
        tone = np.full(len(p),.40)
        saddle_lo = 385-82*((x-397)/105)**2 + 3*np.sin(x/19)
        saddle = window(x,311,485,8)*edge(saddle_lo-y,9)
        tone -= .265*saddle
        # Neck break, white feet, nose blaze and a small tip to the upright stern.
        collar = window(x+.42*(y-200),211,273,6)*window(y,151,226,8)
        fore_sock = edge(y-410-5*np.sin(x/24),5)*window(x,155,320,15)
        hind_sock = edge(y-470-.4*(x-602),5)*edge(x-495,10)
        flag = edge(x-511,12)*edge(124-y,8)
        blaze = edge(147-x+23*np.exp(-(p[:,0]/.034)**2),4)*edge(200-y,4)
        pale = np.maximum.reduce([collar,fore_sock,hind_sock,flag,blaze])
        tone += (.68-tone)*pale
        ear_groups = {g.index for g in obj.vertex_groups if "_head_ear_" in g.name}
        if ear_groups:
            ear = np.array([any(g.group in ear_groups and g.weight > .5 for g in v.groups)
                            for v in obj.data.vertices])
            tone[ear] = .30 + .035*np.clip((y[ear]-165)/100,0,1)
        colors = np.column_stack([tone,tone,tone,np.ones(len(p))]).astype(np.float32)
        attr = obj.data.color_attributes.new(name="Clay slip",type="FLOAT_COLOR",domain="POINT")
        attr.data.foreach_set("color",colors.ravel())
        material = finish.clay_material().copy()
        material.name = "Beagle | grey clay slip"
        nodes=material.node_tree.nodes
        layer=nodes.new("ShaderNodeVertexColor")
        layer.layer_name=attr.name
        material.node_tree.links.new(layer.outputs["Color"],nodes["Principled BSDF"].inputs["Base Color"])
        obj.data.materials[0]=material

    def assemble(self, collection):
        result = super().assemble(collection)
        for key in ("skin","parts"):
            if result[key] is not None:
                self.clay_pattern(result[key])
        return result
