"""Connected patches of compression and principal stretch on a fixed triangulation."""

import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components


def _dot(a, b):
    return np.einsum("ij,ij->i", a, b)


def _edges(points, faces):
    a, b, c = points[faces.T]
    return b - a, c - a


class RestSurface:
    """Precompute the inverse rest triangle bases once for all sampled clips."""

    def __init__(self, points, faces):
        u, v = _edges(points, faces)
        length = np.linalg.norm(u, axis=1)
        area2 = np.linalg.norm(np.cross(u, v), axis=1)
        # Reject degenerate or ill-conditioned bases independently of asset scale.
        valid = area2 > 1e-10 * np.maximum(_dot(u, u), _dot(v, v))
        self.faces = faces[valid]
        self.skipped = len(faces) - len(self.faces)
        self.area = area2[valid] / 2
        self.total = self.area.sum()
        # Rest coordinates in an orthonormal tangent frame: u=(length,0),
        # v=(projection,height). Store the coefficients to undo that basis.
        self.inv_length = (1 / length[valid])[:, None]
        self.projection = (_dot(u, v)[valid] / length[valid])[:, None]
        self.inv_height = (length[valid] / area2[valid])[:, None]
        self.vertex_count = len(points)

    def ratios(self, points):
        u, v = _edges(points, self.faces)
        x = u * self.inv_length
        y = (v - self.projection * x) * self.inv_height
        # Largest singular value from the 2x2 Gram matrix. Unlike edge
        # lengths, this also measures stretch oblique to every triangle edge.
        a, b, c = _dot(x, x), _dot(x, y), _dot(y, y)
        stretch = np.sqrt((a + c + np.hypot(a - c, 2 * b)) / 2)
        return np.linalg.norm(np.cross(x, y), axis=1), stretch

    def sample(self, points, frame, peaks):
        area, stretch = self.ratios(points)
        for kind, ratios, mask in (("compression", area, area < .5),
                                   ("stretch", stretch, stretch > 1.7)):
            ids = np.flatnonzero(mask)
            if len(ids) < 2:
                continue
            # Build the graph on flagged triangles only. Two faces have to
            # share a whole edge, not just a corner or a coincident position.
            faces = self.faces[ids].astype(np.int64)
            other = np.roll(faces, 1, axis=1)
            keys = np.minimum(faces, other) * self.vertex_count + np.maximum(faces, other)
            _, edges = np.unique(keys.ravel(), return_inverse=True)
            rows = np.repeat(np.arange(len(ids)), 3)
            # A bipartite graph keeps even non-manifold edges linear in size.
            size = len(ids) + int(edges.max()) + 1
            graph = coo_matrix((np.ones(len(rows)), (rows, edges + len(ids))), shape=(size, size))
            _, components = connected_components(graph, directed=False)
            labels = components[:len(ids)]
            areas = np.bincount(labels, weights=self.area[ids])
            areas[np.bincount(labels) < 2] = 0
            largest = areas.argmax()
            fraction = float(areas[largest] / self.total)
            previous = peaks.get(kind)
            if fraction < .0001 or (previous and fraction < previous["rest_area_fraction"]):
                continue
            patch = ids[labels == largest]
            worst = np.argmin if kind == "compression" else np.argmax
            anchor = patch[worst(ratios[patch])]
            if previous and fraction == previous["rest_area_fraction"]:
                if worst([previous["ratio"], ratios[anchor]]) == 0:
                    continue
            triangle = self.faces[anchor]
            peaks[kind] = {"frame": float(frame), "triangles": len(patch),
                           "rest_area_fraction": fraction, "ratio": float(ratios[anchor]),
                           "vertices": triangle.tolist(), "world_center": points[triangle].mean(axis=0).tolist()}
