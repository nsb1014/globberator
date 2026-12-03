"""Refit the existing Beagle pinna islands and attach two flexible segments.

The profile photograph is 800 × 589 pixels. Its lateral contour is observable;
the cheek-side curvature, rim thickness and flex stations are inferred.
"""
import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree
from scipy.interpolate import PchipInterpolator


HEIGHT = 323.7
VERSION = "pinna-seat-2"
# Original loft sections in parts/beagle_head.py. Invert that sheet's middle
# surface to retain the signed inner/outer thickness of the finished topology.
SECTIONS = np.array([
    (129,177,205,24), (139,171,214,31), (146,168,219,36),
    (159,170,224,42), (177,165,224,46), (196,153,221,46),
    (212,142,218,46), (230,135,212,46), (244,133,205,45),
    (254,138,197,44), (260,145,181,43), (262,151,165,43), (262.6,154,160,43)
])
PROFILE = PchipInterpolator(SECTIONS[:,0], SECTIONS[:,1:], axis=0)
# Mean separation from the midline. The basal section emerges from beneath
# the coat. Free sections roll away from the cheek and return toward the jaw.
CROWN = PchipInterpolator(
    [129,139,147,157,169,183,202,220,239,255,263],
    [25,32,39,44,46,46,44,41,39,37,36])


def smooth(x):
    x = np.clip(x, 0, 1)
    return x*x*(3-2*x)


def sheet(x, y):
    front, rear, lateral = PROFILE(np.clip(y,129,262.6)).T
    span = rear-front
    t = np.clip((x-front)/span,0,1)
    u = np.clip((y-129)/134,0,1)
    old_fold = (6.4*np.exp(-((t-.20)/.22)**2) - 6*np.exp(-((t-.79)/.16)**2))*np.sin(np.pi*(y-128)/154)
    old_turn = (8*t+9*t*t)*np.minimum(1,span/38)*np.sin(np.pi*np.clip((y-129)/141,0,1))**.55
    old_inset = (7+5*t)*np.maximum(0,(y-168)/95)**1.15
    old_billow = 6*np.sin(np.pi*np.clip((y-151)/112,0,1))**1.6*(1-t)**1.5
    old = lateral + old_fold - old_turn - old_inset + old_billow

    # The leading margin rolls toward the cheek. The posterior half faces
    # slightly forward, giving the hanging blade breadth in a frontal view.
    # The free leaf turns with gravity: its face opens toward the muzzle,
    # then eases back toward the cheek over the last quarter.
    turn = (.09 + .49*smooth((y-153)/59) - .24*smooth((y-223)/36)) * span * (t-.45)
    leading_fold = 5*np.exp(-((t-.21)/.22)**2)
    caudal_fold = -3.1*np.exp(-((t-.82)/.13)**2)
    relief = np.sin(np.pi*u)**.75 * (leading_fold+caudal_fold)
    # The outer fold settles at the cheek below the attachment. Its breadth
    # comes from the trailing blade rather than from a gap behind the leading rim.
    cheek_drape = 3.7*np.exp(-((y-177)/16)**2)*np.exp(-((t-.18)/.47)**2)
    free = smooth((y-157)/33)*smooth((263.4-y)/12)
    crest = .24 + .16*smooth((y-180)/65)
    # A continuous longitudinal fold, fuller toward the lower-middle of the
    # anterior margin. An adjoining hollow and returning caudal rim give the
    # sheet a cupped cross section, with a rolling reflection as it bends.
    leaf = free*(7.6*np.sin(np.pi*t)
                 + 7*np.exp(-((t-crest)/.17)**2)
                 - 4.2*np.exp(-((t-crest-.25)/.18)**2)
                 - 6.0*smooth((t-.74)/.26))
    cheek_clearance = 3.5*np.exp(-((y-178)/12)**2)*np.exp(-((t-.17)/.31)**2)
    target = leaf + cheek_clearance - cheek_drape + CROWN(np.clip(y,129,263)) + turn + relief
    return old, target


def fit_root(arm, skin, parts, ids, points, y, chord, side):
    # The base arises in a shallow arch. Follow the existing fitted cheek
    # surface while the margin is embedded and let the trailing fold emerge
    # later. This avoids a visible cut across the crown of a flat sheet.
    skull_to_arm = arm.matrix_world.inverted() @ skin.matrix_world
    skull_points = [skull_to_arm @ v.co for v in skin.data.vertices]
    skin.data.calc_loop_triangles()
    faces = [f.vertices[:] for f in skin.data.loop_triangles]
    tree = BVHTree.FromPolygons(skull_points, faces, all_triangles=True)
    clay = parts.data.color_attributes.get('Clay slip')
    coat = skin.data.color_attributes.get('Clay slip')
    head = arm.data.bones['P_head'].head_local
    emergence = 142 + 47*(chord-.42)**2 + 7*chord
    for j in np.flatnonzero(y < 182):
        origin = Vector((head.x+side*.65,points[j,1],points[j,2]))
        hit, _, face, _ = tree.ray_cast(origin,Vector((-side,0,0)),1.3)
        if hit is None:
            continue
        phase = y[j]-emergence[j]
        settle = 1-smooth((y[j]-160)/22)
        gap = -3.5 + 7.5*smooth((phase+11)/36)
        points[j,0] = (1-settle)*points[j,0] + settle*(hit.x+side*gap/HEIGHT)
        if clay and coat:
            # Match the root's slip to the nearby coat, then let the ear's
            # original deeper warm clay emerge across the unattached blade.
            shade = (1-smooth((phase-1)/26))*settle
            tone = np.mean([coat.data[v].color[:] for v in faces[face]],axis=0)
            old = np.array(clay.data[ids[j]].color)
            clay.data[ids[j]].color = (1-shade)*old + shade*tone


def install(arm, parts, skin):
    """Install once on the editable fitted Beagle, returning base-to-tip bones."""
    names = {side: tuple('P_head_ear_'+side+s for s in ('','_mid','_tip')) for side in ('L','R')}
    if arm.get('beagle_pinna_version') == VERSION:
        return names
    if any(b in arm.data.bones for chain in names.values() for b in chain[1:]):
        raise ValueError('Unexpected preexisting ear chain on '+arm.name)
    head = arm.data.bones['P_head'].head_local.copy()
    read_matrix = arm.matrix_world.inverted() @ parts.matrix_world
    write_matrix = read_matrix.inverted()
    group_ids = {}
    for label, chain in names.items():
        index = parts.vertex_groups[chain[0]].index
        group_ids[label] = [v.index for v in parts.data.vertices
                            if any(g.group == index and g.weight > .5 for g in v.groups)]
        if not group_ids[label]:
            raise ValueError('No existing pinna vertices on '+label)
    bpy.context.view_layer.objects.active = arm
    arm.select_set(True)
    bpy.ops.object.mode_set(mode='EDIT')
    for side, label in ((1,'L'),(-1,'R')):
        chain = names[label]
        root = arm.data.edit_bones[chain[0]]
        direction = (root.tail-root.head).copy()
        parent = root
        for name, (x, y) in zip(chain[1:], [(193,180),(177,220)]):
            _,w = sheet(np.array([x]),np.array([y]))
            pivot = head + Vector((side*float(w[0])/HEIGHT,(x-220)/HEIGHT,(155-y)/HEIGHT))
            joint = arm.data.edit_bones.new(name)
            joint.head, joint.tail = pivot, pivot+direction
            joint.roll, joint.parent = root.roll, parent
            joint.use_deform = True
            parent = joint
    bpy.ops.object.mode_set(mode='OBJECT')
    seat_ids = []
    for side, label in ((1,'L'),(-1,'R')):
        chain = names[label]
        groups = [parts.vertex_groups[chain[0]]] + [parts.vertex_groups.new(name=n) for n in chain[1:]]
        ids = group_ids[label]
        points = np.array([read_matrix @ parts.data.vertices[i].co for i in ids])
        original = points.copy()
        x = 220 + (points[:,1]-head.y)*HEIGHT
        y = 155 - (points[:,2]-head.z)*HEIGHT
        old, target = sheet(x,y)
        thickness = side*(points[:,0]-head.x)*HEIGHT - old
        front_x, back_x, _ = PROFILE(np.clip(y,129,262.6)).T
        t = np.clip((x-front_x)/(back_x-front_x),0,1)
        trailing = smooth((t-.70)/.24)*smooth((y-176)/17)*smooth((247-y)/18)
        # Thin the buried cap and lengthen the upper fold toward the crown.
        # Keep the photographed lower outline and all free-leaf stations.
        skin_depth = .28 + .35*smooth((y-146)/26) + .52*trailing
        lift = 6*(1-smooth((y-144)/40))
        points[:,2] += lift/HEIGHT
        y -= lift
        points[:,0] = head.x + side*(target + skin_depth*thickness)/HEIGHT
        # A modest indentation in the trailing margin is visible in profile.
        # Feather the correction across the actual leaf instead of carving a line.
        leading, trailing, _ = PROFILE(np.clip(y,129,262.6)).T
        chord = np.clip((x-leading)/(trailing-leading),0,1)
        # Move the mid-surface first, then restore the thin two-sided section.
        shell = side*skin_depth*thickness/HEIGHT
        points[:,0] -= shell
        fit_root(arm, skin, parts, ids, points, y, chord, side)
        # Leave room for the leading fold as it rolls inward at gallop.
        clearance = 4.8*np.exp(-((x-168)/17)**2-((y-173)/12)**2)
        points[:,0] += shell + side*clearance/HEIGHT
        points[:,1] -= (2.5/HEIGHT)*np.exp(-((y-227)/9)**2)*smooth((chord-.55)/.45)
        # A narrow remeshed double edge borders the back of the cartilage
        # seat. Move both faces of that rim through the same local displacement
        # so the cheek fit cannot fold them through one another.
        aft = smooth((x-205)/12)*smooth((y-142)/11)*smooth((194-y)/15)
        region = np.flatnonzero(aft > 0)
        displacement = points[:,0]-original[:,0]
        for j in region:
            kernel = np.exp(-.5*(((x-x[j])/6)**2 + ((y-y[j])/8)**2))
            shift = np.sum(kernel*displacement)/kernel.sum()
            points[j,0] += aft[j]*(shift-displacement[j])
        # The fitted source is a remeshed sheet. Relax only its own edges to
        # remove the small sawtooth at the exposed rim, retaining its closed topology.
        local = {vertex:i for i,vertex in enumerate(ids)}
        edges = [(local[edge.vertices[0]],local[edge.vertices[1]]) for edge in parts.data.edges
                 if edge.vertices[0] in local and edge.vertices[1] in local]
        edge_a, edge_b = np.asarray(edges).T
        neighbours = np.r_[edge_a,edge_b]
        samples = np.r_[edge_b,edge_a]
        counts = np.bincount(neighbours,minlength=len(ids))
        for amount in (.48,.44,.40,.36,.34):
            average = np.column_stack([np.bincount(neighbours,points[samples,k])/counts for k in range(3)])
            points += amount*(average-points)
        # Pinned coat at the top; motion farther down is carried by broadly
        # overlapping longitudinal regions. No seam or duplicate shell.
        # Evaluate weights at final rest vertices. Smoothing can move adjacent
        # samples by different amounts on opposite faces of a thin margin.
        y = 155 - (points[:,2]-head.z)*HEIGHT
        x = 220 + (points[:,1]-head.y)*HEIGHT
        lengthwise = y - .24*(x-184)
        scalp = 1-smooth((y-139)/38)
        mid = smooth((lengthwise-149)/69)
        tip = smooth((lengthwise-178)/81)
        group_weights = np.column_stack(((1-scalp)*(1-mid), (1-scalp)*mid*(1-tip), (1-scalp)*mid*tip))
        head_group = parts.vertex_groups.get('P_head') or parts.vertex_groups.new(name='P_head')
        groups[0].remove(ids)
        for j, index in enumerate(ids):
            if y[j] < 182:
                seat_ids.append(index)
            parts.data.vertices[index].co = write_matrix @ Vector(points[j])
            if scalp[j] > 0:
                head_group.add([index],float(scalp[j]),'REPLACE')
            for g, weight in zip(groups, group_weights[j]):
                if weight > 0:
                    g.add([index],float(weight),'REPLACE')
    parts.data.update()
    blend_seat_normals(arm, parts, skin, seat_ids)
    arm['beagle_pinna_version'] = VERSION
    return names

def blend_seat_normals(arm, parts, skin, seat_ids):
    """Carry the nearest scalp tangent through the exposed upper fold."""
    mesh = parts.data
    mesh.update()
    skin.data.calc_loop_triangles()
    triangles = [tuple(f.vertices) for f in skin.data.loop_triangles]
    tree = BVHTree.FromPolygons([v.co for v in skin.data.vertices], triangles, all_triangles=True)
    to_skin = skin.matrix_world.inverted() @ parts.matrix_world
    to_parts_normal = to_skin.to_3x3().transposed()
    head = arm.data.bones['P_head'].head_local
    to_arm = arm.matrix_world.inverted() @ parts.matrix_world
    normals = {}
    for index in seat_ids:
        vertex = mesh.vertices[index]
        point = to_skin @ vertex.co
        hit, _, face, distance = tree.find_nearest(point)
        if hit is None:
            continue
        a,b,c = [skin.data.vertices[i] for i in triangles[face]]
        # Barycentric interpolation of the coat's smooth vertex normals.
        u,v,w = b.co-a.co,c.co-a.co,hit-a.co
        uu,uv,vv = u.dot(u),u.dot(v),v.dot(v)
        det = uu*vv-uv*uv
        if det <= 1e-16:
            continue
        t = (vv*w.dot(u)-uv*w.dot(v))/det
        r = (uu*w.dot(v)-uv*w.dot(u))/det
        coat = (to_parts_normal @ ((1-t-r)*a.normal+t*b.normal+r*c.normal)).normalized()
        height = 155-((to_arm @ vertex.co).z-head.z)*HEIGHT
        mix = (1-smooth(distance*HEIGHT/7))*(1-smooth((height-157)/24))
        if mix > 0:
            normals[index] = vertex.normal.lerp(coat,float(mix)).normalized()
    # Zero vectors request Blender's original auto normals on untouched corners.
    mesh.normals_split_custom_set([normals.get(loop.vertex_index,(0,0,0)) for loop in mesh.loops])
