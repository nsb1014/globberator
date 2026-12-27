"""Blender-side helpers for refining and inspecting existing scenes.

For a new creature with Globberator, author base geometry, rig and motion in
the Rust recipe first; use the verified handoff for optional detail work and
clip cleanup. These helpers operate on ordinary Blender objects, including
existing imported assets. Import in a refinement script
(``sys.path.insert(0, CHECKOUT)``, then
``from globberator import toolkit as tk``). Coordinates are Blender's: metres,
+Z up, the creature faces -Y, its left side is +X, the ground is z = 0.

Inspect: look (clay renders of the scene, optionally posed, beside a reference)
Refine:  existing Blender meshes, weights and poses; bake edited clip tracks
Ship:    ship (GLB + .blend with every clip on its own NLA track)

Every function works on ordinary Blender objects, so you can mix it with any
bpy code of your own. ``python3 blender_tools.py look``, ``python3 blender_tools.py ship`` and ``python3 blender_tools.py audit`` run the same
code on a saved .blend or .glb from the shell.
"""
from contextlib import contextmanager, nullcontext
import math
import os
from pathlib import Path

import bpy
import bmesh
from mathutils import Euler, Matrix, Quaternion, Vector

from .pose_probes import play_only

FPS = 30
DEFAULT_VIEWS = ("threequarter", "side", "front", "top")
# yaw: 0 looks at the face (camera on -Y), 90 at the creature's left (+X) side.
VIEWS = {"front": (0, 8), "side": (90, 6), "otherside": (-90, 6), "threequarter": (35, 18),
         "threequarter_left": (-35, 18), "back": (180, 10), "rear_threequarter": (145, 18), "top": (0, 85),
         "low": (35, 3)}


# ---------------------------------------------------------------- shape

def _mesh(name, verts, faces, collection=None):
    me = bpy.data.meshes.new(name)
    me.from_pydata([tuple(v) for v in verts], [], faces)
    me.validate()
    me.update()
    ob = bpy.data.objects.new(name, me)
    (collection or bpy.context.scene.collection).objects.link(ob)
    return ob


def _catmull(points, samples):
    """Catmull-Rom through the points, ``samples`` per span, ends included."""
    pts = [Vector(p) for p in points]
    if len(pts) < 3 or samples <= 1:
        return pts
    ext = [2 * pts[0] - pts[1]] + pts + [2 * pts[-1] - pts[-2]]
    out = []
    for i in range(1, len(ext) - 2):
        p0, p1, p2, p3 = ext[i - 1], ext[i], ext[i + 1], ext[i + 2]
        for k in range(samples):
            t = k / samples
            out.append(0.5 * (2 * p1 + (-p0 + p2) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t * t
                              + (-p0 + 3 * p1 - 3 * p2 + p3) * t ** 3))
    out.append(pts[-1])
    return out


def loft(name, sections, *, sides=32, samples=4, exponent=2.0, cap=True):
    """A closed body through cross-sections along a path.

    ``sections`` is a list of ``(center, width, top, bottom)`` or
    ``(center, width, top, bottom, exponent)``: ``center`` is an (x, y, z)
    point, ``width`` the half-width along X, ``top`` and ``bottom`` the
    heights above and below the center. Sections are interpolated smoothly
    (``samples`` per span). ``exponent`` 2 gives ellipses, larger values boxier
    sections, smaller values diamond-like ones. The path may curve: each ring is
    turned to face along the path. "top" points up (+Z) for a roughly horizontal
    path and forward (-Y) for a vertical one; "width" is across the path. Use it for a torso, neck, head, tail or a
    flattened flipper blade (give it a small ``top``/``bottom``).
    """
    cols = list(zip(*[(tuple(s[0]), s[1], s[2], s[3], s[4] if len(s) > 4 else exponent) for s in sections]))
    centers = _catmull(cols[0], samples)
    sizes = _catmull([(w, t, b) for w, t, b in zip(cols[1], cols[2], cols[3])], samples)
    exps = _catmull([(e, 0, 0) for e in cols[4]], samples)
    verts, faces = [], []
    n = len(centers)
    for i, c in enumerate(centers):
        tangent = (centers[min(i + 1, n - 1)] - centers[max(i - 1, 0)]).normalized()
        ref = Vector((0, 0, 1)) if abs(tangent.z) < 0.9 else Vector((0, -1, 0))
        up = (ref - tangent * ref.dot(tangent)).normalized()
        side = up.cross(tangent).normalized()
        if side.x < 0 and abs(tangent.x) < 0.9:
            side = -side
        w, t, b = (max(1e-4, v) for v in sizes[i])
        e = max(0.3, exps[i][0])
        for k in range(sides):
            a = math.tau * k / sides
            ca, sa = math.cos(a), math.sin(a)
            x = math.copysign(abs(ca) ** (2 / e), ca) * w
            y = math.copysign(abs(sa) ** (2 / e), sa) * (t if sa > 0 else b)
            verts.append(c + side * x + up * y)
    for i in range(n - 1):
        for k in range(sides):
            j = (k + 1) % sides
            faces.append((i * sides + k, i * sides + j, (i + 1) * sides + j, (i + 1) * sides + k))
    if cap:
        for ring, center in ((0, centers[0]), (n - 1, centers[-1])):
            verts.append(center)
            pole = len(verts) - 1
            for k in range(sides):
                j = (k + 1) % sides
                a, b2 = ring * sides + k, ring * sides + j
                faces.append((pole, b2, a) if ring == 0 else (pole, a, b2))
    ob = _mesh(name, verts, faces)
    _fix_normals(ob)
    return ob


def tube(name, points, radii, *, sides=20, samples=4, flatten=1.0):
    """A round (or, with ``flatten`` < 1, flattened) tube through points,.

    ``radii`` has one radius per point. ``flatten`` scales the vertical size of
    each ring (0.3 gives a paddle-like section).
    """
    sections = [(p, r, r * flatten, r * flatten) for p, r in zip(points, radii)]
    return loft(name, sections, sides=sides, samples=samples)


def ellipsoid(name, center, radii, rotation=(0, 0, 0), *, segments=32, rings=16):
    """An ellipsoid with semi-axes ``radii`` (x, y, z), rotated by Euler degrees."""
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=segments, v_segments=rings, radius=1.0)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(ob)
    rot = Euler([math.radians(a) for a in rotation]).to_matrix().to_4x4()
    scale = Matrix.Diagonal((*radii, 1.0))
    me.transform(Matrix.Translation(Vector(center)) @ rot @ scale)
    me.update()
    return ob


def mirror_x(ob, name=None):
    """A copy of ``ob`` mirrored across x = 0 (left to right)."""
    me = ob.data.copy()
    me.transform(Matrix.Scale(-1, 4, (1, 0, 0)))
    me.flip_normals()
    copy = bpy.data.objects.new(name or ob.name + "_R", me)
    bpy.context.scene.collection.objects.link(copy)
    copy.matrix_world = ob.matrix_world.copy()
    return copy


def fuse(objects, name="body", *, voxel=None, smooth=0.5, smooth_iterations=6, keep=False):
    """Fuse overlapping shapes into one closed, evenly tessellated skin.

    The shapes are joined and voxel-remeshed, so every overlap becomes a
    smooth, continuous join (like metaballs but with your exact shapes).
    ``voxel`` defaults to about 1/180 of the overall size; smaller keeps finer
    detail and costs more vertices. ``smooth`` relaxes the voxel steps. The
    inputs are deleted unless ``keep``.
    """
    objects = [o for o in objects if o is not None]
    if not objects:
        raise ValueError("fuse needs at least one object")
    bm = bmesh.new()
    for ob in objects:
        me = ob.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
        me.transform(ob.matrix_world)
        bm.from_mesh(me)
        ob.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh_clear()
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    out = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(out)
    if voxel is None:
        size = max(out.dimensions)
        voxel = size / 180
    r = out.modifiers.new("remesh", "REMESH")
    r.mode = "VOXEL"
    r.voxel_size = voxel
    r.adaptivity = 0
    r.use_smooth_shade = True
    if smooth:
        s = out.modifiers.new("smooth", "SMOOTH")
        s.factor = smooth
        s.iterations = smooth_iterations
    _apply_modifiers(out)
    if not keep:
        for ob in objects:
            bpy.data.objects.remove(ob, do_unlink=True)
    _fix_normals(out)
    for p in out.data.polygons:
        p.use_smooth = True
    return out


def drop_to_ground(objects, ground=0.0):
    """Move objects together so the lowest point rests on z = ``ground``. Returns the shift."""
    lo = min(_world_bounds(o)[0].z for o in objects if o.type == "MESH")
    shift = ground - lo
    for o in objects:
        if o.parent is None:
            o.location.z += shift
    return shift


def clay(objects, color=(0.72, 0.70, 0.67)):
    """Give objects one neutral clay material."""
    mat = bpy.data.materials.get("Clay") or bpy.data.materials.new("Clay")
    mat.diffuse_color = (*color, 1.0)
    mat.roughness = 0.8
    for ob in objects:
        if ob.type == "MESH":
            ob.data.materials.clear()
            ob.data.materials.append(mat)
    return mat


# ---------------------------------------------------------------- rig

def armature(name, bones):
    """Create an armature from ``{bone: (head, tail, parent_or_None)}``.

    Add a fourth item ``False`` to make a bone non-deforming (a control or IK
    target). Bones are created in dict order, so list parents first. Returns the
    armature object, in object mode, with quaternion rotation on every bone.
    """
    arm_data = bpy.data.armatures.new(name)
    arm = bpy.data.objects.new(name, arm_data)
    bpy.context.scene.collection.objects.link(arm)
    _activate(arm)
    bpy.ops.object.mode_set(mode="EDIT")
    for bname, spec in bones.items():
        head, tail, parent = spec[:3]
        eb = arm_data.edit_bones.new(bname)
        eb.head, eb.tail = Vector(head), Vector(tail)
        if parent:
            eb.parent = arm_data.edit_bones[parent]
            eb.use_connect = (eb.parent.tail - eb.head).length < 1e-5
        eb.use_deform = spec[3] if len(spec) > 3 else True
    bpy.ops.object.mode_set(mode="OBJECT")
    for pb in arm.pose.bones:
        pb.rotation_mode = "QUATERNION"
    return arm


def bind(mesh, arm, *, method="heat", smooth=2, max_influences=4, exclude=(), rigid=None, falloff=4.0,
         confine=None):
    """Parent ``mesh`` to ``arm`` with automatic skin weights, then clean them.

    ``method`` "heat" uses Blender's bone-heat weights (best for one fused
    skin); if heat fails on some vertices, they fall back to the nearest bone
    by envelope distance. "envelope" uses distance only. Weights are then
    smoothed along the mesh ``smooth`` times, limited to ``max_influences``
    bones per vertex and normalised. ``exclude`` lists deform bones that must
    not weight this mesh. "distance" weights each vertex by its distance to
    every deform bone segment (sharper with a larger ``falloff``): predictable
    when heat weights let a small feature drag a large one or vice versa.
    ``rigid`` maps a bone to a test ``f(point) -> bool`` on world positions;
    matching vertices get that bone alone, after
    smoothing, with a short blend at the region's edge. ``confine`` maps a
    bone to a radius in metres: that bone keeps weight only on skin within the
    radius of its segment, and the rest goes to its nearest ancestor that is
    not confined. Use it for limb bones that start inside the body (an upper
    arm or thigh buried in the torso), which otherwise drag a large patch of
    chest or flank skin when the limb moves. The weight fades out between the
    radius and 1.6 times it, so no crease forms. Returns a dict with
    per-bone vertex counts and the number of vertices that needed the fallback.
    """
    _activate(arm)
    mesh.select_set(True)
    arm.select_set(True)
    bpy.context.view_layer.objects.active = arm
    for o in list(bpy.context.selected_objects):
        if o not in (mesh, arm):
            o.select_set(False)
    hidden = []
    for b in arm.data.bones:
        if b.name in exclude and b.use_deform:
            b.use_deform = False
            hidden.append(b.name)
    if method == "distance":
        bpy.ops.object.parent_set(type="ARMATURE_NAME")
        _distance_weights(mesh, arm, falloff, exclude)
    else:
        bpy.ops.object.parent_set(type="ARMATURE_AUTO" if method == "heat" else "ARMATURE_ENVELOPE")
    for name in hidden:
        arm.data.bones[name].use_deform = True
    fallback = _fill_unweighted(mesh, arm, exclude)
    if confine:
        _confine(mesh, arm, confine)
    if smooth:
        smooth_weights(mesh, smooth)
    if rigid:
        _rigid_regions(mesh, rigid)
    _limit_normalize(mesh, max_influences)
    counts = {}
    names = {g.index: g.name for g in mesh.vertex_groups}
    for v in mesh.data.vertices:
        if v.groups:
            top = max(v.groups, key=lambda g: g.weight)
            counts[names[top.group]] = counts.get(names[top.group], 0) + 1
    return {"dominant_vertices": counts, "fallback_vertices": fallback}


def bind_rigid(ob, arm, bone):
    """Attach a separate rigid piece to one bone with full weight."""
    mw = ob.matrix_world.copy()
    ob.vertex_groups.clear()
    vg = ob.vertex_groups.new(name=bone)
    vg.add(list(range(len(ob.data.vertices))), 1.0, "REPLACE")
    ob.parent = arm
    ob.matrix_world = mw
    mod = ob.modifiers.new("Armature", "ARMATURE")
    mod.object = arm
    return ob


def smooth_weights(mesh, iterations=2, factor=0.5):
    """Average every vertex's weights with its neighbours ``iterations`` times (vectorised; fine at 100k+ vertices)."""
    import numpy as np
    me = mesh.data
    n = len(me.vertices)
    groups = list(mesh.vertex_groups)
    if not groups or not n:
        return
    W = np.zeros((n, len(groups)))
    col = {g.index: k for k, g in enumerate(groups)}
    for v in me.vertices:
        for g in v.groups:
            if g.group in col:
                W[v.index, col[g.group]] = g.weight
    edges = np.empty(len(me.edges) * 2, dtype=np.int64)
    me.edges.foreach_get("vertices", edges)
    edges = edges.reshape(-1, 2)
    deg = np.bincount(edges.ravel(), minlength=n).astype(float)
    has = deg > 0
    for _ in range(iterations):
        acc = np.zeros_like(W)
        np.add.at(acc, edges[:, 0], W[edges[:, 1]])
        np.add.at(acc, edges[:, 1], W[edges[:, 0]])
        avg = np.where(has[:, None], acc / np.maximum(deg, 1)[:, None], W)
        W = W * (1 - factor) + avg * factor
    for k, g in enumerate(groups):
        g.remove(list(range(n)))
        nz = np.flatnonzero(W[:, k] > 1e-4)
        vals = np.round(W[nz, k], 4)
        for value in np.unique(vals):
            g.add(nz[vals == value].tolist(), float(value), "REPLACE")


# ---------------------------------------------------------------- motion

def ik(arm, tip_bone, chain_length=2, *, pole_bone=None, pole_angle=None, name=None, foot=None):
    """Add an IK constraint ending at ``tip_bone`` with a new non-deforming target bone.

    The target starts at the tip bone's tail and is parented to nothing, so
    keying it in world space plants a foot or flipper while the body moves.
    Returns the target bone name. Move it with ``pose(arm, {target: {"offset": (x, y, z)}})``
    (world-space metres from its rest position) or ``{"at": (x, y, z)}``. ``pole_bone`` (a non-deform bone
    placed in front of a knee or behind an elbow) sets which way the joint
    bends; ``pole_angle`` defaults to the angle that keeps the rest pose
    unchanged. ``foot`` names the bone below the ankle (the foot, paw, hand or
    flipper blade, a child of ``tip_bone``): it then copies the target's
    world rotation, so the sole stays flat on the ground however the leg
    bends, and rotating the target (``{"rot": ...}``) rolls the foot, e.g. to
    peel the heel up before a step. ``clip`` bakes the solved result onto the
    deform bones, so the exported file needs no constraints.
    """
    name = name or tip_bone + "_ik"
    _activate(arm)
    bpy.ops.object.mode_set(mode="EDIT")
    eb = arm.data.edit_bones
    tip = eb[tip_bone]
    t = eb.new(name)
    if foot:
        fb = eb[foot]
        t.head = tip.tail.copy()
        t.tail = tip.tail + (fb.tail - fb.head)
        t.roll = fb.roll
        t.align_roll(fb.z_axis)
    else:
        t.head = tip.tail.copy()
        t.tail = tip.tail + (tip.tail - tip.head).normalized() * (tip.length * 0.5)
    t.use_deform = False
    bpy.ops.object.mode_set(mode="OBJECT")
    if foot:
        cr = arm.pose.bones[foot].constraints.new("COPY_ROTATION")
        cr.target, cr.subtarget = arm, name
        cr.target_space = cr.owner_space = "WORLD"
    pb = arm.pose.bones[tip_bone]
    c = pb.constraints.new("IK")
    c.target = arm
    c.subtarget = name
    c.chain_count = chain_length
    arm.pose.bones[name].rotation_mode = "QUATERNION"
    if pole_bone:
        c.pole_target = arm
        c.pole_subtarget = pole_bone
        c.pole_angle = math.radians(pole_angle) if pole_angle is not None else _rest_pole_angle(arm, pb, c)
    return name


def _rest_pole_angle(arm, pb, c):
    """The pole angle at which the IK chain keeps its rest pose (so binding and rest stay untouched)."""
    chain = [pb]
    while len(chain) < c.chain_count and chain[-1].parent is not None:
        chain.append(chain[-1].parent)
    saved = {p.name: p.matrix_basis.copy() for p in arm.pose.bones}
    for p in arm.pose.bones:
        p.matrix_basis.identity()

    def error(angle):
        c.pole_angle = angle
        bpy.context.view_layer.update()
        return sum(sum(abs(a - b) for ra, rb in zip(p.matrix, p.bone.matrix_local) for a, b in zip(ra, rb))
                   for p in chain)
    best = min((math.radians(a) for a in range(-180, 180, 5)), key=error)
    step = math.radians(5)
    for _ in range(12):
        step /= 2
        best = min((best - step, best, best + step), key=error)
    for p in arm.pose.bones:
        p.matrix_basis = saved[p.name]
    c.pole_angle = best
    bpy.context.view_layer.update()
    return best


def pose(arm, bones):
    """Set a pose: ``{bone: {"rot": ..., "loc": ..., "at": ..., "offset": ...}}``.

    ``rot`` is Euler XYZ degrees (or a Quaternion) in the bone's local space,
    where Y runs along the bone. ``loc`` moves the bone in its own local axes.
    ``at`` puts the bone's head at a world point and ``offset`` moves it by a
    world-space vector from where it currently is (for an IK target, from its
    rest position): use these for IK targets and the pelvis, e.g.
    ``{"fore_lo.L_ik": {"offset": (0, -0.1, 0.05)}}`` lifts that foot 5 cm and
    moves it 10 cm forward. Rotations are applied before positions. Bones not
    listed keep their current pose; call ``clear_pose`` first for a fresh pose.
    """
    for name, spec in bones.items():
        pb = arm.pose.bones[name]
        pb.rotation_mode = "QUATERNION"
        if "rot" in spec:
            r = spec["rot"]
            pb.rotation_quaternion = r if isinstance(r, Quaternion) else Euler([math.radians(a) for a in r]).to_quaternion()
        if "loc" in spec:
            pb.location = Vector(spec["loc"])
        if "at" in spec or "offset" in spec:
            bpy.context.view_layer.update()
            m = pb.matrix.copy()
            if "at" in spec:
                m.translation = arm.matrix_world.inverted() @ Vector(spec["at"])
            else:
                rest = pb.bone.matrix_local.translation if pb.parent is None else m.translation
                m.translation = rest + arm.matrix_world.inverted().to_3x3() @ Vector(spec["offset"])
            pb.matrix = m
    bpy.context.view_layer.update()


def clear_pose(arm):
    for pb in arm.pose.bones:
        pb.matrix_basis.identity()
    bpy.context.view_layer.update()


def step(t, phase=0.0, *, duty=0.7, stride=0.4, lift=0.08, forward=(0, -1, 0)):
    """World offset of a foot target for an in-place looping gait (a treadmill).

    ``t`` is the clip's normalised time and ``phase`` this foot's offset in the
    cycle (0..1, e.g. 0, 0.25, 0.5, 0.75 for a lateral-sequence walk). For the
    ``duty`` fraction of the cycle the foot is on the ground and slides
    backward at constant speed by ``stride`` metres, exactly as if the ground
    moved under a body standing still; then it lifts by up to ``lift`` and
    swings forward, easing in and out. At t = 0 and t = 1 the offset is the
    same, so the loop is seamless, and the stance foot never skids relative
    to the moving ground. Use the result as an IK target offset:
    ``tk.pose(arm, {target: {"offset": tk.step(t, 0.25)}})``. The body's
    implied speed is ``stride / (duty * seconds_per_cycle)`` m/s; use that for
    any root travel a game engine adds.
    """
    f = Vector(forward).normalized()
    u = (t - phase) % 1.0
    if u < duty:                 # stance: front of the stride to the back, linearly
        s = u / duty
        along = 0.5 - s
        up = 0.0
    else:                        # swing: back to front with a lift
        s = (u - duty) / (1 - duty)
        e = s * s * (3 - 2 * s)
        along = -0.5 + e
        up = lift * math.sin(math.pi * s)
    return f * (along * stride) + Vector((0, 0, up))


def clip(arm, name, seconds, frame_pose, *, loop=True, fps=FPS):
    """Bake a clip from a function of normalised time and store it for export.

    ``frame_pose(t, arm)`` is called for t in [0, 1] once per frame, both ends
    included; for a loop, make the pose at t = 1 equal the pose at t = 0 (use
    ``math.sin(t * math.tau)`` and the like) so it wraps seamlessly. It should pose the
    armature, for example with ``clear_pose`` and ``pose``, including any IK
    targets. The solved pose of every deform bone (constraints included) is
    keyed on every frame, so clips never leak into each other and the export
    needs no constraints. Ancestors carry inherited motion into the bake.
    Clips in a scene share its playback rate.
    The clip goes onto its own muted NLA track called ``name``.
    Returns the number of frames.
    """
    from . import baker

    if not math.isfinite(seconds) or seconds <= 0 or not isinstance(fps, int) or fps <= 0:
        raise ValueError("clip needs a positive duration and integer fps")
    if not name or not name.strip():
        raise ValueError("clip needs a nonempty name")
    frames = max(2, int(round(seconds * fps)))
    count = frames + 1   # t = 0 .. 1 inclusive; a looping frame_pose returns to its t = 0 pose at t = 1
    scene = bpy.context.scene
    if scene.render.fps / scene.render.fps_base != fps:
        if any(ob.animation_data and (ob.animation_data.action or ob.animation_data.nla_tracks)
               for ob in scene.objects):
            raise ValueError("clip fps must match the scene playback rate when animation exists")
        scene.render.fps, scene.render.fps_base = fps, 1.0
    solved = {pb for pb in arm.pose.bones if pb.bone.use_deform}
    solved.update(parent for pb in tuple(solved) for parent in pb.parent_recursive)
    poses = []
    for f in range(count):
        frame_pose(f / frames, arm)
        bpy.context.view_layer.update()
        visual = {}
        for pb in solved:
            m = pb.matrix  # armature space, constraints applied
            if pb.parent is not None:
                rest = pb.parent.bone.matrix_local.inverted() @ pb.bone.matrix_local
                basis = rest.inverted() @ pb.parent.matrix.inverted() @ m
            else:
                basis = pb.bone.matrix_local.inverted() @ m
            loc, q, s = basis.decompose()
            visual[pb.name] = (loc, q, s)
        for pb in arm.pose.bones:
            if pb.name not in visual:
                visual[pb.name] = (Vector(), Quaternion(), Vector((1, 1, 1)))
        poses.append(visual)
    saved = {}
    for pb in arm.pose.bones:
        for c in pb.constraints:
            saved[(pb.name, c.name)] = c.mute
            c.mute = True
    try:
        baker.save_clip(arm, name, poses, loop=loop, seconds=frames / fps)
    finally:
        for (b, c), mute in saved.items():
            arm.pose.bones[b].constraints[c].mute = mute
        clear_pose(arm)
    return count


# ---------------------------------------------------------------- look

def look(out_dir, *, views=DEFAULT_VIEWS, clip_name=None, seconds=0.0, reference=None, size=640, frames=0):
    """Render the scene's meshes in clay from named views, optionally posed.

    ``clip_name``/``seconds`` pose the armature at that time of a stored clip.
    ``frames`` > 0 renders that many evenly spaced frames of the clip from the
    first view instead, as a contact sheet. With ``reference`` (an image path),
    a sheet puts the reference beside the renders. Returns the written paths.
    """
    os.makedirs(out_dir, exist_ok=True)
    sc = bpy.context.scene
    arm = next((o for o in sc.objects if o.type == "ARMATURE"), None)
    shapes = {pb.custom_shape for o in sc.objects if o.type == "ARMATURE" for pb in o.pose.bones if pb.custom_shape}
    meshes = [o for o in sc.objects if o.type == "MESH" and not o.name.startswith("TK_")
              and o not in shapes and not o.hide_render and o.visible_get()]
    _setup_render(size)
    floor = _floor()
    if clip_name and arm is None:
        raise ValueError("no armature to pose for " + clip_name)
    muted = _mute_constraints(arm) if arm is not None else None
    paths = []
    tag = (clip_name or "rest")
    if frames and clip_name and arm is not None:
        length = _clip_seconds(arm, clip_name)
        yaw, pitch = _view(views[0])
        lo, hi = _union_bounds_over_clip(meshes, arm, clip_name, length, frames)
        for i in range(frames):
            _pose_clip(arm, clip_name, length * i / frames)
            _frame(sc.camera, lo, hi, yaw, pitch, floor)
            paths.append(_render(os.path.join(out_dir, "%s_%02d.png" % (tag, i))))
    else:
        if arm is not None:
            if clip_name:
                _pose_clip(arm, clip_name, seconds)
            else:
                _rest(arm)
        lo, hi = _union_bounds(meshes)
        for v in views:
            yaw, pitch = _view(v)
            _frame(sc.camera, lo, hi, yaw, pitch, floor)
            label = v if not clip_name else "%s_%.2f_%s" % (tag, seconds, v)
            paths.append(_render(os.path.join(out_dir, "%s.png" % label.replace(",", "_"))))
    if muted is not None:
        _restore_constraints(arm, muted)
    sheet = _sheet(paths, reference, os.path.join(out_dir, "%s_sheet.png" % tag))
    return paths + ([sheet] if sheet else [])


# ---------------------------------------------------------------- ship

def ship(out_dir, name="creature", *, formats=("glb", "blend"), exact=False):
    """Export the scene's armature and the meshes it deforms.

    Every stored clip (NLA track) exports as a named glTF animation; non-deform
    bones are left out of the GLB. Returns {"paths": [...], "clips": [...],
    "warnings": [...]}. Pose constraints (IK) are muted in the saved .blend,
    because the clips already hold the solved pose. Warnings flag meshes not bound to the armature,
    clips that key non-deforming bones (that motion is lost in the GLB),
    and actions that are not on an NLA track.

    exact=True writes each clip's keys at their own times instead of resampling
    on whole frames, and writes custom properties as glTF extras (an action's
    become its clip's extras). Use it for scenes imported from a GLB (for example
    with `python3 blender_tools.py glb import`), whose clips may be keyed between frames. Each clip track must hold
    one unretimed strip whose action has the track's name. Drivers are refused
    because unsampled export does not evaluate them.
    """
    formats = tuple(f.strip().lower() for f in formats)
    if not formats or any(f not in ("glb", "blend") for f in formats) or len(set(formats)) != len(formats):
        raise ValueError("ship writes glb and blend; list each format at most once")
    if not name.strip() or Path(name).name != name or "\\" in name or name in (".", ".."):
        raise ValueError("name must be a nonempty filename stem")
    output_paths = {f: Path(out_dir) / (name + "." + f) for f in formats}
    if bpy.data.filepath and any(p.resolve() == Path(bpy.data.filepath).resolve() for p in output_paths.values()):
        raise ValueError("ship must not overwrite the input scene; choose a different output path")
    sc = bpy.context.scene
    arms = [o for o in sc.objects if o.type == "ARMATURE"]
    if len(arms) != 1:
        raise ValueError("ship expects exactly one armature in the scene, found %d" % len(arms))
    arm = arms[0]
    warnings = []
    shapes = {pb.custom_shape for pb in arm.pose.bones if pb.custom_shape}
    meshes = [o for o in bpy.context.view_layer.objects if o.type == "MESH" and o not in shapes
              and not o.name.startswith("TK_") and not o.hide_render]
    bound = [o for o in meshes if any(m.type == "ARMATURE" and m.object == arm for m in o.modifiers)]
    for o in meshes:
        if o not in bound:
            warnings.append("mesh %s is not deformed by the armature and is left out of the GLB" % o.name)
    ad = arm.animation_data
    if "glb" in formats and not bound:
        raise ValueError("ship found no mesh bound to the armature")
    all_tracks = list(ad.nla_tracks) if ad else []
    tracks = [t for t in all_tracks if any(strip.action for strip in t.strips)]
    for t in all_tracks:
        if t not in tracks:
            warnings.append("track %s has no action and is left out of the GLB" % t.name)
    clips = [t.name for t in tracks]
    track_actions = {s.action for t in tracks for s in t.strips}
    if exact:
        _check_exact_clips(arm, tracks)
    from . import baker
    ancestors = {p.name for b in arm.data.bones if b.use_deform for p in b.parent_recursive}
    nondeform = {b.name for b in arm.data.bones if not b.use_deform and b.name not in ancestors}
    for t in tracks:
        for s in t.strips:
            if s.action is None:
                continue
            moved = set()
            for c in baker.action_curves(s.action, arm):
                if c.data_path.startswith('pose.bones["'):
                    bone = c.data_path.split('"')[1]
                    if exact and bone in nondeform and bone.startswith("FK_"):
                        raise ValueError(f"Clip {t.name} keys {bone}. Run python3 blender_tools.py bake-controls SCENE.blend --out BAKED.blend before exact export.")
                    if bone in nondeform:
                        values = [k.co[1] for k in c.keyframe_points]
                        if values and max(values) - min(values) > 1e-5:
                            moved.add(bone)
            if moved:
                warnings.append("clip %s moves non-deforming bones %s: that motion is not exported"
                                % (t.name, ", ".join(sorted(moved))))
    for a in bpy.data.actions:
        if a not in track_actions and a.users and (ad is None or ad.action != a):
            continue
        if a not in track_actions and ad is not None and ad.action == a:
            warnings.append("action %s is active but not stored as a clip; use toolkit.clip" % a.name)
    layer = bpy.context.view_layer
    original_frame = (sc.frame_current, sc.frame_subframe)
    original_action = ad.action if ad else None
    original_slot = getattr(ad, "action_slot", None)
    original_tracks = [(t, t.mute, t.is_solo) for t in all_tracks]
    original_pose = [(pb, pb.matrix_basis.copy()) for pb in arm.pose.bones]
    original_selection = [o for o in layer.objects if o.select_get()]
    original_active = layer.objects.active
    os.makedirs(out_dir, exist_ok=True)
    muted = _mute_constraints(arm)
    paths = []
    try:
        if ad:
            ad.action = None
        for t in all_tracks:
            t.is_solo = False
            t.mute = True
        for o in layer.objects:
            o.select_set(False)
        for o in [arm] + bound:
            o.select_set(True)
        layer.objects.active = arm
        for fmt in formats:
            path = str(output_paths[fmt])
            if fmt == "glb":
                # Preserve absolute event times in exact exports. Only the
                # sampled builder route removes the leading frame of hold.
                settings = _exact_export(sc, track_actions) if exact else nullcontext({})
                with settings as filter_options:
                    status = bpy.ops.export_scene.gltf(
                        filepath=path, export_format="GLB", use_selection=True, export_yup=True,
                        export_apply=False, export_skins=True, export_def_bones=True,
                        export_animations=bool(tracks),
                        export_animation_mode="ACTIONS" if exact else "NLA_TRACKS",
                        export_force_sampling=not exact, export_anim_slide_to_zero=not exact,
                        export_materials="EXPORT", export_extras=exact,
                        # Preserve named-region point data for the editable handoff.
                        export_attributes=exact,
                        # With it, Blender also replaces the resting normals of a mesh with shape keys.
                        export_morph_normal=False, **filter_options)
            else:
                # The glTF exporter evaluates animation and can leave its last
                # sampled pose behind. Explicitly reset before saving the copy.
                sc.frame_set(sc.frame_start)
                _rest(arm)
                layer.update()
                status = bpy.ops.wm.save_as_mainfile(filepath=path, copy=True)
            if "FINISHED" not in status or not Path(path).is_file():
                raise RuntimeError("Blender did not write " + path)
            paths.append(path)
    finally:
        for t, mute, solo in original_tracks:
            t.mute, t.is_solo = mute, solo
        if ad:
            ad.action = original_action
            if original_slot is not None:
                ad.action_slot = original_slot
        _restore_constraints(arm, muted)
        sc.frame_set(original_frame[0], subframe=original_frame[1])
        for pb, basis in original_pose:
            pb.matrix_basis = basis
        for o in layer.objects:
            o.select_set(o in original_selection)
        layer.objects.active = original_active
        layer.update()
    return {"paths": paths, "clips": clips, "warnings": warnings}


def _check_exact_clips(arm, tracks):
    problems = []
    seen = {}
    for t in tracks:
        strips = [s for s in t.strips if s.action]
        if len(strips) != 1:
            problems.append("track %s holds %d strips with actions; exact export needs one" % (t.name, len(strips)))
            continue
        strip = strips[0]
        action = strip.action
        start, end = action.frame_range
        if (not math.isclose(strip.scale, 1.0, abs_tol=1e-6)
                or not math.isclose(strip.repeat, 1.0, abs_tol=1e-6)
                or strip.use_reverse or strip.use_animated_time
                or not math.isclose(strip.action_frame_start, start, abs_tol=1e-4)
                or not math.isclose(strip.action_frame_end, end, abs_tol=1e-4)):
            problems.append("track %s has a retimed or trimmed strip; exact export uses action keys, "
                            "so bake the strip timing to a new action first" % t.name)
        if action.name != t.name:
            problems.append("track %s plays action %s; exact export names clips by action, so rename one to match"
                            % (t.name, action.name))
        if action in seen:
            problems.append("tracks %s and %s share action %s" % (seen[action], t.name, action.name))
        seen[action] = t.name
    drivers = arm.animation_data.drivers if arm.animation_data else []
    if len(drivers):
        problems.append("the armature has %d drivers; exact export writes keys only, so bake the driven motion first"
                        % len(drivers))
    if problems:
        raise ValueError("; ".join(problems))


@contextmanager
def _exact_export(scene, track_actions):
    # The glTF exporter reads its action filter from the scene. Some versions
    # also serialize the filter itself, including names of discarded actions.
    try:
        from io_scene_gltf2.blender.com.extras import BLACK_LIST
    except ImportError:
        # Blender 4.2 uses the original module name.
        from io_scene_gltf2.blender.com.gltf2_blender_extras import BLACK_LIST
    previous = _filter_actions(track_actions)
    hidden = []
    # Legacy imports put absolute source paths in this scene property.
    record = scene.get("globberator_import")
    try:
        if record is not None:
            del scene["globberator_import"]
        if isinstance(BLACK_LIST, list):
            hidden = [k for k in ("gltf_action_filter", "gltf_action_filter_active") if k not in BLACK_LIST]
            BLACK_LIST.extend(hidden)
        yield {"export_action_filter": True}
    finally:
        for key in hidden:
            BLACK_LIST.remove(key)
        if record is not None:
            scene["globberator_import"] = record
        _restore_action_filter(previous)


def _filter_actions(track_actions):
    """Blender excludes entries with keep=False. Refresh RNA after factory resets."""
    from io_scene_gltf2 import GLTF2_filter_action
    bpy.types.Scene.gltf_action_filter = bpy.props.CollectionProperty(type=GLTF2_filter_action)
    bpy.types.Scene.gltf_action_filter_active = bpy.props.IntProperty()
    items = bpy.data.scenes[0].gltf_action_filter
    before = [(item.action, item.keep) for item in items]
    listed = {item.action: item for item in items}
    for action in bpy.data.actions:
        item = listed.get(action)
        if item is None:
            item = items.add()
            item.action = action
        item.keep = action in track_actions
    return before


def _restore_action_filter(before):
    items = bpy.data.scenes[0].gltf_action_filter
    items.clear()
    for action, keep in before:
        if action is not None:
            item = items.add()
            item.action, item.keep = action, keep


# ---------------------------------------------------------------- helpers

def _mute_constraints(arm, mute=True):
    """Mute (or restore) pose constraints; returns the previous states for restoring."""
    states = {}
    for pb in arm.pose.bones:
        for c in pb.constraints:
            states[(pb.name, c.name)] = c.mute
            c.mute = mute if mute else states[(pb.name, c.name)]
    return states


def _restore_constraints(arm, states):
    for (b, c), mute in states.items():
        arm.pose.bones[b].constraints[c].mute = mute


def _activate(ob):
    if bpy.context.object is not None and bpy.context.object.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    for o in bpy.context.view_layer.objects:
        o.select_set(False)
    ob.select_set(True)
    bpy.context.view_layer.objects.active = ob


def _apply_transform(ob):
    me = ob.data
    me.transform(ob.matrix_world)
    ob.matrix_world = Matrix.Identity(4)


def _apply_modifiers(ob):
    dg = bpy.context.evaluated_depsgraph_get()
    ev = ob.evaluated_get(dg)
    me = bpy.data.meshes.new_from_object(ev)
    old = ob.data
    ob.modifiers.clear()
    ob.data = me
    bpy.data.meshes.remove(old)


def _fix_normals(ob):
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(ob.data)
    bm.free()


def _world_bounds(ob):
    dg = bpy.context.evaluated_depsgraph_get()
    ev = ob.evaluated_get(dg)
    me = ev.to_mesh()
    pts = [ev.matrix_world @ v.co for v in me.vertices]
    ev.to_mesh_clear()
    if not pts:
        return Vector(), Vector()
    return (Vector([min(p[i] for p in pts) for i in range(3)]), Vector([max(p[i] for p in pts) for i in range(3)]))


def _union_bounds(meshes):
    bs = [_world_bounds(o) for o in meshes]
    lo = Vector([min(b[0][i] for b in bs) for i in range(3)])
    hi = Vector([max(b[1][i] for b in bs) for i in range(3)])
    return lo, hi


def _fill_unweighted(mesh, arm, exclude):
    """Give vertices with no weight the nearest deform bone (by segment distance)."""
    me = mesh.data
    empty = [v for v in me.vertices if not any(g.weight > 1e-4 for g in v.groups)]
    if not empty:
        return 0
    mw = mesh.matrix_world
    segments = _segments(arm, exclude)
    if not segments:
        raise ValueError("binding needs at least one eligible deform bone")
    for v in empty:
        p = mw @ v.co
        best, _, _ = min(segments, key=lambda segment: _seg_dist(p, *segment[1:]))
        vg = mesh.vertex_groups.get(best) or mesh.vertex_groups.new(name=best)
        vg.add([v.index], 1.0, "REPLACE")
    return len(empty)


def _segments(arm, exclude=()):
    am = arm.matrix_world
    return [(b.name, am @ b.head_local, am @ b.tail_local) for b in arm.data.bones
            if b.use_deform and b.name not in exclude]


def _seg_dist(p, a, b):
    ab = b - a
    t = max(0.0, min(1.0, (p - a).dot(ab) / max(ab.length_squared, 1e-12)))
    return (a + ab * t - p).length


def _distance_weights(mesh, arm, falloff, exclude):
    segs = _segments(arm, exclude)
    for g in list(mesh.vertex_groups):
        mesh.vertex_groups.remove(g)
    groups = {n: mesh.vertex_groups.new(name=n) for n, _, _ in segs}
    mw = mesh.matrix_world
    for v in mesh.data.vertices:
        p = mw @ v.co
        ds = [(n, _seg_dist(p, a, b)) for n, a, b in segs]
        near = min(d for _, d in ds) + 1e-6
        ws = [(n, (near / (d + 1e-6)) ** falloff) for n, d in ds]
        ws = [(n, w) for n, w in ws if w > 0.02]
        total = sum(w for _, w in ws)
        for n, w in ws:
            groups[n].add([v.index], w / total, "REPLACE")


def _confine(mesh, arm, confine):
    import numpy as np
    bones = arm.data.bones
    mw, am = mesh.matrix_world, arm.matrix_world
    P = np.array([tuple(mw @ v.co) for v in mesh.data.vertices])
    n = len(P)
    for name, radius in confine.items():
        if name not in bones:
            raise ValueError("confine: no bone named %s" % name)
        target = bones[name].parent
        while target is not None and (target.name in confine or not target.use_deform):
            target = target.parent
        if target is None:
            raise ValueError("confine: %s has no unconfined deform ancestor to take its weight" % name)
        src = mesh.vertex_groups.get(name)
        if src is None:
            continue
        a, b = np.array(am @ bones[name].head_local), np.array(am @ bones[name].tail_local)
        ab = b - a
        t = np.clip(((P - a) @ ab) / max(ab @ ab, 1e-12), 0, 1)
        dist = np.linalg.norm(a + t[:, None] * ab - P, axis=1)
        dst = mesh.vertex_groups.get(target.name) or mesh.vertex_groups.new(name=target.name)
        # keep all weight inside the radius, none beyond 1.6x, with a smooth fade between
        x = np.clip((dist - radius) / (0.6 * radius), 0, 1)
        moved = x * x * (3 - 2 * x)
        for i in np.flatnonzero(moved > 0).tolist():
            try:
                w = src.weight(i)
            except RuntimeError:
                continue
            give = w * float(moved[i])
            if give >= w - 1e-6:
                src.remove([i])
            else:
                src.add([i], w - give, "REPLACE")
            dst.add([i], give, "ADD")


def _rigid_regions(mesh, rigid):
    mw = mesh.matrix_world
    me = mesh.data
    nbr = [[] for _ in me.vertices]
    for e in me.edges:
        a, b = e.vertices
        nbr[a].append(b)
        nbr[b].append(a)
    for bone, test in rigid.items():
        inside = {v.index for v in me.vertices if test(mw @ v.co)}
        if not inside:
            continue
        edge = {j for i in inside for j in nbr[i] if j not in inside}
        target = mesh.vertex_groups.get(bone) or mesh.vertex_groups.new(name=bone)
        for g in mesh.vertex_groups:
            if g != target:
                g.remove(list(inside))
        target.add(list(inside), 1.0, "REPLACE")
        for j in edge:   # half-way blend one ring out
            for g in mesh.vertex_groups:
                try:
                    w = g.weight(j)
                except RuntimeError:
                    continue
                g.add([j], w * 0.5, "REPLACE")
            target.add([j], 0.5, "ADD")


def _limit_normalize(mesh, k):
    names = {g.index: g for g in mesh.vertex_groups}
    for v in mesh.data.vertices:
        gs = sorted(((g.group, g.weight) for g in v.groups if g.weight > 1e-4), key=lambda x: -x[1])
        drop, keep = gs[k:], gs[:k]
        for gi, _ in drop:
            names[gi].remove([v.index])
        total = sum(w for _, w in keep)
        if total > 0:
            for gi, w in keep:
                names[gi].add([v.index], w / total, "REPLACE")


def _rest(arm):
    if arm.animation_data:
        arm.animation_data.action = None
        play_only(arm, None)
    clear_pose(arm)


def _clip_action(arm, name):
    ad = arm.animation_data
    if ad is None:
        raise ValueError("the armature has no clips")
    a = bpy.data.actions.get(name)
    if a is None:
        cands = [a for a in bpy.data.actions if a.name == name or a.name.endswith("_" + name) or a.name.startswith(name)]
        if not cands:
            raise ValueError("no clip named %s (have: %s)" % (name, ", ".join(t.name for t in ad.nla_tracks)))
        a = cands[0]
    return a


def _clip_seconds(arm, name):
    track = arm.animation_data.nla_tracks.get(name) if arm.animation_data else None
    if track and track.strips:
        first, last = track.strips[0].frame_start, track.strips[-1].frame_end
    else:
        first, last = _clip_action(arm, name).frame_range
    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base
    return max((last - first) / fps, 1 / fps)


def _pose_clip(arm, name, seconds):
    ad = arm.animation_data
    track = ad.nla_tracks.get(name) if ad else None
    action = None if track and track.strips else _clip_action(arm, name)
    ad.action = action
    play_only(arm, track)
    # Bones this clip leaves alone would otherwise keep the last clip's pose.
    for pb in arm.pose.bones:
        pb.matrix_basis.identity()
    if action is None:
        first = track.strips[0].frame_start
    else:
        if getattr(action, "slots", None) and hasattr(ad, "action_slot") and ad.action_slot is None:
            ad.action_slot = action.slots[0]
        first = action.frame_range[0]
    scene = bpy.context.scene
    frame = first + seconds * scene.render.fps / scene.render.fps_base
    scene.frame_set(math.floor(frame), subframe=frame % 1)
    bpy.context.view_layer.update()


def _union_bounds_over_clip(meshes, arm, name, length, frames):
    lo = Vector((1e9, 1e9, 1e9))
    hi = Vector((-1e9, -1e9, -1e9))
    for i in range(frames):
        _pose_clip(arm, name, length * i / frames)
        a, b = _union_bounds(meshes)
        lo = Vector(map(min, lo, a))
        hi = Vector(map(max, hi, b))
    return lo, hi


def _setup_render(size):
    sc = bpy.context.scene
    sc.render.engine = "BLENDER_WORKBENCH"
    sc.render.resolution_x = size
    sc.render.resolution_y = int(size * 0.75)
    sc.render.resolution_percentage = 100
    sc.render.image_settings.file_format = "PNG"
    sh = sc.display.shading
    sh.light = "STUDIO"
    sh.color_type = "SINGLE"
    sh.single_color = (0.72, 0.70, 0.67)
    sh.show_shadows = True
    sh.shadow_intensity = 0.4
    sh.show_cavity = True
    sh.cavity_type = "WORLD"
    sh.background_type = "VIEWPORT"
    sh.background_color = (0.16, 0.17, 0.19)
    if sc.camera is None:
        cam = bpy.data.objects.new("TK_camera", bpy.data.cameras.new("TK_camera"))
        sc.collection.objects.link(cam)
        sc.camera = cam
    sc.camera.data.lens = 60
    sc.camera.data.clip_end = 1000


def _floor():
    ob = bpy.data.objects.get("TK_floor")
    if ob is None:
        me = bpy.data.meshes.new("TK_floor")
        s = 500
        me.from_pydata([(-s, -s, 0), (s, -s, 0), (s, s, 0), (-s, s, 0)], [], [(0, 1, 2, 3)])
        ob = bpy.data.objects.new("TK_floor", me)
        bpy.context.scene.collection.objects.link(ob)
    return ob


def _view(v):
    if isinstance(v, (tuple, list)):
        return float(v[0]), float(v[1])
    if v in VIEWS:
        return VIEWS[v]
    yaw, pitch = (float(x) for x in v.split(","))
    return yaw, pitch


def _frame(cam, lo, hi, yaw, pitch, floor=None):
    """Aim the camera from yaw/pitch and back it off until the whole box fits the frame."""
    c = (lo + hi) * 0.5
    y, p = math.radians(yaw), math.radians(pitch)
    d = Vector((math.sin(y) * math.cos(p), -math.cos(y) * math.cos(p), math.sin(p)))
    rot = (-d).to_track_quat("-Z", "Y")
    right, up = rot @ Vector((1, 0, 0)), rot @ Vector((0, 1, 0))
    sc = bpy.context.scene
    aspect = sc.render.resolution_y / max(sc.render.resolution_x, 1)
    th = math.tan(cam.data.angle * 0.5)
    tv = th * aspect if aspect <= 1 else th
    th = th if aspect <= 1 else th / aspect
    dist = 1e-3
    for i in range(8):
        corner = Vector((hi.x if i & 1 else lo.x, hi.y if i & 2 else lo.y, hi.z if i & 4 else lo.z)) - c
        z = corner.dot(d)
        dist = max(dist, z + abs(corner.dot(right)) / th, z + abs(corner.dot(up)) / tv)
    cam.location = c + d * dist * 1.08
    cam.rotation_euler = rot.to_euler()
    if floor is not None:
        floor.location = (c.x, c.y, min(0.0, lo.z))
        floor.scale = (max((hi - lo).length * 3, 1.0) / 1000,) * 3


def _render(path):
    bpy.context.scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    return path


def _sheet(paths, reference, out):
    try:
        import numpy as np
    except ImportError:
        return None
    imgs = []
    if reference and os.path.isfile(reference):
        imgs.append(reference)
    imgs += [p for p in paths if os.path.isfile(p)]
    if len(imgs) < 2:
        return None
    loaded = []
    for p in imgs:
        im = bpy.data.images.load(p, check_existing=False)
        w, h = im.size
        if w == 0 or h == 0:
            bpy.data.images.remove(im)
            continue
        px = np.array(im.pixels[:], dtype=np.float32).reshape(h, w, im.channels)
        if im.channels == 3:
            px = np.concatenate([px, np.ones((h, w, 1), np.float32)], axis=2)
        loaded.append(px[:, :, :4])
        bpy.data.images.remove(im)
    H = 360
    cols = []
    for px in loaded:
        h, w = px.shape[:2]
        nw = max(1, int(w * H / h))
        yi = (np.arange(H) * h / H).astype(int)
        xi = (np.arange(nw) * w / nw).astype(int)
        cols.append(px[yi][:, xi])
    per_row = 4
    rows = [cols[i:i + per_row] for i in range(0, len(cols), per_row)]
    W = max(sum(c.shape[1] for c in r) for r in rows)
    canvas = np.ones((H * len(rows), W, 4), np.float32)
    for ri, r in enumerate(rows):
        x = 0
        for c in r:
            # images are stored bottom-up; rows are placed top-down
            y0 = H * (len(rows) - 1 - ri)
            canvas[y0:y0 + H, x:x + c.shape[1]] = c
            x += c.shape[1]
    img = bpy.data.images.new("TK_sheet", W, H * len(rows), alpha=True)
    img.pixels[:] = canvas.ravel()
    img.filepath_raw = out
    img.file_format = "PNG"
    img.save()
    bpy.data.images.remove(img)
    return out
