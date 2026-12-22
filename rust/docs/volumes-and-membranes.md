# Volumes, membranes and anchors

Version 2 recipes can shape masses and thin spans that hang from the
skeleton. Both are parts with `"part":
"volume"` or `"part": "membrane"`. They are laid out after every bone and
joint, so they can follow an authored branch. Each one keeps its own export
region, so the build can check it on every LOD.

## Anchors

An anchor is a point that a feature hangs from. Volumes and membranes take
lists of anchors. Give each anchor one of four kinds:

```json
{"joint": "fin_a", "at": [0, 0, 0.01]}
{"station": "mid", "at": [0.1, 0.05, 0]}
{"socket": "keel_tip"}
{"surface": "sail", "from": {"joint": "crest"}}
```

- `joint` names an authored joint (by `id`) or any bone. `at` is in the
  joint's local axes. An authored joint uses its own frame and a trunk bone
  its transported frame. Other bones use world axes. On a right copy, x is
  mirrored in every frame, so the right anchor is the left's local mirror.
- `station` names a trunk station. `at` is (lateral, up, forward) in its
  transported frame, with lateral mirrored on the right. The anchor takes
  the trunk's weights at that point.
- `socket` names a core socket or an authored joint's `socket`. `at` is in
  a frame whose z is the socket normal and whose y is the joint's up (world
  up for a core socket), with x mirrored on the right.
- `surface` names a part, limb, authored tree or `body` laid out before this
  feature. It projects the `from` anchor onto that surface and takes the
  weights of the clay that owns the point.

`side` (`L`, `R` or `center`) picks a side. Without it, a mirrored feature
uses its own side's joint. A centred feature that names a paired joint
fails with `rig.ambiguousAnchor`, because it must choose a side.

Anchors resolve against bones before any mesh is built. Each anchor keeps
its structural support (the bone it follows) separate from its skin
influences. Features anchored on another feature's surface are laid out
after it. A loop is refused.

Topology edits treat anchors as live references: a membrane's
`params.rails` and a volume's `params.anchors`, in both the direct
(`{"joint": ...}`) and the projected (`{"from": {"joint": ...}}`) form. A
`rig resolve --ops` preview lists `displacedAnchors`, the anchors a host edit
moves. Each entry names its `membrane` or `volume`, the anchor's pointer and
the distance it moved. The preview's `reach.attachments.anchored` lists the
anchors on the edited joints. Removing a joint that an anchor names fails
with `rig.unknownAnchor` at the anchor's pointer, and nothing is written,
unless the op carries a `remap`. With a `remap`, the anchor follows the
joint.

## Volumes

A volume sweeps a section along its anchors, from the first anchor to the
last:

```json
{"uid": "finray", "part": "volume", "mirror": true, "params": {
  "anchors": [{"joint": "fin"}, {"joint": "fin_mid"}, {"joint": "fin_a"}],
  "width": [[0, 0.035], [0.5, 0.024], [1, 0.016]],
  "depth": [[0, 0.022], [1, 0.016]],
  "bulge": [{"at": 0.3, "amount": 0.01, "toward": "up"}],
  "blend": 0.01}}
```

| Param | Meaning | Default |
| --- | --- | --- |
| `anchors` | Two or more anchors, in order along the path | required |
| `shape` | `swept`: the section holds its size to the ends. `fusiform`: a spindle that narrows to both ends | `swept` |
| `width`, `depth` | Half-extents of the section: one number, or `[[t, value], ...]` sampled along the path with `t` rising from 0 to 1 | `0.03`; `depth` defaults to `width` |
| `taper` | Exponent of the fusiform narrowing | `1` |
| `bulge` | Bumps on one side of the section: `at` (0–1), `amount`, `spread` (0.01–1, default 0.25) and `toward` (`up`, `down`, `out` or `in`) | none |
| `blend` | Smooth-union radius with the clay it meets | `0` |
| `order` | Layout order among late features; ties keep recipe order | `0` |
| `region` | Export region name, with the side suffix added | the UID |
| `tone` | Clay tone | the clay default |
| `subtract` | Carve the volume out instead of adding it | `false` |
| `caps` | Round the ends; `false` leaves them flat | `true` |
| `samples` | Sections along the path (4–256) | `24` |

Use a joint-anchored swept volume for a **branch profile**: a sampled width
and depth along an authored branch. Use a fusiform volume from a station
anchor to the branch root for a **girdle**. A mirrored volume builds the
right side as the local mirror of the left across its mount's lateral
axis, so it stays mirrored on a bent trunk and follows a station move with
the joints. Two volumes that add or remove mass, such as a belly, leave
every joint transform unchanged. Use them to make lean and heavy variants
of one rig.

Errors stop the build at the field's pointer and write nothing:

- `recipe.invalidField` for fewer than two anchors, an unknown shape, a
  profile whose `t` does not rise, or a bulge `toward` that is not a side;
- `recipe.unknownField` for an unknown param;
- `volume.collapsedPath` when consecutive anchors coincide.

A section smaller than the clay voxel still builds. It warns with
`volume.belowResolution` at the profile's pointer, because the mesh may
lose it.

### Hollow a body out

`subtract` can open a cavity for something to live in, such as a neck in a shell, a
tongue in a mouth or a claw in its sheath. Cut the body with a `subtract` shape on an
ordinary `prims` part. Then build the moving piece inside from
[authored joints](skeleton.md) and volumes, which are laid out after the cut. It keeps
its own skin, and the wall stays with the body. Root it on a mass that touches the back
of the cavity so that it is not a loose piece.

Leave the walls at least two or three voxels thick and the piece about a voxel of
room. `check` doesn't report contact shallower than one voxel.

## Membranes

A membrane bridges two ordered rails of anchors with a patch grid. It is
kept as its own thin mesh, so voxel fusion cannot erase it:

```json
{"uid": "web", "part": "membrane", "mirror": true, "params": {
  "thickness": 0.006, "edge": 0.01, "columns": 10, "rows": 5,
  "rails": [
    [{"joint": "fin_mid", "at": [0.02, 0, 0.012]}, {"joint": "fin_a"}, {"joint": "fin_a_tip"}],
    [{"joint": "fin_mid", "at": [0.02, 0, -0.012]}, {"joint": "fin_b"}, {"joint": "fin_b_tip"}]]}}
```

| Param | Meaning | Default |
| --- | --- | --- |
| `rails` | Two rails, each a list of anchors from the root to the free end | required |
| `thickness` | Sheet thickness | `0.004` |
| `edge` | Thickness at the two free edges that join the rails' ends, for edge support | `thickness` |
| `columns`, `rows` | Grid cells along and across the rails | `12`, `6` |
| `billow` | Bow of each span along the patch normal, as a fraction of the span (−0.5 to 0.5) | `0` |
| `support` | Share of the skin the rails' nearest common ancestor bone takes at the middle row, falling to zero on each rail (0–1). It stops the middle bowing when the branches turn opposite ways | `0.75`, or `0` with `folds` |
| `folds` | `true` for a sheet that closes up in a clip, such as a folded wing or a fan | `false` |
| `closed` | `true` for a ring, such as a collar, a frill or loose neck skin | `false` |
| `tone` | Clay tone | the clay default |

A ring needs three or more anchors on each rail, going round the same way. Don't repeat
the first anchor, and use `"mirror": false` for one on the midline. To close the gap
where a neck, tongue or claw comes out of a hollow body, put one rail on the wall of the
opening and the other on the moving piece, and set `folds`. The skin turns inside out
as the piece goes in.

Each grid point blends the weights of its two rail points, and each rail
point blends its neighbouring anchors. The weights are normalised. Each anchor gets its own
column, so corners stay sharp: a rail with more anchors than `columns` raises the number. At rest the build refuses rails that cross
(`membrane.crossedRails`), faces that invert (`membrane.invertedFace`),
spans that collapse (`membrane.collapsedSpan`) and coincident consecutive
anchors (`membrane.collapsedRail`). These fail at the rails' pointer. A
face inverts when either of the two triangles a grid cell exports turns
against the sheet's normal, not only the cell as a whole. The build then
poses the sheet at sampled times of every clip. The report's `membranes`
lists, per membrane, its anchors, the largest root gap and bow, the samples
per clip and any fault with its clip, time and grid cell.

A sheet that crosses itself, turns over or closes in a clip is a fault, unless you set
`folds`. Then each clip lists when it first closes under `closesAt`,
and what closed, crossed or turned over under `folded`, by column, time and size. Look there
if a fold looks mangled. `neverOpen` marks a clip in which no sample is free of these. It must still be open
at rest and stay on its anchors. Model a wing open and fold it with a
[driver](drivers.md), turning each finger from the wrist with a `bone:` move.

The root gap is how far each anchor, moved with its bone, sits from its rail
on the exported sheet (the grid's first or last row, as a polyline), in
metres. The grid's column spacing does not count as a gap. It is checked at rest and in every sampled
clip pose against `rootGapTolerance`, the larger of half a voxel and half
the sheet's thickness. A larger gap fails with `membrane.rootGap`, naming
the anchor's pointer, the gap, the allowance, the clip and the time. This
catches a sheet whose skin leaves its anchors, for example after paint
moves the rail weights to another bone. A
membrane carries no `connect`: its rails are its connection, and the
`connections` report lists them as `seam` rows. See
[declare how each connection must hold](rig-controls.md#declare-how-each-connection-must-hold).

## Sockets on authored joints

Give a joint tree's joint a `socket` label, and `attach --socket`
and `swapTip` can target it like a body socket:

```json
{"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008, "socket": "claw", "facing": [0.08, 0, 0.03]}
```

A part mounted with `{"socket": "claw"}` is parented to that joint on each
side. It sits at the local mirror on a bent trunk. `offset` moves it in the
joint's axes.

The socket's frame is the joint's own. It faces along `facing`, a direction
in the joint's axes (`[0, 0, 1]`, the joint's forward axis, by default), with
the joint's y as up. Where the parent sits doesn't change it, so a
world-preserving reparent keeps the part's world rest and its orientation.
This holds whether the reparent moves a joint above the socket or the
socket's own joint. The preview names the sockets the edit carries.

A label that no joint carries fails with `socket.unknown` at the mount. A
label that names a tip class, such as `hand` or `foot`, takes only a tip of
that class. Any other label takes any part. Every entry path applies this
rule: an authored mount, `attach --socket` and `swapTip`. A part that does
not fit fails with `socket.incompatible` at `/parts/N/part`.

## Sculpting what they build

To edit the clay surface locally after layout, for example a ridge on a
volume or a smoothed fin root, use a [sculpt stack](sculpting.md). Its frames
are the same anchors. `{"membrane": UID}` in `sculpt.protect` keeps a
membrane's seated rails from moving.
