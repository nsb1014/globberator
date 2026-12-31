# Assemble and inspect a creature

Axial trunks, radial cores and [custom joint trees](skeleton.md) support limb and part attachments.

## Choose a body and limbs

Axial recipes use a spine and optional `spine_body`/`profile_body`; `radial_body` omits spine and generates arm-end sockets.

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

- `arms` is 2 to 64, evenly spaced. Arm 0 faces forward. With two arms they
  face left and right.
- Sockets and bones are `arm_0`, `arm_1` and so on. `armName` renames them.
- `rigid: true` keeps the body on one bone.
- Declare motion on the actual core hierarchy. No action is inferred from its shape.

`describe RECIPE` gives positions/owners. Attach with `mount.socket`; `mirror:false` for a single site. Chains follow their hierarchy; axial supports require a spine. Limbs take `segments`, `radii`, optional [tip](tips-and-hinges.md); `tip:null` removes it.

## Try a change on both sides

Mirrored tip swap:

```sh
globberator rig resolve walker.json
```

Copy the returned `revision` into `REVISION`:

```sh
globberator rig resolve walker.json --limb fore --tip hoof --revision REVISION --out hoof.json
```

Omit `--out` to preview both sides; `--tip TIP.json` uses custom [shapes](tips-and-hinges.md). See [topology edits](topology-edits.md) for stale tracks and [support schedules](walks.md#coordinate-a-walk-to-the-body).

## Seat a part on the surface

Add `orient` to a `prims` part to stand it on the clay. Its y axis then grows
out of the surface.

| `orient` | Its z axis |
| --- | --- |
| `surface` | Along the body |
| `face` | Kept up |
| `forward` | Out of the surface |
| `native` | The mount's own axes |
| `flush` | Along the body, following the real slope of the clay |

`inset` sinks it by a depth in recipe units. `describe --examples` has a horn,
an ear and a hinged jaw to start from.

## See how a part sits in its host

```sh
globberator mount review RECIPE UID[,UID...] --out DIR [--plane x=0.0] [--voxel V]
```

It reports two things for each part:

- **`seating`:** how much of the part is sunk in (`seatedAreaFraction`), and how deep. Only a part
  with a shell of its own (`"surface": "independent"`) has these. Change it with `inset`.
- **`tip`:** where the part points, as an angle from the host's surface, above the ground and
  away from the middle, in degrees. Change it with `params.pitch`. For a part fused with the
  clay the first angle is rough.

`section_PLANE.png`: grey host, blue sunk part, orange remainder. `changedAttachments` in the preview lists seats moved by a host edit.
