"""Closed, rigid volumes assembled around the recipe's existing joint pivots."""

import math

from mathutils import Vector

from . import catalog, finish, kit
from .builder import Builder, frame


def segment(start, end, root_radius, tip_radius, sides=28, cap_rings=6):
    """A tapered solid with rounded ends concentric with both joint pivots."""
    axis = (end - start).normalized()
    basis = frame(axis, Vector((0, 0, 1)))
    cross_x = basis.col[0].copy()
    cross_y = -basis.col[2].copy()
    length = (end - start).length
    rings = []
    for i in range(1, cap_rings):
        theta = math.pi * i / (2 * cap_rings)
        rings.append((-root_radius * math.cos(theta), root_radius * math.sin(theta)))
    for i in range(9):
        t = i / 8
        eased = t * t * (3 - 2 * t)
        rings.append((t * length, kit.lerp(root_radius, tip_radius, eased)))
    for i in range(1, cap_rings):
        theta = math.pi * i / (2 * cap_rings)
        rings.append((length + tip_radius * math.sin(theta), tip_radius * math.cos(theta)))

    directions = [cross_x * math.cos(math.tau * i / sides) + cross_y * math.sin(math.tau * i / sides)
                  for i in range(sides)]
    vertices = [start + axis * height + direction * radius
                for height, radius in rings for direction in directions]
    faces = []
    for row in range(len(rings) - 1):
        for i in range(sides):
            j = (i + 1) % sides
            faces.append((row * sides + i, row * sides + j, (row + 1) * sides + j, (row + 1) * sides + i))
    poles = len(vertices)
    vertices.extend((start - axis * root_radius, end + axis * tip_radius))
    last = (len(rings) - 1) * sides
    for i in range(sides):
        j = (i + 1) % sides
        faces.extend(((poles, j, i), (poles + 1, last + i, last + j)))
    return vertices, faces


class SolidBuilder(Builder):
    rigid_surfaces = True

    def resolve_limbs(self, spine):
        super().resolve_limbs(spine)
        for limb in self.limbs:
            # Keep any authored hip inset, while all solid hips and hinges use
            # the same construction and require no secondary deformation bones.
            if "ball_radius" in limb:
                limb["root_radius"] = limb.pop("ball_radius")

    def spine_bone_at(self, v):
        return self.spine_bones[self.hub]

    def limb_prim(self, limb):
        family = catalog.get(limb.get("family"))
        if family:
            # Library limbs keep their own sculpt and bend only near their joints
            # (see builder.joint_weights), rather than being rebuilt as capsules.
            super().limb_prim(limb)
            return
        joints = limb["joints"]
        lengths = [(b - a).length for a, b in zip(joints, joints[1:])]
        spans = [lengths[0], *(min(a, b) for a, b in zip(lengths, lengths[1:])), lengths[-1]]
        radii = [min(authored, .48 * local) for authored, local in zip(limb["radii"], spans)]
        radii[0] = min(limb.get("root_radius", 1.13 * limb["radii"][0]), .73 * lengths[0])
        for i, (a, b) in enumerate(zip(joints, joints[1:])):
            vertices, faces = segment(a, b, radii[i], .91 * radii[i + 1])
            self.details.append((vertices, faces, limb["bones"][i]))

    def fuse(self, collection):
        (vertices, faces), = self.skin_prims
        ob = finish.new_object(self.recipe["name"] + "_skin", vertices, faces, collection)
        ob.data.shade_smooth()
        ob.data.materials.append(finish.clay_material())
        return ob

    def skin_weights(self, skin):
        if self.rim_bone is not None:
            return super().skin_weights(skin, rigid_core=True)
        owner = skin.vertex_groups.new(name=self.names[self.spine_bones[self.hub]])
        owner.add(list(range(len(skin.data.vertices))), 1, "REPLACE")
