"""Check surface strain and unexpected shell contacts in evaluated baked clips."""

from collections import defaultdict
from itertools import combinations
import math

from . import baker, file_format, pose_probes
from .surface_strain import RestSurface
from .findings import discontinuities, penetration_episodes, strain_episodes

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree
from scipy.spatial import cKDTree
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components


def _geometry(obj, depsgraph):
    evaluated = obj.evaluated_get(depsgraph)
    mesh = evaluated.data
    coords = np.empty(len(mesh.vertices) * 3, dtype=np.float32)
    mesh.vertices.foreach_get("co", coords)
    matrix = np.asarray(evaluated.matrix_world, dtype=float)
    points = coords.reshape(-1, 3) @ matrix[:3, :3].T + matrix[:3, 3]
    if not np.isfinite(points).all():
        raise ValueError(f"{obj.name} has non-finite evaluated geometry")
    return mesh, points


def _vertex_weight_signatures(obj, mesh, weight_tol=1e-3):
    if not obj.vertex_groups:
        return [() for _ in range(len(mesh.vertices))]
    inv_w = 1.0 / max(weight_tol, 1e-6)
    sigs = []
    for v in mesh.vertices:
        pairs = sorted((int(g.group), int(round(g.weight * inv_w)))
                       for g in v.groups if g.weight > weight_tol)
        sigs.append(tuple(pairs))
    return sigs


def _shells(obj, mesh, edges, object_index, weld_tol=1e-5, weight_tol=1e-3):
    mesh.calc_loop_triangles()
    n_tris = len(mesh.loop_triangles)
    if n_tris == 0:
        return
    triangles = np.empty((n_tris, 3), dtype=np.int32)
    mesh.loop_triangles.foreach_get("vertices", triangles.ravel())

    nv = len(mesh.vertices)
    coords = np.empty(nv * 3, dtype=np.float32)
    mesh.vertices.foreach_get("co", coords)
    coords = coords.reshape(-1, 3).astype(np.float64)
    q = np.round(coords * (1.0 / max(weld_tol, 1e-9))).astype(np.int64)
    q_view = np.ascontiguousarray(q).view([("x", np.int64), ("y", np.int64), ("z", np.int64)]).ravel()
    _, q_id = np.unique(q_view, return_inverse=True)
    weight_sigs = _vertex_weight_signatures(obj, mesh, weight_tol=weight_tol)

    edge_map = defaultdict(list)
    q_tris = q_id[triangles]
    for t_idx in range(n_tris):
        v0, v1, v2 = int(triangles[t_idx, 0]), int(triangles[t_idx, 1]), int(triangles[t_idx, 2])
        q0, q1, q2 = int(q_tris[t_idx, 0]), int(q_tris[t_idx, 1]), int(q_tris[t_idx, 2])
        for a, b, qa, qb, qc in ((v0, v1, q0, q1, q2), (v1, v2, q1, q2, q0), (v2, v0, q2, q0, q1)):
            if qa == qb:
                continue
            key = (qa, qb) if qa < qb else (qb, qa)
            edge_map[key].append((a, b, qa, qb, qc))

    weld_u, weld_v = [], []
    for hes in edge_map.values():
        if len(hes) != 2:
            continue
        a1, b1, qa1, qb1, qc1 = hes[0]
        a2, b2, qa2, qb2, qc2 = hes[1]
        if not (qa1 == qb2 and qb1 == qa2) or qc1 == qc2:
            continue
        if a1 == b2 and b1 == a2:
            continue
        if weight_sigs[a1] != weight_sigs[b2] or weight_sigs[b1] != weight_sigs[a2]:
            continue
        if a1 != b2:
            weld_u.append(a1); weld_v.append(b2)
        if b1 != a2:
            weld_u.append(b1); weld_v.append(a2)

    e_u = edges[:, 0].astype(np.int32) if len(edges) else np.empty(0, dtype=np.int32)
    e_v = edges[:, 1].astype(np.int32) if len(edges) else np.empty(0, dtype=np.int32)
    if weld_u:
        e_u = np.concatenate([e_u, np.asarray(weld_u, dtype=np.int32)])
        e_v = np.concatenate([e_v, np.asarray(weld_v, dtype=np.int32)])
    links = coo_matrix((np.ones(len(e_u), dtype=np.int8), (e_u, e_v)), shape=(nv, nv))
    _, labels = connected_components(links + links.T, directed=False)

    owners = labels[triangles[:, 0]]
    for component in np.unique(owners):
        faces = triangles[owners == component]
        vertices, local = np.unique(faces, return_inverse=True)
        groups = set()
        for index in vertices:
            influences = mesh.vertices[int(index)].groups
            if influences:
                groups.add(max(influences, key=lambda group: group.weight).group)
        name = f"{obj.name} shell {component + 1}"
        if len(groups) == 1:
            (index,) = groups
            name += f" ({obj.vertex_groups[index].name})"
        yield (name, object_index, vertices, local.reshape(-1, 3).tolist())


def _contacts(shells, coordinates):
    bounds = []
    for _, index, vertices, _ in shells:
        points = coordinates[index][vertices]
        bounds.append((points.min(axis=0), points.max(axis=0)))
    trees, touching = {}, {}
    for a, b in combinations(range(len(shells)), 2):
        lo_a, hi_a = bounds[a]
        lo_b, hi_b = bounds[b]
        if np.any(hi_a < lo_b) or np.any(hi_b < lo_a):
            continue
        for key in (a, b):
            if key not in trees:
                _, index, vertices, faces = shells[key]
                trees[key] = BVHTree.FromPolygons(coordinates[index][vertices].tolist(),
                                                  faces, all_triangles=True)
        overlaps = trees[a].overlap(trees[b])
        if overlaps:
            touching[a, b] = overlaps
    return touching


def _contact_episodes(contacts, shells, frames):
    episodes = []
    for (a, b), hits in sorted(contacts.items()):
        previous = -2
        for index, triangles in hits:
            if index != previous + 1:
                item = {"shells": [shells[a][0], shells[b][0]], "first_frame": frames[index],
                        "frames": [], "triangle_pairs": []}
                episodes.append(item)
            item["frames"].append(frames[index])
            item["triangle_pairs"].append(triangles)
            previous = index
    return episodes


def _strain_findings(objects, hits, frames, rest):
    strain = {}
    for obj, series, points in zip(objects, hits, rest):
        episodes = []
        for check in ("compression", "stretch"):
            separated = []
            for links, ratios in series:
                mask = ratios < 1 if check == "compression" else ratios > 1
                separated.append((links[mask], ratios[mask]))
            for episode in strain_episodes(separated, frames, points):
                vertex = obj.data.vertices[episode["edge"][0]]
                influence = max(vertex.groups, key=lambda g: g.weight, default=None)
                hint = obj.vertex_groups[influence.group].name if influence else None
                episodes.append(dict(episode, check=check, bone_hint=hint))
        strain[obj.name] = episodes
    return strain


def _continuity(bones, translations, rotations, witnesses, witness_names, scale, frames, fps, loop, options):
    continuity = []
    for kind, data, names, floor in (
            ("bone_translation", translations, [b.name for b in bones], .01 * scale),
            ("bone_rotation", rotations, [b.name for b in bones], .1),
            ("surface", witnesses, witness_names, .01 * scale)):
        for hit in discontinuities(data, frames, fps, angular=kind == "bone_rotation", floor=floor, loop=loop):
            name = names[hit.pop("index")]
            expected = [r for r in options.get("impacts", []) if
                        r["start"] <= hit["frames"][1] and r["end"] >= hit["frames"][0]]
            continuity.append(dict(hit, check=kind, witness=name, expected_impacts=expected))
    return continuity


class _RestGeometry:
    """World-space geometry and contact baselines shared by all clips on this rig."""

    def __init__(self, objects, depsgraph, min_edge_fraction, surface_strain=False):
        self.surfaces = []
        self.objects = objects
        self.rest, self.edges, self.lengths = [], [], []
        self.shells, self.topology = [], []
        for index, obj in enumerate(objects):
            mesh, points = _geometry(obj, depsgraph)
            links = np.empty((len(mesh.edges), 2), dtype=np.int32)
            mesh.edges.foreach_get("vertices", links.ravel())
            base = np.linalg.norm(points[links[:, 0]] - points[links[:, 1]], axis=1)
            # Tiny edges from triangulation/remeshing can inflate ratios.
            measurable = base > max(1e-8, np.linalg.norm(np.ptp(points, axis=0)) * min_edge_fraction)
            self.topology.append(links)
            self.rest.append(points)
            self.edges.append(links[measurable])
            self.lengths.append(base[measurable])
            self.shells.extend(_shells(obj, mesh, links, index))
            if surface_strain:
                # _shells has already calculated the rest triangulation.
                faces = np.empty((len(mesh.loop_triangles), 3), dtype=np.int32)
                mesh.loop_triangles.foreach_get("vertices", faces.ravel())
                self.surfaces.append(RestSurface(points, faces))
        self.rest_contacts = _contacts(self.shells, self.rest)
        self.rest_intersections = None
        self.trees = [cKDTree(points) for points in self.rest]


def _inspect_track(arm, track, model, options, step, low_ratio, high_ratio, min_edge_fraction):
    problem = pose_probes.binding_problem(arm, track)
    if problem:
        return {"playback": "invalid binding", "reason": problem}
    pose_probes.activate_track(arm, track)
    scene = bpy.context.scene
    depsgraph = bpy.context.evaluated_depsgraph_get()
    start, end = track.strips[0].frame_start, track.strips[-1].frame_end
    frames = (sorted(set(min(end, max(start, round(value))) for value in np.linspace(start, end, 9)))
              if step is None else np.unique(np.append(np.arange(start, end, step), end)).tolist())
    fps = scene.render.fps / scene.render.fps_base
    if "sample_seconds" in options:
        frames = [start + seconds * fps for seconds in options["sample_seconds"]]
        if not frames or frames[-1] > end + 1e-4:
            return {"playback": "source samples exceed imported strip"}
    objects, rest, shells = model.objects, model.rest, model.shells
    hits = [[] for obj in objects]
    landmarks = {obj.name: [] for obj in objects}
    ground_samples = [[] for obj in objects]
    translations, rotations, witnesses = [], [], []
    bones = list(arm.pose.bones)
    ground = options.get("ground")
    loop = options.get("loop", track.strips[0].action.get(file_format.ACTION_LOOP, False))
    scale = max(float(np.linalg.norm(np.ptp(points, axis=0))) for points in rest)
    ground_tol = options.get("ground_tolerance", scale * .001)
    if ground_tol < 0 or not math.isfinite(ground_tol):
        raise ValueError("Ground tolerance must be finite and nonnegative")
    reference = None
    excursion = 0.
    poses = []
    if "source_start" in options:
        # Frame windows are authored on the source timeline. glTF reimport
        # may move the first key to zero while preserving elapsed time.
        offset = start - options["source_start"]
        options = dict(options)
        for field in ("witnesses", "impacts"):
            options[field] = [{k: v + offset if k in ("start", "end") else v for k, v in spec.items()}
                              for spec in options.get(field, [])]
    selected = pose_probes.prepare_witnesses(options.get("witnesses", []), arm, objects, rest)
    intersections = []
    if options.get("self_intersections") and model.rest_intersections is None:
        model.rest_intersections = pose_probes.intersection_pairs(shells, rest)
    controls = [np.linspace(0, len(p) - 1, min(8, len(p)), dtype=int) for p in rest]
    witness_names = [f"{obj.name}:{i}" for obj, ids in zip(objects, controls) for i in ids]

    minima = [np.ones_like(base) for base in model.lengths]
    maxima = [np.ones_like(base) for base in model.lengths]
    surfaces = {obj.name: {"measured_triangles": len(surface.faces),
                           "skipped_triangles": surface.skipped, "peaks": {}}
                for obj, surface in zip(objects, model.surfaces)}
    new_contacts, lost_contacts = {}, {}
    for sample_index, sample in enumerate(frames):
        scene.frame_set(math.floor(sample), subframe=sample % 1)
        posed = [_geometry(obj, depsgraph)[1] for obj in objects]
        pose_probes.sample_witnesses(selected, arm, posed, sample)
        if options.get("self_intersections"):
            pairs = pose_probes.intersection_pairs(shells, posed) - model.rest_intersections
            if pairs:
                intersections.append({"frame": sample, "new_triangle_pairs": sorted(pairs)})
        if reference is None:
            reference = posed
        excursion = max(excursion, max(float(np.linalg.norm(p - q, axis=1).max())
                                        for p, q in zip(posed, reference)))
        matrices = [bone.parent.matrix.inverted_safe() @ bone.matrix if bone.parent else bone.matrix
                    for bone in bones]
        translations.append([list(m.translation) for m in matrices])
        rotations.append([list(m.to_quaternion().normalized()) for m in matrices])
        poses.append([list(arm.matrix_world @ b.head) for b in bones])
        # Follow surface points relative to the rig to remove object-level root travel.
        world_inverse = np.asarray(arm.matrix_world.inverted_safe())
        subset = np.vstack([p[ids] for p, ids in zip(posed, controls)])
        witnesses.append(subset @ world_inverse[:3, :3].T + world_inverse[:3, 3])
        for i, (points, links, base) in enumerate(zip(posed, model.edges, model.lengths)):
            if len(points) != len(rest[i]):
                raise ValueError(f"{objects[i].name} changed vertex count during {track.name}")
            if model.surfaces:
                model.surfaces[i].sample(points, sample, surfaces[objects[i].name]["peaks"])
            ratio = np.linalg.norm(points[links[:, 0]] - points[links[:, 1]], axis=1) / base
            mask = (ratio < low_ratio) | (ratio > high_ratio)
            hits[i].append((links[mask], ratio[mask]))
            requested = options.get("surface_landmarks", {}).get(objects[i].name)
            landmarks[objects[i].name].append(pose_probes.surface_landmarks(
                rest[i], points, links, mask,
                requested[sample_index] if requested is not None else None, model.trees[i]))
            if ground is not None:
                heights = ([ground(x, -y) for x, y, z in points] if callable(ground) else ground)
                depth = heights - points[:, 2]
                indices = np.flatnonzero(depth > ground_tol)
                ground_samples[i].append((indices, depth[indices], points[indices]))
            minima[i] = np.minimum(minima[i], ratio)
            maxima[i] = np.maximum(maxima[i], ratio)
        contacts = _contacts(shells, posed)
        for pair in contacts.keys() - model.rest_contacts.keys():
            new_contacts.setdefault(pair, []).append((sample_index, contacts[pair]))
        for pair in model.rest_contacts.keys() - contacts.keys():
            lost_contacts.setdefault(pair, []).append((sample_index, model.rest_contacts[pair]))
    low, high = np.concatenate(minima), np.concatenate(maxima)
    declared_static = bool(options.get("static"))
    playback = ("moving" if excursion > max(1e-8, scale * 1e-6) else
                "static bound" if declared_static and pose_probes.constant_pose(arm, track)
                else "no sampled motion; verify binding and trajectory")
    supports = {"status": "no stance schedule"}
    if playback == "moving" and options.get("stance"):
        supports = pose_probes.stance_contacts(objects, start, options["stance"])
    if playback.startswith("no sampled motion"):
        if pose_probes.constant_pose(arm, track):
            playback = "frozen: bound channels are constant"
        return {"playback": playback, "sample_frames": frames, "fps": fps,
                "surface_excursion": excursion, "checks": "inconclusive"}
    ground_hits = []
    if ground is not None:
        for obj, series, points, links in zip(objects, ground_samples, rest, model.topology):
            for episode in penetration_episodes(series, frames, points, links, fps):
                ground_hits.append(dict(episode, mesh=obj.name))
    return {
        "strip_start": start, "surface_landmarks": landmarks, "stance_contacts": supports,
        "bend_chains": pose_probes.bend_progression(arm, options.get("bend_chains", []),
                                                    frames, rotations, poses),
        "witnesses": pose_probes.finish_witnesses(selected),
        "playback": playback, "static": declared_static, "surface_excursion": excursion,
        "unexpected_motion": bool(declared_static and playback == "moving"),
        "ground": {"status": "measured" if ground is not None else "no ground reference",
                   "tolerance": ground_tol, "hits": ground_hits,
                   "intentional_crossings": options.get("intentional_crossings", [])},
        "continuity": _continuity(bones, translations, rotations, witnesses, witness_names,
                                  scale, frames, fps, loop, options),
        "loop": bool(loop), "fps": fps,
        "bone_names": [b.name for b in bones], "world_bone_heads": poses,
        "thresholds": {"compression": low_ratio, "stretch": high_ratio,
                       "continuity_speed_factor": 4, "minimum_linear_step": .01 * scale,
                       "minimum_angular_step_radians": .1, "minimum_edge_fraction": min_edge_fraction},
        **({"surface_strain": surfaces} if surfaces else {}),
        "strain_episodes": _strain_findings(objects, hits, frames, rest),
        "same_shell_intersections": ({"new_contacts": intersections,
            "rest_pairs": sorted(model.rest_intersections), "intended": options.get("intended_contacts", [])}
            if options.get("self_intersections") else "not requested"),
        "sample_frames": frames,
        "min_edge_ratio": round(float(low.min(initial=1)), 4),
        "max_edge_ratio": round(float(high.max(initial=1)), 4),
        "compressed_edges": int(np.count_nonzero(low < low_ratio)),
        "stretched_edges": int(np.count_nonzero(high > high_ratio)),
        "new_shell_contacts": _contact_episodes(new_contacts, shells, frames),
        "lost_shell_contacts": _contact_episodes(lost_contacts, shells, frames),
    }


def inspect_clips(arm, tracks, *, step=None, expectations=None, low_ratio=.35, high_ratio=2.,
                  min_edge_fraction=.0005, surface_strain=False):
    """Sample the skinned Blender meshes with each NLA track active in isolation."""
    if step is not None and (not math.isfinite(step) or step <= 0):
        raise ValueError("Frame step must be positive and finite")
    if not 0 < low_ratio <= 1 <= high_ratio or not math.isfinite(high_ratio):
        raise ValueError("Edge ratio thresholds must be finite and bracket one")
    if not math.isfinite(min_edge_fraction) or min_edge_fraction < 0:
        raise ValueError("Minimum edge fraction must be nonnegative and finite")
    expectations = expectations or {}
    objects = [obj for obj in baker.skinned_meshes(arm) if len(obj.data.vertices)]
    if not tracks:
        return {}
    if not objects:
        return {track.name: {"playback": "missing_armature_modifier",
                             "reason": "No mesh with an active ARMATURE modifier targeting this armature"}
                for track in tracks}
    unbound = sorted(obj.name for obj in baker.unbound_meshes(arm))
    scene = bpy.context.scene
    depsgraph = bpy.context.evaluated_depsgraph_get()
    frame, subframe = scene.frame_current, scene.frame_subframe
    pose_position = arm.data.pose_position
    animation = arm.animation_data
    track_states = [(track, track.mute) for track in animation.nla_tracks]
    use_nla = animation.use_nla
    solos = [track for track, _ in track_states if track.is_solo]
    bases = {b.name: b.matrix_basis.copy() for b in arm.pose.bones}
    action = animation.action
    action_slot = getattr(animation, "action_slot", None)
    try:
        animation.use_nla = True
        for track in solos:
            track.is_solo = False
        animation.action = None
        for track, _ in track_states:
            track.mute = True
        arm.data.pose_position = "REST"
        depsgraph.update()
        model = _RestGeometry(objects, depsgraph, min_edge_fraction, surface_strain)
        arm.data.pose_position = "POSE"
        report = {}
        for track in tracks:
            try:
                report[track.name] = _inspect_track(arm, track, model, expectations.get(track.name, {}),
                                                    step, low_ratio, high_ratio, min_edge_fraction)
            except (ValueError, IndexError, RuntimeError) as error:
                report[track.name] = {"playback": "probe unavailable", "reason": str(error)}
            finally:
                track.mute = True
            if unbound:
                report[track.name]["unbound_meshes"] = unbound
        return report
    finally:
        for bone in arm.pose.bones:
            bone.matrix_basis = bases[bone.name]
        arm.data.pose_position = pose_position
        for track, mute in track_states:
            track.mute = mute
        animation.use_nla = use_nla
        for track in solos:
            track.is_solo = True
        animation.action = action
        if action_slot is not None:
            animation.action_slot = action_slot
        scene.frame_set(frame, subframe=subframe)


def flagged_clips(report):
    flagged = []
    for clip, metrics in report.items():
        pb = metrics.get("playback")
        if metrics.get("unbound_meshes") or (
                pb is not None and pb != "moving" and not (pb == "static bound" and metrics.get("static"))):
            flagged.append(clip)
            continue
        if any(metrics.get(key) for key in ("compressed_edges", "stretched_edges",
                                            "new_shell_contacts", "lost_shell_contacts")):
            flagged.append(clip)
    return flagged
