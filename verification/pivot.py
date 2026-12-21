import bpy, pathlib
from mathutils import Vector
arm, = [o for o in bpy.context.scene.objects if o.type=="ARMATURE"]
bpy.context.view_layer.objects.active=arm
arm.select_set(True)
bpy.ops.object.mode_set(mode='EDIT')
b=arm.data.edit_bones['fore_paw_L']
print("pivot before",b.head[:],b.use_connect)
b.use_connect=False
b.translate(Vector((0.005,0,0)))
print("pivot after",b.head[:])
bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.wm.save_as_mainfile(filepath=str(pathlib.Path(__file__).with_name("pivot.blend")))
