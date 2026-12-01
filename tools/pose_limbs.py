"""Render each limb part's chain at rest, at every joint's minimum and maximum bend, and stowed.

python3 tools/pose_limbs.py OUT_DIR [PART_ID ...]

One image per limb, four panels left to right: rest, all joints at the low end of
`motion.joints[].bend_deg`, all at the high end, and `motion.states.stowed`. The camera
looks along the first joint's bend axis; the root is the end with the small cube. Use it
to check authored motion data against anatomy.
"""
import sys, math
from pathlib import Path
import bpy
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mathutils import Vector, Matrix
from globberator import catalog, part_info
args = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else sys.argv[1:]
out, only = args[0], set(args[1:])
Path(out).mkdir(parents=True, exist_ok=True)
def pose(part, bends):
    """Joint positions with each inner joint set to its bend (None keeps the rest bend)."""
    ch = part.preset(part.defaults()); segs = [Vector(s) for s in ch["segments"]]
    m = part_info.load(part.id)["motion"]
    for j, b in reversed(list(zip(m["joints"], bends))):
        if b is None: continue
        axis = Vector(j["bend_axis"] or j.get("axis") or (1,0,0))
        R = Matrix.Rotation(math.radians(b - j["rest_bend_deg"]), 3, axis)
        for i in range(j["at"], len(segs)): segs[i] = R @ segs[i]
    pts = [Vector()]
    for s in segs: pts.append(pts[-1] + s)
    return pts, ch["radii"]
def tube(pts, radii, off, mat):
    for p, r in zip(pts, radii):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=r, location=p + off, segments=16, ring_count=8)
        bpy.context.object.data.materials.append(mat)
    for a, b, ra, rb in zip(pts, pts[1:], radii, radii[1:]):
        d = b - a
        bpy.ops.mesh.primitive_cone_add(radius1=ra, radius2=rb, depth=d.length, location=(a+b)/2 + off, vertices=16)
        o = bpy.context.object; o.rotation_mode='QUATERNION'; o.rotation_quaternion = Vector((0,0,1)).rotation_difference(d)
        o.data.materials.append(mat)

    bpy.ops.mesh.primitive_cube_add(size=radii[0]*0.8, location=pts[0]+off)
for part in catalog.PARTS:
    if part.attach != "limb" or (only and part.id not in only): continue
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    m = part_info.load(part.id)["motion"]
    st = m["states"]["stowed"]
    variants = [("rest", [None]*len(m["joints"])), ("min", [j["bend_deg"][0] for j in m["joints"]]),
                ("max", [j["bend_deg"][1] for j in m["joints"]]),
                ("stowed", st["bend"] if isinstance(st, dict) else [None]*len(m["joints"]))]
    j0 = m["joints"][0]; view = Vector(j0["bend_axis"] or j0.get("axis"))

    side = (Vector((0, 1, 0)) if abs(view.y) < .9 else Vector((0, 0, 1))).cross(view)
    side.normalize(); L = sum(Vector(s).length for s in part.preset(part.defaults())["segments"])
    mat = bpy.data.materials.new("clay")
    up = view.cross(side).normalized()
    vertical_limits = []
    horizontal_limits = []
    for i, (name, bends) in enumerate(variants):
        pts, radii = pose(part, bends); tube(pts, radii, side * (i * 1.6 * L), mat)
        for point, radius in zip(pts, radii):
            x = side.dot(point) + i * 1.6 * L
            horizontal_limits.extend((x - radius, x + radius))
            vertical_limits.extend((up.dot(point) - radius, up.dot(point) + radius))
    bottom, top = min(vertical_limits), max(vertical_limits)
    left, right = min(horizontal_limits), max(horizontal_limits)
    cam = bpy.data.cameras.new("c"); cam.type='ORTHO'
    cam.ortho_scale = 1.08 * max(right - left, 3 * (top - bottom))
    co = bpy.data.objects.new("c", cam); sc.collection.objects.link(co); sc.camera = co
    center = side * (.5 * (left + right)) + up * (.5 * (bottom + top))
    co.matrix_world = Matrix((list(side)+[0], list(up)+[0], list(view)+[0], [0,0,0,1])).transposed() @ Matrix.Identity(4)
    co.matrix_world.translation = center + view * 10 * L
    cam.clip_end = 100*L
    sc.render.engine = 'BLENDER_WORKBENCH'; sc.render.resolution_x, sc.render.resolution_y = 1200, 400
    sc.display.shading.light = 'STUDIO'
    sc.render.filepath = f"{out}/{part.id}.png"; bpy.ops.render.render(write_still=True)
