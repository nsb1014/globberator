"""Ground height from a terrain mesh, for walking over uneven ground.

Heights are sampled by casting straight down onto the mesh. Coordinates follow the
recipe frame (+Y up, +Z forward, creature origin at the start of the walk): a
terrain mesh made in Blender (Z up) is used as authored, so its point (x, y, z)
lies under recipe (x, -y) and its height is z.
"""
import os

import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

IMPORTERS = {
    ".obj": lambda path: bpy.ops.wm.obj_import(filepath=path),
    ".ply": lambda path: bpy.ops.wm.ply_import(filepath=path),
    ".stl": lambda path: bpy.ops.wm.stl_import(filepath=path),
    ".glb": lambda path: bpy.ops.import_scene.gltf(filepath=path),
    ".gltf": lambda path: bpy.ops.import_scene.gltf(filepath=path),
}
CAST_FROM = 1.0e4


class Terrain:
    """A static ground surface built from Blender mesh objects."""

    def __init__(self, objects, *, owned=False):
        meshes = [obj for obj in objects if obj.type == "MESH"]
        if not meshes:
            raise ValueError("The terrain has no mesh objects")
        depsgraph = bpy.context.evaluated_depsgraph_get()
        verts, faces = [], []
        for obj in meshes:
            evaluated = obj.evaluated_get(depsgraph)
            mesh = evaluated.to_mesh()
            base = len(verts)
            verts += [obj.matrix_world @ v.co for v in mesh.vertices]
            faces += [[base + i for i in poly.vertices] for poly in mesh.polygons]
            evaluated.to_mesh_clear()
        if not faces:
            raise ValueError("The terrain mesh has no faces")
        self.tree = BVHTree.FromPolygons(verts, faces)
        self.objects = meshes
        self.owned = owned
        self.misses = self.samples = 0
        zs = [v.z for v in verts]
        self.floor = min(zs)

    @classmethod
    def load(cls, path):
        """Import a terrain file (.obj, .ply, .stl, .glb, .gltf or .blend)."""
        path = os.path.abspath(path)
        ext = os.path.splitext(path)[1].lower()
        before = set(bpy.data.objects)
        if ext == ".blend":
            with bpy.data.libraries.load(path) as (source, target):
                target.objects = list(source.objects)
            for obj in target.objects:
                if obj is not None:
                    bpy.context.scene.collection.objects.link(obj)
        elif ext in IMPORTERS:
            IMPORTERS[ext](path)
        else:
            raise ValueError(f"Unsupported terrain file {path!r}; use one of .blend, {', '.join(IMPORTERS)}")
        added = [obj for obj in bpy.data.objects if obj not in before]
        bpy.context.view_layer.update()
        return cls(added, owned=True)

    def height(self, x, z):
        """Ground height (recipe +Y) under recipe point (x, z)."""
        hit, *_ = self.tree.ray_cast(Vector((x, -z, CAST_FROM)), Vector((0, 0, -1)))
        self.samples += 1
        if hit is None:
            self.misses += 1
            return self.floor
        return hit.z

    def coverage_problem(self, clip):
        """Describe samples that fell outside the mesh since the last call, and reset the counters."""
        misses, samples = self.misses, self.samples
        self.misses = self.samples = 0
        if not misses:
            return None
        share = misses / max(samples, 1)
        if share > .5:
            raise ValueError(f"{clip}: {share:.0%} of ground samples missed the terrain. Check the mesh "
                             "orientation: Blender +Z is up and the creature walks toward Blender -Y (recipe +Z).")
        return (f"{clip}: {share:.0%} of ground samples fell outside the terrain and used its lowest point; "
                "extend the mesh along the walk or shorten --terrain-seconds")

    def require_start(self):
        """Fail clearly when there is no ground under the creature's starting point."""
        hint = ("Check the mesh position and orientation: Blender +Z is up and the creature "
                "walks toward Blender -Y (recipe +Z).")
        hit, normal, *_ = self.tree.ray_cast(Vector((0, 0, CAST_FROM)), Vector((0, 0, -1)))
        if hit is None:
            raise ValueError("The terrain has no ground under the creature's start point (the recipe origin). " + hint)
        if abs(normal.normalized().z) < .5:
            raise ValueError("The ground under the creature's start point is steeper than 60 degrees. " + hint)

    def remove(self):
        """Delete imported terrain objects so they don't end up in saved files."""
        if self.owned:
            for obj in self.objects:
                bpy.data.objects.remove(obj, do_unlink=True)
            self.objects = []
