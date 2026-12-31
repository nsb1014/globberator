# Volumes, membranes and anchors

An anchored volume adds mass; a membrane is a thin skinned sheet between rails. Neither moves pivots. [Loose](loose.md) and [swing](swing.md) provide bone motion, not general cloth simulation.

## Anchors

```json
{"joint": "fin_a", "at": [0, 0, 0.01]}
{"station": "mid", "at": [0.1, 0.05, 0]}
{"socket": "keel_tip"}
{"surface": "sail", "from": {"joint": "crest"}}
```

- joint names a joint ID or bone. at uses the authored local frame, transported trunk frame, or world axes for other bones.
- station uses transported lateral, up and forward axes, taking trunk weights at that point.
- socket names a core or joint label. Z points along the normal and Y along joint up (world up for core).
- surface names an already laid-out part, limb, tree or body. It projects from the anchor and inherits owning clay weights.
The right side mirrors local X. side selects L, R or center; mirrored features default to their own side. A centered feature naming a paired joint must declare a side (rig.ambiguousAnchor). Topology edits report displacedAnchors; removal requires remap.

## Volumes

```json
{"uid": "finray", "part": "volume", "mirror": true, "params": {
  "anchors": [{"joint": "fin"}, {"joint": "fin_mid"}, {"joint": "fin_a"}],
  "width": [[0, 0.035], [0.5, 0.024], [1, 0.016]],
  "depth": [[0, 0.022], [1, 0.016]],
  "bulge": [{"at": 0.3, "amount": 0.01, "toward": "up"}],
  "blend": 0.01}}
```

| param | meaning/default |
| --- | --- |
| anchors | ≥2 ordered required |
| shape | swept default constant ends, fusiform narrows ends |
| width,depth | section half-extents scalar or [[t,value],...] t increasing 0–1; .03/depth=width |
| taper | fusiform exponent=1 |
| bulge | at 0–1, amount, spread .01–1/.25, toward up/down/out/in |
| blend | smooth union radius=0 |
| order | late layout=0, ties recipe order |
| region | UID default + side suffix |
| tone | clay default |
| subtract | false carve instead |
| caps | [trunk caps](trunk-frames.md#the-ends-of-the-trunk), anchor order, recipe units; taper default |
| samples | 4–256 sections, 24 |

A joint-anchored sweep gives a branch profile. A fusiform volume from station to branch root gives a girdle. Joints remain fixed. volume.belowResolution warns when a section is thinner than a voxel.

### Hollow a body out

Subtract on prims forms a cavity. Authored joints and volumes laid out after the cut have their own moving skin; the wall stays with the body. A root at the cavity back provides a pivot there; other placements change the moving mass's path. Walls two to three voxels thick and about one voxel clearance are sampling guidelines, not a guarantee of a gap. [Touch](touch.md) detects broad shallow and deep local intrusion.

## Membranes

A membrane has its own thin mesh spanning and following both anchor rails. Anchor columns preserve corners.

```json
{"uid": "web", "part": "membrane", "mirror": true, "params": {
  "thickness": 0.006, "edge": 0.01, "columns": 10, "rows": 5,
  "rails": [
    [{"joint": "fin_mid", "at": [0.02, 0, 0.012]}, {"joint": "fin_a"}, {"joint": "fin_a_tip"}],
    [{"joint": "fin_mid", "at": [0.02, 0, -0.012]}, {"joint": "fin_b"}, {"joint": "fin_b_tip"}]]}}
```

| param | meaning/default |
| --- | --- |
| rails | 2 anchor lists root→free end |
| thickness | .004 |
| edge | free end-edge thickness=thickness |
| columns,rows | along/across grid=12,6 |
| billow | normal bow/span −.5… .5, 0 |
| support | middle share nearest common ancestor bone 0–1 fading to rail zero; .75 or 0 folds, reduces bow with opposing branches |
| folds | false; intentional closing |
| closed | false; ring/collar/frill |
| tone | clay default |

A ring needs at least three anchors per rail, ordered in the same direction, without repeating the first. A midline ring uses mirror:false. A hollow moving-piece sleeve has one rail at the opening and one on the piece; folds lets it turn inside out. Crossing, overturning or collapsed rest rails, faces or anchors are refused. Clip crossing, overturning or closure is a fault reported with clip, time and cell. folds reports closesAt, folded and neverOpen. membrane.rootGap means a rail detached, often because paint assigned it to the wrong bone. There is no connect setting because the rails define the connection.

## Sockets on authored joints

```json
{"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008, "socket": "claw", "facing": [0.08, 0, 0.03]}
```

A joint's socket label supports attach --socket and swapTip. mount.socket parents each feature to the named socket joint on its own side, with local mirroring. offset uses joint axes. facing uses its own axes, with Y up. A tip-kind label accepts only the corresponding tip; other labels accept any part.

## Sculpting what they build

[Sculpt](sculpting.md) uses the same anchors. sculpt.protect {"membrane":UID} protects seated rails.
