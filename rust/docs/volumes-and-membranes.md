# Volumes, membranes and anchors

A volume is a mass along the skeleton, such as a muscle or a belly. A membrane is a thin
sheet between two edges, such as a web or a skin wing. Both are parts, and hang from
anchors.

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

A [topology edit](topology-edits.md) lists the anchors it moves under `displacedAnchors`. To
remove a joint that an anchor names, add a `remap`.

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
| `caps` | `"round"` intentionally rounds the ends, and `"flat"` leaves them flat. `"taper"` continues the slope of narrowing radii (widening radii use the rounded profile). `{"start":"round","end":"taper"}` sets the modes independently in anchor order; either omitted end defaults to taper. Use `{"start":{"mode":"taper","extent":0.02},"end":"flat"}` for an explicit axial extension in recipe units (0 leaves the anchor end flat); same `{mode,extent}` for both ends. Omit extent for automatic mode; positive extent with flat is invalid. Use named modes, not booleans | `"taper"` |
| `samples` | Sections along the path (4–256) | `24` |

Use a joint-anchored swept volume for a **branch profile**: a sampled width
and depth along an authored branch. Use a fusiform volume from a station
anchor to the branch root for a **girdle**. Volumes never move a joint, so use them to make
lean and heavy versions of one rig.

`volume.belowResolution` warns of a section thinner than a voxel, which the mesh may lose.

### Hollow a body out

`subtract` can open a cavity for something to live in, such as a neck in a shell, a
tongue in a mouth or a claw in its sheath. Cut the body with a `subtract` shape on an
ordinary `prims` part. Then build the moving piece inside from
[authored joints](skeleton.md) and volumes, which are laid out after the cut. It keeps
its own skin, and the wall stays with the body. Root it on a mass that touches the back
of the cavity so that it is not a loose piece.

Leave the walls at least two or three voxels thick and the piece about a voxel of
room. `check` reports confirmed clipping with a median depth of at least the smaller of one voxel or 1% of creature height, grouped by part pair. Broad, sustained clipping can be an advisory warning even when shallow. Persistent penetration between distinct parts without a shared resting mesh edge warrants a warning at a smaller affected area (0.5% rather than 10% of either part’s rest surface). Deep bone-local patches remain visible even within a much wider shallow overlap.

## Membranes

A membrane spans two rails of anchors. It has a thin mesh of its own, which clay can't
swallow:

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

The skin follows both rails. Each anchor has its own column, so corners stay sharp.

At rest the build refuses rails that cross, faces that turn over, and spans or anchors that
fall together. In a clip, a sheet that crosses itself, turns over or closes is a fault,
with its clip, time and grid cell in the report's `membranes`. Set `folds` when it is meant
to close. Then `closesAt` says when it does and `folded` what happened. Look there if a fold
looks mangled. `neverOpen` marks a clip that never shows it open. Model a wing open and fold
it with a [driver](drivers.md), turning each finger from the wrist with a `bone:` move.

`membrane.rootGap` means that the sheet came off an anchor, usually because skin paint
gave the rail to another bone. Its rails are its connection, so a membrane takes no
[`connect`](rig-controls.md#declare-how-each-connection-must-hold).

## Sockets on authored joints

Give a joint tree's joint a `socket` label, and `attach --socket`
and `swapTip` can target it like a body socket:

```json
{"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008, "socket": "claw", "facing": [0.08, 0, 0.03]}
```

A part mounted with `{"socket": "claw"}` is parented to that joint on each
side. It sits at the local mirror on a bent trunk. `offset` moves it in the
joint's axes.

The part faces along `facing`, in the joint's own axes, with the joint's y as up. A label
that names a kind of tip, such as `hand` or `foot`, takes only that kind. Any other label
takes any part.

## Sculpting what they build

To add a ridge to a volume or smooth a fin's root, use a [sculpt stack](sculpting.md). It
takes the same anchors. `{"membrane": UID}` in `sculpt.protect` keeps a membrane's rails in
place.
