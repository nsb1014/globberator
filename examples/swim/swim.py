"""Bake the Vesper performance study onto the fitted Globberator rig."""
import argparse
import json
import math
from pathlib import Path
import sys
import bpy
from mathutils import Quaternion,Vector
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components
import numpy as np

parser=argparse.ArgumentParser()
parser.add_argument("runtime",type=Path)
parser.add_argument("review",type=Path)
parser.add_argument("output",type=Path)
parser.add_argument("--rigid-trial",action="store_true")
args=parser.parse_args(sys.argv[sys.argv.index("--")+1:])
sys.path.insert(0,str(args.runtime.resolve()))
from globberator import asset_audit,baker,builder,export,review
here=Path(__file__).resolve().parent
recipe=json.loads((here/"recipe.json").read_text())
review.require(recipe,json.loads(args.review.read_text()))
args.output.mkdir(parents=True,exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
result=builder.build(recipe)
arm=result["armature"]
skin=result["skin"]
carrier=skin.vertex_groups[0].name
origin=Vector((0,.0262,1.2))
bpy.context.view_layer.objects.active=arm
arm.select_set(True)
bpy.ops.object.mode_set(mode="EDIT")
bones=arm.data.edit_bones
def joint(name,start,end,parent):
    b=bones.new(name)
    b.head=origin+Vector(start)
    b.tail=origin+Vector(end)
    b.parent=bones[parent]
    return b.name

stations=[.40,.79,1.25,1.68,2.0,2.2]
for sign,side in ((1,'L'),(-1,'R')):
    parent=carrier
    for k,(a,b) in enumerate(zip(stations,stations[1:])):
        parent=joint(f"pectoral.{side}.{k}",(sign*a,0,0),(sign*b,0,0),parent)
tail_stations=[.88,1.26,1.67,2.12,2.54,3.03]
parent=carrier
for k,(a,b) in enumerate(zip(tail_stations,tail_stations[1:])):
    parent=joint(f"whip.{k}",(0,a,0),(0,b,0),parent)
bpy.ops.object.mode_set(mode="OBJECT")
# Partition weights by *centers* of spanwise sections. The inner .31 units
# remain carried by the body. The tips inherit several smaller curvature changes.
def weights(distance,locations,names):
    if distance<=locations[0]: return [(names[0],1.)]
    for i in range(1,len(locations)):
        if distance<=locations[i]:
            t=(distance-locations[i-1])/(locations[i]-locations[i-1])
            t=t*t*(3-2*t)
            return [(names[i-1],1-t),(names[i],t)]
    return [(names[-1],1.)]

for pb in arm.pose.bones:
    if pb.name.startswith(("pectoral.","whip.")):
        skin.vertex_groups.new(name=pb.name)
edges=np.array([e.vertices[:] for e in skin.data.edges])
_,shells=connected_components(coo_matrix((np.ones(len(edges)),edges.T),shape=(len(skin.data.vertices),)*2),directed=False)
tail_shell=shells[max(skin.data.vertices,key=lambda v:v.co.y).index]
for v in skin.data.vertices:
    x,y,z=(skin.matrix_world @ v.co)-origin
    if shells[v.index]==tail_shell:
        locations=[.87,*[(a+b)/2 for a,b in zip(tail_stations,tail_stations[1:])]]
        names=[carrier,*[f"whip.{i}" for i in range(5)]]
        row=weights(y,locations,names)
    elif abs(x)>.31:
        locations=[.31,*[(a+b)/2 for a,b in zip(stations,stations[1:])]]
        side='L' if x>0 else 'R'
        names=[carrier,*[f"pectoral.{side}.{i}" for i in range(5)]]
        # Restrict deformation to the fin. The cranial skin beneath each
        # stock eye shares the head carrier throughout a stroke.
        influence=min(1.,max(0.,(.70+y)/.35))
        location=.31+(abs(x)-.31)*influence
        row=weights(location,locations,names)
    else: continue
    skin.vertex_groups[carrier].remove([v.index])
    for name,w in row:
        if w>0: skin.vertex_groups[name].add([v.index],w,"REPLACE")
# A single matte clay slip varies in value across the upper body.
# Vertex color is embedded in the GLB and renders without external textures.
material=skin.data.materials[0].copy()
material.name="Vesper | graphite slip"
skin.data.materials[0]=material
color=skin.data.color_attributes.new(name="Slip",type="FLOAT_COLOR",domain="POINT")
skin.data.color_attributes.active_color=color
for v in skin.data.vertices:
    x,y,z=(skin.matrix_world @ v.co)-origin
    upper=min(1.,max(0.,(v.normal.z+.50)/1.28))
    upper=upper*upper*(3-2*upper)
    value=.65-.31*upper
    # Quiet pale shoulder chevrons with feathered edges. These are authored
    # clay values on an invented animal, not markings sampled from the footage.
    across=abs(x)
    shoulder=math.exp(-((across-.58)/.43)**4-((y+.22-.62*across)/.115)**2)
    value+=upper*.13*shoulder
    # Pigment lies inside the mouth recess made in pelagic.py. A shallow
    # closed mouth must also be legible from the anterior diagnostic camera.
    if y<-.80 and across<.4:
        centerline=min(1.,max(0.,(y+.995)/.035)) if y<-.96 else 1.
        recess=math.exp(-(z/.016)**2)*max(0.,1-(across/.40)**4)
        value*=1-.78*recess*centerline
    color.data[v.index].color=(value*1.045,value,value*.95,1)
node=material.node_tree.nodes.new("ShaderNodeVertexColor")
node.layer_name=color.name
material.node_tree.links.new(node.outputs["Color"],material.node_tree.nodes["Principled BSDF"].inputs["Base Color"])
# Tint the fitted library components as their cast-clay regions. Separate
# iris and pupil shells are recognized by diameter, so subdivision is safe.
parts=result["parts"]
parts.data.materials[0]=material
c=parts.data.color_attributes.new(name="Slip",type="FLOAT_COLOR",domain="POINT")
parts.data.color_attributes.active_color=c
points=np.array([v.co[:] for v in parts.data.vertices])
edges=np.array([e.vertices[:] for e in parts.data.edges])
count,labels=connected_components(coo_matrix((np.ones(len(edges)),edges.T),shape=(len(points),len(points))),directed=False)
for i in range(count):
    indices=np.flatnonzero(labels==i)
    width,height,depth=np.ptp(points[indices],axis=0)
    if height>.25: value=.37  # cephalic roll
    elif width<.025: value=.028  # pupil
    elif width<.08: value=.105   # iris
    elif width>.137: value=.33   # lid
    else: value=.44              # sclera
    for idx in indices: c.data[int(idx)].color=(value*1.045,value,value*.95,1)
scene=bpy.context.scene
scene.render.fps=30
scene.frame_start=1
scene.frame_end=125
scene.render.fps_base=1.
def rotate(pb,rot):
    basis=pb.bone.matrix_local.to_quaternion()
    pb.rotation_mode="QUATERNION"
    pb.rotation_quaternion=basis.inverted() @ rot @ basis

name="pelagic_cruise"
action=bpy.data.actions.new(name)
arm.animation_data_create().action=action
for f in range(1,126,2):
    phase=math.tau*(f-1)/124
    for side,sign in (('L',1),('R',-1)):
        for i in range(5):
            pb=arm.pose.bones[f"pectoral.{side}.{i}"]
            if args.rigid_trial:
                flex=34*math.sin(phase) if i==0 else 0
                twist=0
            else:
                # Root leads and the distal foil overtakes through each reversal.
                # Broad recovery, slightly shorter power stroke, small feather.
                flex=[21,13,11,10,7][i]*math.sin(phase-.29*i)
                flex += (2.5 if i<2 else 1.3)*math.sin(2*phase-.40*i)
                twist=[2.8,2.6,2.3,1.8,1.3][i]*math.cos(phase-.29*i)
            bend=Quaternion((0,1,0),-sign*math.radians(flex))
            feather=Quaternion((1,0,0),math.radians(twist))
            rotate(pb,bend@feather)
            pb.keyframe_insert("rotation_quaternion",frame=f,group=pb.name)
    for i in range(5):
        pb=arm.pose.bones[f"whip.{i}"]
        pitch=math.radians((.7+.57*i)*math.sin(phase-.40*i-.4))
        yaw=math.radians((1.2+.48*i)*math.cos(phase-.43*i))
        rotate(pb,Quaternion((1,0,0),pitch)@Quaternion((0,0,1),yaw))
        pb.keyframe_insert("rotation_quaternion",frame=f,group=pb.name)
    pb=arm.pose.bones[carrier]
    rotate(pb,Quaternion((1,0,0),math.radians(1.3*math.cos(phase+.2))))
    pb.location=pb.bone.matrix_local.to_quaternion().inverted()@Vector((0,0,-.032*math.cos(phase)))
    pb.keyframe_insert("rotation_quaternion",frame=f,group=pb.name)
    pb.keyframe_insert("location",frame=f,group=pb.name)
# The runtime helper finds the curves in Blender 4's and 5's action layouts.
for fc in baker._action_curves(action, getattr(arm.animation_data, "action_slot", None)):
    for key in fc.keyframe_points: key.interpolation="LINEAR"
track=arm.animation_data.nla_tracks.new()
track.name=name
track.strips.new(name,1,action)
arm.animation_data.action=None
track.mute=False
scene.frame_set(1)
bpy.context.view_layer.update()
(args.output/"bindings.json").write_text(json.dumps(asset_audit.bindings(arm),indent=2))
export.export(result,str(args.output/"Vesper.glb"))
bpy.context.preferences.filepaths.save_version=0
export.export(result,str(args.output/"Vesper.blend"))
