# Bend the trunk in three dimensions

Spine stations can move sideways, roll the cross-section and give each side
its own extent.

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

A recipe rejects unknown top-level or station fields, values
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
that meet. Nothing is written in either case.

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
lateral exactly +X.

Transport has no twist of its own. A bend in a horizontal plane keeps up
vertical. A bend that rises and turns at once carries a small twist, as
any untwisted strip would, so a dorsal mount can lean. Set `roll` on the
station to stand it up again.

## Mounts on a bent trunk

`bind`, `theta` and `depth` are measured in the transported frame. The side sign of a pair mirrors the local lateral axis, so a right
instance sits at the mirror of the left across the trunk's own midplane.
`left`/`right` and `dorsal`/`ventral` pick the extent on the side a mount
faces.
`surface RECIPE X Y Z` inverts the same section model, exponent
included, so the `bind`, `theta` and `depth` it returns remount at the
queried point.

Spine-mounted limbs and procedural parts (`prims`, `blob`,
`profile_head`) follow the mount frame. They are built with x outward,
y up and z forward, and then turned so those axes land on the
frame's lateral, up and tangent. `rootOffset` and part `offset` are read
in the same frame. Set `"frame": "world"` in the mount to keep the world
axes instead.

`rig edit --delta` stays a world displacement. On a turned limb it is
written back into the mount frame, and `--mirror` gives the other side
the delta reflected across the mount's lateral axis. `rig edit` and
`rig fit` move a station in `x` as well as `y` and `z`.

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

## Unknown nested fields

A recipe also rejects, with `recipe.unknownField` at the full
pointer and before writing anything, an unknown key in any of these:

- a limb, its `mount` or its `tip`, or a part or its `mount`;
- `blob` params;
- `prims` part and tip params, and each prims shape (a `prims` part may also
  carry `joints`);
- `paw_digitigrade` tip params (`size`, `dewclaw`);
- authored joints and their constraints;
- `clay`, `scale`, `sockets`, `body.params`, `motion`, `skin`, `anatomy`, `expectations` and `rig`,
  though not at every depth.
