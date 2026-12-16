"""Run with python3 -m unittest tests.test_surface_strain."""

import unittest

import numpy as np

from globberator.surface_strain import RestSurface


class SurfaceStrainTests(unittest.TestCase):
    points = np.array([[0., 0, 0], [1., 0, 0], [1., 1, 0], [0., 1, 0]])
    faces = np.array([[0, 1, 2], [2, 3, 0]])

    def test_rigid_transform_and_degenerate_rest(self):
        model = RestSurface(self.points, np.vstack([self.faces, [1, 1, 2]]))
        self.assertEqual(model.skipped, 1)
        moved = self.points[:, [2, 0, 1]] + [4, -1, 5]
        np.testing.assert_allclose(model.ratios(moved), 1)

    def test_area_preserving_stretch_oblique_to_edges(self):
        model = RestSurface(self.points, self.faces)
        # Principal axis lies across the unmeshed diagonal.
        moved = self.points @ [[1.25, -.75, 0], [-.75, 1.25, 0], [0, 0, 1]]
        peaks = {}
        model.sample(self.points * 1.8, 2, peaks)
        model.sample(moved, 3.5, peaks)
        self.assertEqual(set(peaks), {"stretch"})
        self.assertAlmostEqual(peaks["stretch"]["ratio"], 2)
        self.assertEqual(peaks["stretch"]["frame"], 3.5)
        self.assertEqual(peaks["stretch"]["triangles"], 2)

    def test_collapse_and_largest_patch_across_frames(self):
        points = np.vstack([self.points, self.points * 2 + 4])
        model = RestSurface(points, np.vstack([self.faces, self.faces + 4]))
        peaks = {}
        for frame, block in enumerate((0, 4, 0)):
            moved = points.copy()
            moved[block:block + 4] = 0
            model.sample(moved, frame, peaks)
        self.assertEqual(peaks["compression"]["ratio"], 0)
        self.assertEqual(peaks["compression"]["frame"], 1)
        self.assertAlmostEqual(peaks["compression"]["rest_area_fraction"], .8)

    def test_vertex_contact_and_tiny_patches_are_ignored(self):
        points = np.vstack([self.points, self.points + 2])
        peaks = {}
        RestSurface(points, np.array([[0, 1, 2], [2, 4, 5]])).sample(points * 3, 0, peaks)
        points[:4] *= .001
        moved = points.copy()
        moved[:4] *= 3
        RestSurface(points, np.vstack([self.faces, self.faces + 4])).sample(moved, 0, peaks)
        self.assertEqual(peaks, {})
