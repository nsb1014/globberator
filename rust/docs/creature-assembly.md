# Assemble and inspect a creature

## Choose a body and limbs

Axial recipes use a spine with optional `spine_body` or `profile_body`; generated limbs follow mounts and can use axial support controls. `radial_body` omits the spine and creates arm-end sockets. Custom [joint trees](skeleton.md) can branch beside generated bones; attach parts via named sockets or `prims.params.joints`. These are alternatives or combinations. The [limb example](limb-shape.md) and [authored joint example](skeleton.md#station-and-parent) show other forms; this example is radial.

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

`arms` creates 2–64 evenly spaced arms. Arm 0 faces forward, except with two arms, which face left and right. Sockets and bones use names such as arm_0; `armName` overrides them. `rigid:true` keeps one bone. No action is inferred; axial supports need a spine. `describe RECIPE` reports positions and owners. `mount.socket` attaches a part or limb; `mirror:false` selects one site. A chain follows its hierarchy and has `segments`, `radii` and `tip`. A null [tip](tips-and-hinges.md) removes it.

## Try a change on both sides

`globberator rig resolve walker.json` → revision, then:

```sh
globberator rig resolve walker.json --limb fore --tip hoof --revision REVISION --out hoof.json
```

Omit `--out` to preview both sides. `--tip TIP.json` uses custom shapes. [Topology edits](topology-edits.md), [support schedules](walks.md#coordinate-a-walk-to-the-body).

## Seat a part on the surface

For `orient` on a prims part, Y points outward and Z depends on the mode:

| mode | z |
| --- | --- |
| surface | body direction |
| face | up |
| forward | outward |
| native | mount axes |
| flush | body direction following actual clay slope |

`inset` sets sink depth in recipe units. `describe --examples` provides horn, ear and hinged-jaw examples.

## See how a part sits in its host

```sh
globberator mount review RECIPE UID[,UID...] --out DIR [--plane x=0.0] [--voxel V]
```

- `seating` reports seatedAreaFraction and depth for independent shells only; adjust inset.
- `tip` reports angles to the surface, ground and midline in degrees; adjust params.pitch. The fused surface angle is approximate.
- `section_PLANE.png` shows the host in grey, sunk part in blue and remainder in orange. Preview `changedAttachments` lists seats moved by a host edit.
