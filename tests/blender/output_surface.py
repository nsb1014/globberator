"""Sample an exported skinned GLB for excessive edge stretch or compression."""
import argparse
import math
import sys
from pathlib import Path

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import pose_probes


def coordinates(obj):
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    points = np.empty(len(evaluated.data.vertices) * 3, dtype=np.float32)
    evaluated.data.vertices.foreach_get("co", points)
    transform = np.asarray(evaluated.matrix_world)
    return points.reshape(-1, 3) @ transform[:3, :3].T + transform[:3, 3]


def lengths(points, edges):
    return np.linalg.norm(points[edges[:, 0]] - points[edges[:, 1]], axis=1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("glb", type=Path)
    parser.add_argument("--clip", required=True, help="exact imported armature NLA track name")
    parser.add_argument("--mesh", required=True, help="exact imported skinned mesh object name")
    parser.add_argument("--max-factor", required=True, type=float,
                        help="maximum permitted stretched/rest or rest/compressed edge ratio")
    parser.add_argument("--static", action="store_true", help="expect a bound, constant pose")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:])
    if not math.isfinite(args.max_factor) or args.max_factor < 1:
        parser.error("--max-factor must be finite and at least 1")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(args.glb))
    obj = bpy.data.objects[args.mesh]
    arm = obj.find_armature()
    if arm is None or arm.animation_data is None:
        raise ValueError(f"{obj.name} requires an animated armature")
    arm.animation_data.action = None
    tracks = arm.animation_data.nla_tracks
    target = tracks.get(args.clip)
    if target is None or not target.strips:
        raise ValueError(f"Missing {args.clip!r}. Available tracks: {list(tracks.keys())}")
    problem = pose_probes.binding_problem(arm, target)
    if problem:
        raise ValueError(f"{target.name}: {problem}")
    arm.animation_data.use_nla = True
    for track in tracks:
        track.mute = track != target
    scene = bpy.context.scene
    start = min(s.frame_start for s in target.strips)
    end = max(s.frame_end for s in target.strips)
    scene.frame_set(math.floor(start), subframe=start % 1)
    arm.data.pose_position = "REST"
    bpy.context.view_layer.update()
    rest = coordinates(obj)
    edges = np.empty(len(obj.data.edges) * 2, dtype=np.int32)
    obj.data.edges.foreach_get("vertices", edges)
    edges = edges.reshape(-1, 2)
    reference = lengths(rest, edges)
    if not np.isfinite(reference).all():
        raise ValueError(f"Nonfinite rest surface on {obj.name}")
    # Ignore coincident seam duplicates and edges below float mesh precision.
    keep = reference > np.linalg.norm(np.ptp(rest, axis=0)) * 1e-7
    edges, reference = edges[keep], reference[keep]
    if not len(edges):
        raise ValueError(f"No measurable edges on {obj.name}")
    arm.data.pose_position = "POSE"
    pose_probes.activate_track(arm, target)
    initial = None
    moving = False
    worst = (0., start, (), 1.)
    for frame in np.unique(np.append(np.arange(start, end, .5), end)):
        scene.frame_set(math.floor(frame), subframe=float(frame % 1))
        points = coordinates(obj)
        if initial is None:
            initial = points
        moving |= bool(np.max(np.abs(points - initial)) > 1e-7)
        ratio = lengths(points, edges) / reference
        if not np.isfinite(ratio).all():
            raise ValueError(f"Nonfinite surface on {obj.name} at frame {frame}")
        with np.errstate(divide="ignore"):
            factor = np.maximum(ratio, 1 / ratio)
        i = int(np.argmax(factor))
        if factor[i] > worst[0]:
            worst = (factor[i], frame, tuple(map(int, edges[i])), ratio[i])
    if not moving and not (args.static and pose_probes.constant_pose(arm, target)):
        raise ValueError(f"{args.mesh} did not move during {args.clip}; verify playback with a moving witness")
    factor, frame, pair, ratio = worst
    print(f"{args.clip} | {obj.name} | frame {frame:g} | vertices {pair} | "
          f"posed/rest length {ratio:.4g} | worst factor {factor:.4g}", flush=True)
    # Imported mesh coordinates have single-precision rounding at the limit.
    if factor > args.max_factor and not math.isclose(factor, args.max_factor, rel_tol=1e-6):
        raise ValueError(f"Surface change exceeded the selected factor {args.max_factor:g}")


if __name__ == "__main__":
    main()
