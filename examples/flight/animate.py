"""Author a periodic flight study on the reviewed, static Globberator rig."""
from pathlib import Path
import math
import sys
import bpy
from mathutils import Matrix, Vector

runtime,out,revision=sys.argv[sys.argv.index("--")+1:]
sys.path.insert(0,runtime)
from globberator import baker, export
out=Path(out)
out.mkdir(exist_ok=True,parents=True)
scene=bpy.context.scene
scene.render.fps=30
arm=next(o for o in scene.objects if o.type=="ARMATURE")
meshes = [obj for obj in scene.objects if obj.type == "MESH"]
skin_meshes = [obj for obj in meshes if obj.name.endswith("_skin")]
parts_meshes = [obj for obj in meshes if obj.name.endswith("_parts")]
if len(meshes) != 2 or len(skin_meshes) != 1 or len(parts_meshes) != 1:
    raise ValueError(f"Expected one _skin and one _parts mesh, found {[obj.name for obj in meshes]}")
skin, = skin_meshes
parts, = parts_meshes


def install_flex_controls():
    """Blend the outer thirds of sails and spoon ribbons onto child controls."""
    bpy.context.view_layer.objects.active=arm
    arm.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    for suffix,side in (("",1),("_m",-1)):
        carrier=arm.data.edit_bones["P_sail"+suffix]
        for stem,offset,direction in [
            ("foil",(.98,0,.12),(.85,-.2,.10)),
            ("ribbon",(.80,.91,.04),(.05,.64,.07))]:
            bone=arm.data.edit_bones.new(stem+suffix)
            bone.parent=carrier
            bone.head=carrier.head+Vector((side*offset[0],offset[1],offset[2]))
            bone.tail=bone.head+Vector((side*direction[0],direction[1],direction[2]))
    bpy.ops.object.mode_set(mode="OBJECT")
    for suffix,side in (("",1),("_m",-1)):
        carrier=parts.vertex_groups["P_sail"+suffix]
        pivot=arm.data.bones[carrier.name].head_local
        foil=parts.vertex_groups.new(name="foil"+suffix)
        ribbon=parts.vertex_groups.new(name="ribbon"+suffix)
        for v in parts.data.vertices:
            if not any(g.group==carrier.index for g in v.groups):continue
            delta=parts.matrix_world@v.co-pivot
            if delta.y>.84:
                dest=ribbon
                t=(delta.y-.84)/.54
            else:
                dest=foil
                t=(side*delta.x-.85)/.86
            t=max(0,min(1,t))
            w=t*t*(3-2*t)
            if w>0:
                dest.add([v.index],w,"REPLACE")
                carrier.add([v.index],1-w,"REPLACE")

if revision=="3":
    install_flex_controls()

ad=arm.animation_data_create()
action=bpy.data.actions.new("Samara • wingbeat")
ad.action=action
period=14
scene.frame_start=1
scene.frame_end=period
# In each bone basis apply rotations about calibrated axes in armature space.
def rotate(bone,global_rot,frame):
    basis=bone.bone.matrix_local.to_3x3().normalized()
    bone.rotation_mode="QUATERNION"
    bone.rotation_quaternion=(basis.inverted()@global_rot@basis).to_quaternion()
    bone.keyframe_insert("rotation_quaternion",frame=frame,group=bone.name)

def rot(name,angle):
    return Matrix.Rotation(math.radians(angle),3,name)

for step in range(period+1):
    f=step+1
    phase=math.tau*step/period
    # Smooth asymmetric phase leaves a longer recovery interval.
    timing=phase+.14*math.sin(phase)
    for suffix,side in (("",1),("_m",-1)):
        wing=arm.pose.bones["P_sail"+suffix]
        angle=(12+45*math.cos(timing)) if revision=="1" else (9+37*math.cos(timing))
        sweep=(0 if revision=="1" else 6*math.sin(timing)-3)
        pitch=(0 if revision=="1" else 11*math.sin(timing-.34))
        rotate(wing,rot("Z",side*sweep)@rot("Y",-side*angle)@rot("X",pitch),f)
        if revision=="3":
            # Tip lag reverses sign with stroke velocity. The ribbon sheds the
            # previous stroke more slowly and twists around its length.
            bend=19*math.sin(timing-.22)
            rotate(arm.pose.bones["foil"+suffix],rot("Y",-side*bend)@rot("X",-4*math.sin(timing)),f)
            bend=25*math.sin(timing-.70)
            twist=32*math.sin(timing-.95)
            rotate(arm.pose.bones["ribbon"+suffix],rot("X",bend)@rot("Y",side*twist),f)
        plume=arm.pose.bones["P_plume"+suffix]
        rotate(plume,rot("X",2.9*math.sin(timing-.6))@rot("Z",side*1.4*math.sin(timing)),f)
    root=arm.pose.bones["root"]
    basis=root.bone.matrix_local.to_3x3().normalized()
    root.location=basis.inverted()@Vector((0,0,1.30+.036*math.sin(timing-.28)))
    root.keyframe_insert("location",frame=f,group=root.name)
    rotate(root,rot("X",2.8*math.sin(timing-.5)),f)

# The runtime helper finds the curves in Blender 4's and 5's action layouts.
for curve in baker._action_curves(action, getattr(ad, "action_slot", None)):
    for k in curve.keyframe_points:
        k.interpolation="LINEAR"
action["polyforge_loop"]=True
action["polyforge_length"]=period/30
ad.action=None
track=ad.nla_tracks.new()
track.name="wingbeat"
strip=track.strips.new("wingbeat",1,action)
strip.name="wingbeat"
scene.frame_set(4)
result={"armature":arm,"skin":skin,"parts":parts}
bpy.context.preferences.filepaths.save_version=0
export.export(result,str(out/"samara_moth.glb"))
export.export(result,str(out/"samara_moth.blend"))
