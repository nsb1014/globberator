"""Group strain hits by connected vertices and adjacent sampled times."""
import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components


def neighborhoods(samples):
    """Collect spatially connected edge rows across consecutive samples sharing a vertex."""
    parents, chunks = [], []
    previous = {}

    def root(i):
        while parents[i] != i:
            parents[i] = parents[parents[i]]
            i = parents[i]
        return i

    for sample, (edges, ratios) in enumerate(samples):
        current = {}
        if len(edges):
            ids, local = np.unique(edges, return_inverse=True)
            a, b = local.reshape(-1, 2).T
            graph = coo_matrix((np.ones(len(a)), (a, b)), shape=(len(ids), len(ids)))
            count, labels = connected_components(graph, directed=False)
            offset = len(parents)
            parents.extend(range(offset, offset + count))
            current = dict(zip(ids, labels + offset))
            for vertex in current.keys() & previous.keys():
                parents[root(current[vertex])] = root(previous[vertex])
            order = np.argsort(labels[a], kind="stable")
            cuts = np.flatnonzero(np.diff(labels[a][order])) + 1
            for rows in np.split(order, cuts):
                chunks.append((offset + labels[a[rows[0]]], sample, edges[rows], ratios[rows]))
        previous = current

    for label, sample, edges, values in chunks:
        yield root(label), sample, edges, values


def strain_episodes(samples, frames, points):
    """Each row is (edge endpoints, posed/rest ratio). Retain every measured hit."""
    episodes = {}
    for label, sample, edges, ratios in neighborhoods(samples):
        item = episodes.setdefault(label, {"hits": [], "first_frame": frames[sample]})
        item["last_frame"] = frames[sample]
        item["hits"].append({"frame": frames[sample], "edges": edges.tolist(), "ratios": ratios.tolist()})
        worst = np.argmax(abs(np.log(np.maximum(ratios, 1e-30))))
        ratio = float(ratios[worst])
        if abs(np.log(max(ratio, 1e-30))) >= abs(np.log(max(item.get("ratio", 1.), 1e-30))):
            edge = edges[worst]
            item.update(peak_frame=frames[sample], ratio=ratio, edge=edge.tolist(),
                        rest_position=points[edge].mean(axis=0).tolist(),
                        inspect_frames=frames[max(0, sample - 1):sample + 2])
    return list(episodes.values())


def penetration_episodes(samples, frames, points, links, fps):
    """Connect affected vertices on the full mesh, including isolated penetrations."""
    series = []
    for indices, depths, posed in samples:
        mask = np.zeros(len(points), dtype=bool)
        mask[indices] = True
        adjacent = links[mask[links].all(axis=1)]
        edges = np.vstack((adjacent, np.column_stack((indices, indices))))
        series.append((edges, np.zeros(len(edges))))
    groups = {}
    for label, sample, edges, _ in neighborhoods(series):
        indices, depths, posed = samples[sample]
        vertices = np.unique(edges)
        values = depths[np.searchsorted(indices, vertices)]
        peak = values.argmax()
        item = groups.setdefault(label, {"first_frame": frames[sample], "hits": []})
        item.update(last_frame=frames[sample], duration_seconds=(frames[sample] - item["first_frame"]) / fps)
        item["hits"].append({"frame": frames[sample], "vertices": vertices.tolist(), "depths": values.tolist()})
        if values[peak] >= item.get("peak_depth", 0):
            vertex = int(vertices[peak])
            item.update(peak_frame=frames[sample], peak_vertex=vertex, peak_depth=float(values[peak]),
                        rest_position=points[vertex].tolist(), extent_at_peak=np.ptp(posed[np.searchsorted(indices, vertices)], axis=0).tolist())
    return list(groups.values())


def discontinuities(values, frames, fps, *, angular=False, floor, loop=False, factor=4):
    """Compare interval speeds with their neighbors. Samples include the terminal pose."""
    values = np.asarray(values)
    durations = np.diff(frames) / fps
    if len(durations) < 3:
        return []
    if angular:
        dots = (values[1:] * values[:-1]).sum(axis=-1)
        steps = 2 * np.arccos(np.clip(abs(dots), 0., 1.))
    else:
        steps = np.linalg.norm(np.diff(values, axis=0), axis=-1)
    starts, ends = list(frames[:-1]), list(frames[1:])
    if loop:
        delta = (2 * np.arccos(np.clip(abs((values[0] * values[-1]).sum(axis=-1)), 0., 1.))
                 if angular else np.linalg.norm(values[0] - values[-1], axis=-1))
        steps = np.vstack((steps, delta))
        durations = np.append(durations, durations[0])
        starts.append(frames[-1])
        ends.append(frames[0])
    speed = steps / durations[:, None]
    # A one-sample excursion produces two large adjacent intervals. Compare
    # their outside neighbors and verify the witness returned to its prior pose.
    flags = np.zeros_like(speed, dtype=bool)
    for i in range(1, len(values) - 3):
        outside = np.maximum(speed[i-1], speed[i+2])
        returned = (2 * np.arccos(np.clip(abs((values[i] * values[i+2]).sum(axis=-1)), 0, 1))
                    if angular else np.linalg.norm(values[i+2] - values[i], axis=-1))
        spike = ((np.minimum(speed[i], speed[i+1]) > factor * outside) &
                 (returned < .25 * steps[i]) & (steps[i] > floor))
        flags[i:i+2] |= spike
    findings = []
    for i, row in enumerate(speed):
        neighbors = [speed[j % len(speed)] for j in (i-1, i+1) if loop or 0 <= j < len(speed)]
        baseline = np.maximum.reduce(neighbors)
        for index in np.flatnonzero(flags[i] | ((row > factor * baseline) & (steps[i] > floor))):
            findings.append({"index": int(index), "frames": [starts[i], ends[i]],
                             "speed_per_second": float(row[index])})
    return findings
