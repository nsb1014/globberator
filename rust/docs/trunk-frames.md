# Bend the trunk in three dimensions

A version 2 recipe (`"version": 2`) can move spine stations sideways, roll
the cross-section and give each side its own extent. Version 1 recipes
build exactly as before. They report these fields as ignored and never
apply them.

## Station fields

| Field | Meaning | Default |
| --- | --- | --- |
| `id` | Unique station name | required |
| `x`, `y`, `z` | Centre in recipe units. +X is the creature's left, +Y up, +Z forward | 0 |
| `w`, `h` | Half-width and half-height | required unless both sides are given |
| `left`, `right` | Half-width on each side, toward +lateral and -lateral | `w` |
| `dorsal`, `ventral` | Half-height above and below the centre | `h` |
| `exponent` | Section shape: 2 is an ellipse, higher is squarer (1 to 16) | 2 |
| `roll` | Degrees about the trunk tangent, right-handed: positive turns the left side up | 0 |
| `contour` | A closed section polygon of `[u, v]` points, replacing the extents (see below) | none |

A version 2 recipe rejects unknown top-level or station fields, values
that are not finite numbers, and extents of zero or less. It also rejects
coincident neighbouring stations and turns sharper than 150 degrees
between neighbouring chords (`spine.reversal`, with an intermediate point
to insert). A `spine_body` trunk whose sections fold through themselves on
a tight bend is reported as `spine.foldover` with the station pair: a
warning while the inner rings just cross, an error once more than a third
of the inner half-section folds. Each diagnostic carries a JSON Pointer.

## Closed section contours

Give a station a `contour` to shape its section with a polygon instead of an
ellipse. Each point is `[u, v]` in recipe units from the trunk curve, with
`u` along the section's lateral axis (toward the left) and `v` along its up
axis. The last point joins the first:

```json
{"id": "mid", "x": 0.35, "y": 0.63, "z": 0,
 "contour": [[0.16, 0.0], [0.06, 0.24], [-0.06, 0.24], [-0.16, 0.0], [-0.08, -0.15], [0.08, -0.15]]}
```

Before lofting, every contour is put in one canonical form, so neighbours
with different point counts, start points or windings loft point to point
without twisting. The contour is wound counter-clockwise in (u, v), and its
seam starts where the ray from the curve along +u leaves it. It is then
resampled to 64 points, evenly by arc length from the seam. Writing the
same polygon from another start point, or wound the other way, builds the
same GLB. When any station has a contour, the stations without one are
sampled the same way from their ellipse or superellipse. A trunk without
contours lofts exactly as before.

A contour needs three or more finite points, a non-zero area, and must
enclose the curve (u = 0, v = 0). Otherwise the build fails with
`recipe.invalidContour` at the contour or the bad point. A contour that
crosses itself fails with `spine.selfCrossingContour`, naming the two edges
that meet. Nothing is written in either case. A version 1 recipe ignores
`contour` with a warning at its pointer.

When the trunk has contours, a mount's `theta` and `depth`, the mount
normal and `surface` queries follow the contour rather than its bounding
extents. `theta` is the angle of a ray from the curve, from +u toward +v
(u mirrored on the right). Depth 1 is the ray's outermost crossing of the
contour, and the normal is the outward normal of the edge crossed there.
Canonical form doesn't make a contour star-shaped: a concave contour, such
as one with a notch, can cross the ray more than once. Depth 1 is still the
outermost crossing, so a mount in the notch's shadow lands on the outer
edge. Inside the notch, the surface lies at a depth below 1. A `surface` query inverts the same
mapping, so its answer remounts at the queried point. On the keel above, the
edge midpoint (0.11, 0.12) reports depth 1. This applies at every station
of such a trunk, because the loft samples them all as contours: at an
ellipse station there, `theta` is the polar angle rather than the ellipse's
parametric angle. A trunk without contours keeps the ellipse and
superellipse mapping.

## How the frame is evaluated

Positions, extents and roll are interpolated against the cumulative chord
distance between stations with the same monotone PCHIP the body loft
uses. The tangent is the exact derivative of that curve. The lateral axis
starts horizontal and perpendicular to the first tangent, signed toward
+X. It is then parallel-transported along the curve (rotation-minimising,
double reflection), and roll turns it about the tangent. Up is
`tangent x lateral`. A trunk that stays in the YZ plane with no roll keeps
lateral exactly +X, the version 1 frame.

Transport has no twist of its own. A bend in a horizontal plane keeps up
vertical. A bend that rises and turns at once carries a small twist, as
any untwisted strip would, so a dorsal mount can lean. Set `roll` on the
station to stand it up again.

## Mounts on a bent trunk

`bind`, `theta` and `depth` work as before, measured in the transported
frame. The side sign of a pair mirrors the local lateral axis, so a right
instance sits at the mirror of the left across the trunk's own midplane.
`left`/`right` and `dorsal`/`ventral` pick the extent on the side a mount
faces.
`surface RECIPE X Y Z` inverts the same section model, exponent
included, so the `bind`, `theta` and `depth` it returns remount at the
queried point.

Spine-mounted limbs and procedural parts (`prims`, `blob`,
`profile_head`) follow the mount frame. They are built as before, with x
outward, y up and z forward, and then turned so those axes land on the
frame's lateral, up and tangent. `rootOffset` and part `offset` are read
in the same frame. Set `"frame": "world"` in the mount to keep version 1
world-aligned construction. Library parts already orient from the frame's
normal and tangent.

`rig edit --delta` stays a world displacement. On a turned limb it is
written back into the mount frame, and `--mirror` gives the other side
the delta reflected across the mount's lateral axis. `rig edit` and
`rig fit` move a station in `x` as well as `y` and `z`.

## Migrate a recipe

```sh
python3 pf.py rust migrate RECIPE.json --to 2 --out NEW.json
```

Migration writes a new file and leaves the source untouched. The report
lists:

- `applied`: each previously ignored field the new file now honours, by
  JSON Pointer.
- `pinned`: each limb or procedural part whose mount frame is turned from
  the world axes. Migration writes `"frame": "world"` there so it keeps
  its version 1 orientation. Remove the pin to let the attachment follow
  the trunk.
- `moved`: each bone whose layout position changes, with its delta.
  Version 1 placed mounts on straight lines between stations, while
  version 2 places them on the curve the body loft already uses. On a
  sloped trunk this can move mounts by a few millimetres.

Migration refuses a recipe that version 2 would reject, such as an
unknown top-level field or an explicit zero radius, and points at the
field. Migrating a version 2 recipe returns it unchanged.

## Inspect the frame

`describe RECIPE` and `rig inspect RECIPE --out DIR` report `frames`:

- each station's centre, tangent, lateral, up and section, by ID and arc
  fraction `u`
- 21 even samples
- each spine mount's point and outward normal, per side
- `axialLength` (the chord length that `u` and bind fractions use),
  `sampledLength` along the centreline, and the projected `forwardSpan`,
  `lateralSpan` and `verticalSpan`

Measure a bent trunk's reference proportions against the projected span
you can see, not the axial length.

`rig inspect` also writes `spine.png`: front, side and top clay views with
the centreline, station IDs, local axes (orange lateral, teal up, ink
tangent), the section at each station and the mount normals.

## Not covered yet

Each item has a destination in the roadmap's
[phase 2 deferrals](../../docs/construction-roadmap.md#phase-2).

- Motion strokes, outward and clearance directions still use world X per
  side (phase 7).

Phase 4 added [closed section contours](#closed-section-contours).
Phase 3 closed two earlier items. Library tips, `on` and `onLimb` children
and capability frames now mirror across the mount's lateral axis
([joint trees](skeleton.md#version-2-trunk-frames-and-library-parts)). Unknown
nested fields are covered in [strict nested fields](#strict-nested-fields).

## Strict nested fields

A version 2 recipe also rejects, with `recipe.unknownField` at the full
pointer and before writing anything, an unknown key in any of these:

- a limb, its `mount` or its `tip`, or a part or its `mount`;
- `blob` params;
- native limb params, checked against the generator's catalog card;
- library tip and library part params, checked against the part's card plus
  `size`, `blend` and `tone`;
- `prims` part and tip params, and each prims shape (a `prims` part may also
  carry `joints`);
- `paw_digitigrade` tip params (`size`, `dewclaw`);
- authored joints and their constraints.

A version 1 recipe keeps the outcome it always had. Library and prims params
already refused unknown keys and now say where. Other unknown nested keys
load with a `recipe.ignoredField` warning at the same pointer.

Not inventoried yet: `body.params`, `motion`, `skin`, `anatomy`,
`expectations` and `rig`, and the inside of a catalog control's own value.
The roadmap tracks them as a phase 3 deferral.
