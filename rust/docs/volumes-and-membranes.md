# Volumes, membranes and anchors

Volumes carry mass along multiple joints; membranes span moving rails. Anchors follow joints without moving pivots. For capes, membranes support authored skin folding; [loose](loose.md)/[swing](swing.md) support bone motion, not general cloth simulation.

## Anchors

Volumes/membranes take anchor lists; each anchor has one kind:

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

`side` (`L`, `R`, `center`) selects the joint; mirrored features default to their own side. A centred feature naming a paired joint requires a side (`rig.ambiguousAnchor`).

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
| `caps` | Same named modes and extents as [trunk caps](trunk-frames.md#the-ends-of-the-trunk), in first-to-last anchor order. E.g. `{"start":{"mode":"taper","extent":0.02},"end":"flat"}`. Extents are recipe units | `"taper"` |
| `samples` | Sections along the path (4–256) | `24` |

A joint-anchored sweep gives a **branch profile** (width/depth along the branch); a fusiform station-to-root volume gives a **girdle**. Pivots stay fixed.

`volume.belowResolution` warns of a section thinner than a voxel, which the mesh may lose.

### Hollow a body out

`subtract` can open a cavity for something to live in, such as a neck in a shell, a
tongue in a mouth or a claw in its sheath. Cut the body with a `subtract` shape on an
ordinary `prims` part. Then build the moving piece inside from
[authored joints](skeleton.md) and volumes, which are laid out after the cut. It keeps
its own skin, and the wall stays with the body. Root it on a mass that touches the back
of the cavity so that it is not a loose piece.

Keep walls ≥2–3 voxels thick, about one voxel clearance. [Touch](touch.md) measures broad shallow intrusion and deep local patches.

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

Rest crossing rails, overturned faces or collapsed spans/anchors are refused. Clip self-crossing, overturning or closure faults report clip/time/cell in `membranes`. Intentional closure uses `folds`; `closesAt`, `folded`, `neverOpen` report timing, result and never-open clips. Model a wing open; fold with a [driver](drivers.md), rotating fingers from the wrist using `bone:` tracks.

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
