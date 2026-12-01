"""Draw two orthographic projections of an evaluated planted hand.

blender -b -t 2 --python-exit-code 1 -P research/phase_f/knuckle_contact.py
"""
from pathlib import Path
import sys

import bpy
import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from globberator import builder
from globberator.animator import Animator, write_pose
from tests import rigs
from tests.phase_f_knuckle import contact_vertices
from tools.review_phase_f import font, INK, PAPER


def surface():
    result = builder.build(rigs.knuckle_walker(), quality="preview")
    anim = Animator(result["rig"])
    anim.play("walk")
    st = next(st for st in anim.legs if "knuckle_local" in st and not st["swinging"])
    hand = st["l"]
    patches, regions = contact_vertices(result, hand)
    write_pose(result["armature"], anim, root_motion=True)
    bpy.context.view_layer.update()
    obj = result["parts"].evaluated_get(bpy.context.evaluated_depsgraph_get())
    owner = obj.vertex_groups[result["rig"]["names"][hand["bones"][-1]]].index
    vertices = [v.index for v in obj.data.vertices if any(g.group == owner and g.weight > .95 for g in v.groups)]
    world = np.asarray([obj.matrix_world @ v.co for v in obj.data.vertices])
    posed_wrist = anim.world @ anim.G[st["bones"][-1]].o
    basis = builder.C3 @ anim.world.b @ anim.G[st["bones"][-1]].b @ st["tip_frame"]
    # Horizontal coordinates follow the hand breadth and palm depth. Heights
    # are measured on the evaluated mesh in the same world frame as the floor.
    local = (world - np.asarray(builder.C3 @ posed_wrist)) @ np.asarray(basis)
    xyz = np.column_stack((local[:, 0], -local[:, 1], world[:, 2])) / st["length"]
    obj.data.calc_loop_triangles()
    chosen = set(vertices)
    faces = np.array([tri.vertices[:] for tri in obj.data.loop_triangles if all(i in chosen for i in tri.vertices)])
    labels = {key: idx[np.argmin(xyz[idx, 2])] for key, idx in regions.items()}
    tips = regions["tucked fingertips"]
    # Label the distal end of the index finger where it folds back toward the
    # palm, separately from the lowest vertex used for the clearance test.
    end = np.array([-.030, -.052, .092]) * hand["tip_scale"]
    labels["tip end"] = tips[np.argmin(np.linalg.norm(local[tips] - end, axis=1))]
    return xyz, faces, patches, labels


def panel(points, faces, view, underside, patches):
    view = np.array(view, dtype=float)
    view /= np.linalg.norm(view)
    right = np.array([1., 0., 0.]) if underside else np.cross([0., 0., 1.], view)
    right /= np.linalg.norm(right)
    up = np.cross(view, right)
    proj = np.stack([points @ right, points @ up], axis=1)
    subset = proj[np.unique(faces)]
    scale = 295 / np.ptp(subset, axis=0).max()
    xy = (proj - (subset.max(0) + subset.min(0)) / 2) * [scale, -scale] + [240, 170]
    depth = (points @ view)[faces].mean(axis=1)
    tri = points[faces]
    normal = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
    normal /= np.maximum(np.linalg.norm(normal, axis=1)[:, None], 1e-12)
    light = view + .75 * up - .42 * right
    light /= np.linalg.norm(light)
    shades = np.clip(140 + 66 * (normal @ light), 66, 225)
    patch_height = max(points[i, 2] for i in patches)
    img = Image.new("RGB", (480, 342), PAPER)
    draw = ImageDraw.Draw(img)
    if not underside:
        z = round(xy[patches[0], 1] + points[patches[0], 2] * scale)
        # Camera is level so the ground plane projects to a single horizontal line.
        draw.line((48, z, 430, z), fill="#93a8ae", width=1)
        draw.text((54, z + 4), "Ground", fill=INK, font=font(13))
    for i in np.argsort(depth):
        color = (int(shades[i]),) * 3
        if underside and tri[i, :, 2].mean() <= patch_height + .0002:
            color = (245, 182, 84)
        draw.polygon([tuple(v) for v in xy[faces[i]]], fill=color)
    return img, xy


def label(draw, xy, text, anchor, align):
    w = draw.textlength(text, font=font(15))
    x, y = anchor
    start = (x + w + 4 if align == "left" else x - 4, y + 9)
    draw.line((start, tuple(xy)), fill="#ffd890", width=1)
    draw.ellipse((xy[0] - 2, xy[1] - 2, xy[0] + 2, xy[1] + 2), fill="#ffd890")
    draw.text((x, y), text, font=font(15), fill=INK)


if __name__ == "__main__":
    pts, faces, patches, labels = surface()
    canvas = Image.new("RGB", (960, 450), PAPER)
    draw = ImageDraw.Draw(canvas)
    draw.text((14, 7), "Knuckle support during stance", fill=INK, font=font(26))
    side, side_xy = panel(pts, faces, (-1., .42, 0.), False, patches)
    under, under_xy = panel(pts, faces, (0., 0., -1.), True, patches)
    sd, ud = ImageDraw.Draw(side), ImageDraw.Draw(under)
    label(sd, side_xy[labels["thumb"]], "Thumb", (28, 148), "left")
    label(sd, side_xy[labels["tip end"]], "Folded tips", (339, 239), "right")
    for i, name in enumerate(("Index", "Middle", "Ring")):
        label(ud, under_xy[patches[i]], name, [(23, 167), (178, 282), (403, 172)][i],
              "left" if i < 2 else "right")
    draw.text((14, 44), "Level with the ground", fill=INK, font=font(16))
    draw.text((494, 44), "Viewed from beneath", fill=INK, font=font(16))
    canvas.paste(side, (0, 66))
    canvas.paste(under, (480, 66))
    draw.text((14, 414), "Gold marks the low surfaces of the three supporting middle phalanges.", fill=INK, font=font(16))
    canvas.save(Path(__file__).with_suffix(".webp"), quality=95)
