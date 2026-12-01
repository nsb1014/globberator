"""Additional default-shape measurements for sensory and external surface parts."""
import math

import numpy as np
from scipy.spatial import ConvexHull, distance


def measure(part, card, points):
    """Principal spans describe an oblique shaft, set of blades, or radial group.

    Use the full projected surface extent along each covariance eigenvector.
    The ratios remain dimensionless and invariant under rigid rotations.
    """
    points = np.asarray(points)
    centered = points - points.mean(axis=0)
    _, axes = np.linalg.eigh(centered.T @ centered)
    minor, middle, major = sorted(np.ptp(centered @ axes, axis=0))
    result = {"minor_principal_span/major_principal_span": minor / major,
              "middle_principal_span/major_principal_span": middle / major}
    if part.id == "nautilus_coiled_shell":
        # Maximum in-plane coil diameter need not lie on a recipe axis.
        side = points[:, 1:3]
        rim = side[ConvexHull(side).vertices]
        result["aperture_width/coil_diameter"] = np.ptp(points[:, 0]) / max(distance.pdist(rim))
    elif part.id == "nasal_tactile_rosette":
        from globberator import finish
        from scipy.sparse import coo_matrix
        from scipy.sparse.csgraph import connected_components

        _, regions = finish.part_regions(part, part.defaults())
        _, vertices, faces = regions["self"][0]
        vertices = np.asarray(vertices)
        # The posterior mounting surface belongs to the nasal core. Use mesh
        # connectivity to separate it from the rays, including the shortest
        # anterior rays whose broad bases can cross the sagittal plane.
        edges = [(a, b) for face in faces for a, b in zip(face, (*face[1:], face[0]))]
        indices = np.asarray(edges).T
        graph = coo_matrix((np.ones(len(edges)), indices), shape=(len(vertices), len(vertices)))
        count, labels = connected_components(graph, directed=False)
        nose = labels[np.argmin(vertices[:, 2])]
        lengths = []
        for i in range(count):
            if i == nose:
                continue
            ray = vertices[labels == i]
            hull = ConvexHull(ray)
            lengths.append(max(distance.pdist(ray[hull.vertices])))
        if len(lengths) != 22:
            raise ValueError(f"Expected 22 nasal rays, found {len(lengths)}")
        result["shortest_ray/longest_ray"] = min(lengths) / max(lengths)
    elif part.id == "seahorse_coronet":
        from mathutils.bvhtree import BVHTree
        from globberator import finish

        # Same head and transverse roof plane as the documented Phase D fixture.
        roof_y = -.08 + .09 * math.sqrt(1 - (.10 / .255) ** 2)
        head_length = .51
        result["exposed_height/head_length"] = (points[:, 1].max() - roof_y) / head_length
        _, regions = finish.part_regions(part, part.defaults())
        _, vertices, faces = regions["self"][0]
        mesh = BVHTree.FromPolygons(vertices, faces)
        front = mesh.ray_cast((0, roof_y, .4), (0, 0, -1))[0]
        back = mesh.ray_cast((0, roof_y, -.4), (0, 0, 1))[0]
        result["roof_seat_chord/head_length"] = (front.z - back.z) / head_length
    return result
