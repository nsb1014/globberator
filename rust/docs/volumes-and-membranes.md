# Volumes, membranes and anchors

Anchored volume mass; membrane thin skinned sheet between rails. Neither moves pivots. [loose](loose.md)/[swing](swing.md) bone motion, not general cloth.

## Anchors

```json
{"joint": "fin_a", "at": [0, 0, 0.01]}
{"station": "mid", "at": [0.1, 0.05, 0]}
{"socket": "keel_tip"}
{"surface": "sail", "from": {"joint": "crest"}}
```

- joint ID/bone: at local authored frame, transported trunk, world axes other bones.
- station: at lateral/up/forward, transported; trunk weights at point.
- socket core/joint label: z normal, y joint up (core world up).
- surface part/limb/tree/body already laid out: projects from anchor, inherits owning clay weights.
Right mirrors local X. side L/R/center, mirrored default own side; centered paired joint needs side (rig.ambiguousAnchor). Topology displacedAnchors; removal needs remap.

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

Joint-anchored sweep branch profile; fusiform station→branch root girdle; fixed joints. volume.belowResolution warns <voxel section.

### Hollow a body out

Cavity: subtract on prims; authored joints+volumes laid after cut, own moving skin/wall body. Root mass touches cavity back. Walls ≥2–3 voxels, ~1 voxel clearance. [Touch](touch.md) detects shallow broad/deep local intrusion.

## Membranes

Own thin mesh spans two anchor rails, follows both; anchor columns preserve corners.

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

Ring ≥3 anchors per rail, same direction, no repeated first; midline mirror:false. Hollow moving piece sleeve: rail on opening and piece, folds turns inside out. Rest crossing/overturned/collapsed rails/faces/anchors refused; clip crossing/turnover/closure fault with clip/time/cell. folds reports closesAt/folded/neverOpen. membrane.rootGap: rail detached (often paint to wrong bone); no connect (rails connection).

## Sockets on authored joints

```json
{"id": "fin_a_tip", "parent": "fin_a", "at": [0.08, 0, 0.03], "radius": 0.008, "socket": "claw", "facing": [0.08, 0, 0.03]}
```

joint socket label supports attach --socket/swapTip. mount.socket parents each side/local mirror; offset joint axes. facing own axes, y up. Tip-kind label accepts only corresponding tip, other labels any part.

## Sculpting what they build

[sculpt](sculpting.md) same anchors; sculpt.protect {"membrane":UID} protects seated rails.
