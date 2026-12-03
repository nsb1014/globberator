"""Set editable Blender UI state. Caller retains ownership of saving and exporting."""
from math import cos, radians, sin
import bpy
from mathutils import Vector


def configure(arm, meshes, idle):
    deps = bpy.context.evaluated_depsgraph_get()
    corners = [obj.matrix_world @ Vector(p) for obj in meshes
               for p in obj.evaluated_get(deps).bound_box]
    low = Vector(tuple(min(p[i] for p in corners) for i in range(3)))
    high = Vector(tuple(max(p[i] for p in corners) for i in range(3)))
    extent = max(high-low)
    yaw, elevation = radians(55), radians(13)
    direction = Vector((sin(yaw)*cos(elevation), -cos(yaw)*cos(elevation), sin(elevation)))
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type != "VIEW_3D":
                continue
            space = area.spaces.active
            view = space.region_3d
            view.view_rotation = (-direction).to_track_quat("-Z","Y")
            view.view_location = (low+high)/2
            view.view_distance = 1.75*extent
            view.view_perspective = "ORTHO"
            space.clip_start, space.clip_end = .005*extent, 100*extent
            space.overlay.show_overlays = False
            space.shading.type = "MATERIAL"
            space.shading.studiolight_rotate_z = .55
    arm.animation_data.nla_tracks.active = idle
    for track in arm.animation_data.nla_tracks:
        track.select = track == idle
        for strip in track.strips:
            strip.select = track == idle
