"""Anatomical feeding landmarks that cannot be read from a whole-part bounding box."""

from collections import deque

import numpy as np
from scipy.signal import find_peaks

from globberator import finish


def _tube_sections(vertices, faces):
    """Yield section centers and radii along each capped quad tube."""
    neighbors = [set() for _ in vertices]
    quad_vertices = set()
    for face in faces:
        if len(face) > 3:
            quad_vertices.update(face)
        for i, j in zip(face, (*face[1:], face[0])):
            neighbors[i].add(j)
            neighbors[j].add(i)

    # Each end cap is a triangle fan. Its center belongs to no side quad.
    ends = set(range(len(vertices))) - quad_vertices
    while ends:
        start = ends.pop()
        seen = {start}
        frontier = deque([start])
        centers, radii = [], []
        while frontier:
            ring = list(frontier)
            frontier.clear()
            section = vertices[ring]
            centers.append(np.mean(section, axis=0))
            radii.append(np.mean(np.linalg.norm(section - centers[-1], axis=1)))
            for index in ring:
                new_vertices = neighbors[index] - seen
                seen.update(new_vertices)
                frontier.extend(new_vertices)
        ends.difference_update(seen)
        # Exclude dome caps beyond the working surface rings.
        yield np.asarray(centers[1:-1]), np.asarray(radii[1:-1])


def measure(part, card, points):
    if part.id == 'head_bovine':
        _, pieces = finish.part_regions(part, part.defaults())
        skull = np.asarray(next(v for slot, v, f in pieces['self'] if slot == 'base'))
        eyes = np.asarray(next(v for slot, v, f in pieces['self'] if slot == 'detail'))
        central = skull[np.abs(skull[:, 0]) <= np.ptp(skull[:, 0]) * .025]
        poll = central[np.argmax(central[:, 1])]
        muzzle = central[np.argmax(central[:, 2])]
        chord = np.linalg.norm(poll[1:] - muzzle[1:])
        # The temple lies just behind the orbit at eye height. Use a surface
        # band instead of a single remeshed vertex to locate both temples.
        eye = eyes.mean(axis=0)
        temple = skull[(np.abs(skull[:, 1] - eye[1]) <= chord * .035)
                      & (skull[:, 2] < eye[2] - chord * .10)
                      & (skull[:, 2] > eye[2] - chord * .20)]
        return {'temple_width/poll_to_muzzle': np.ptp(temple[:, 0]) / chord}
    if part.id == 'sawfish_toothed_rostrum':
        # z=0 is the exposed blade base, distal to the buried head continuation.
        exposed_length = points[:, 2].max()
        ring = points[np.isclose(points[:, 2], 0, atol=exposed_length * 1e-4)]
        return {'basal_blade_width/exposed_rostrum_length': np.ptp(ring[:, 0]) / exposed_length}
    if part.id in ('immersed_lower_bill_blade', 'crossed_bill_tips'):
        _, pieces = finish.part_regions(part, part.defaults())
        lengths = {}
        for jaw, regions in pieces.items():
            zs = [v.z for _, vertices, _ in regions for v in vertices]
            lengths[jaw] = max(zs) - min(zs)
        return {'lower_bill_length/upper_bill_length': lengths['jaw'] / lengths['self']}
    if part.id == 'sabellid_radiolar_crown':
        _, pieces = finish.part_regions(part, part.defaults())
        vertices, faces = next((v, f) for slot, v, f in pieces['self'] if slot == 'base')
        turns = []
        for centers, _ in _tube_sections(np.asarray(vertices), faces):
            angles = np.unwrap(np.arctan2(centers[:, 2], centers[:, 0]))
            turns.append(abs(angles[-1] - angles[0]) / (2 * np.pi))
        short, long = sorted(turns)
        return {'short_lobe_turns': short, 'long_lobe_turns': long}
    if part.id == 'gill_slits':
        middle = points[(np.abs(points[:, 1]) < np.ptp(points[:, 1]) * .001) & (points[:, 0] > 0)]
        middle = middle[np.argsort(middle[:, 2])]
        grooves, _ = find_peaks(-middle[:, 0], prominence=np.ptp(points[:, 0]) * .02)
        return {'midheight_slit_count': len(grooves)}
    if part.id in ('echinoid_oral_teeth', 'everting_jaw_crown', 'oral_arms'):
        _, pieces = finish.part_regions(part, part.defaults())
        slot, plane = {'echinoid_oral_teeth': ('teeth', (0, 2)),
                       'everting_jaw_crown': ('jaw_tips', (0, 1)),
                       'oral_arms': ('base', (0, 2))}[part.id]
        vertices, faces = next((v, f) for name, v, f in pieces['self'] if name == slot)
        angles = []
        for centers, _ in _tube_sections(np.asarray(vertices), faces):
            if part.id == 'oral_arms' and centers[:, 1].min() > points[:, 1].min() / 2:
                continue  # Skip mouth collar.
            x, y = centers[:, plane].mean(axis=0)
            angles.append(np.arctan2(y, x))
        angles = np.sort(angles)
        pitches = np.diff(np.append(angles, angles[0] + 2 * np.pi)) / (2 * np.pi)
        return {'radial_element_count': len(angles),
                'smallest_pitch/turn': pitches.min(), 'largest_pitch/turn': pitches.max()}
    if part.id == 'tentacle_fringe':
        _, pieces = finish.part_regions(part, part.defaults())
        _, vertices, faces = pieces['self'][0]
        ratios = []
        for centers, radii in _tube_sections(np.asarray(vertices), faces):
            length = np.linalg.norm(np.diff(centers, axis=0), axis=1).sum()
            root = 0 if centers[0, 1] > centers[-1, 1] else -1
            if length > 10 * radii[root]:  # Exclude stubs inside the support ring.
                ratios.append(radii[root] / length)
        return {'strand_root_radius/free_length': np.median(ratios),
                'exposed_strand_count': len(ratios)}
    return {}
