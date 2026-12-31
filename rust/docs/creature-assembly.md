# Assemble and inspect a creature

## Choose a body and limbs

Axial spine with optional `spine_body/profile_body`; `radial_body` omits spine, creates arm-end sockets.

```json
{"format":"globberator.recipe","name":"star",
 "body":{"part":"radial_body","params":{"arms":5,"shapes":[
   {"type":"ellipsoid","center":[0,0,0],"radii":[0.16,0.09,0.16]},
   {"type":"cone","a":[0,0,0],"b":[0,0,0.36],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[0.342,0,0.111],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[0.212,0,-0.291],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[-0.212,0,-0.291],"r":[0.08,0.035]},
   {"type":"cone","a":[0,0,0],"b":[-0.342,0,0.111],"r":[0.08,0.035]}]}},
 "motion":{"clips":{"still":{"length":1,"tracks":{}}}}}
```

`arms`: 2–64 evenly spaced; arm0 forward (2 arms left/right); names arm_0 etc. for sockets and bones, override `armName`. `rigid:true`: one bone. No inferred action; axial supports need spine. `describe RECIPE`: positions/owners. `mount.socket` attaches part/limb; `mirror:false` single site. Chain follows own hierarchy: `segments,radii,tip`; [tip](tips-and-hinges.md) null removes.

## Try a change on both sides

`globberator rig resolve walker.json` → revision, then:

```sh
globberator rig resolve walker.json --limb fore --tip hoof --revision REVISION --out hoof.json
```

Without --out previews both sides; --tip TIP.json custom shapes. [Topology edits](topology-edits.md), [support schedules](walks.md#coordinate-a-walk-to-the-body).

## Seat a part on the surface

`orient` on prims: y outward; z per mode:

| mode | z |
| --- | --- |
| surface | body direction |
| face | up |
| forward | outward |
| native | mount axes |
| flush | body direction following actual clay slope |

`inset`: sink depth, recipe units. `describe --examples`: horn, ear, hinge jaw.

## See how a part sits in its host

```sh
globberator mount review RECIPE UID[,UID...] --out DIR [--plane x=0.0] [--voxel V]
```

- `seating`: independent shell only, seatedAreaFraction/depth; adjust inset.
- `tip`: angles to surface, ground, midline (degrees); adjust params.pitch; fused surface angle approximate.
- section_PLANE.png: grey host, blue sunk, orange remainder. Preview `changedAttachments`: seats moved by host edit.
