# Assemble and inspect a creature

For a new animal, [choose the body and joint layout](designing-a-creature.md)
before fitting tips.

## Try a change on both sides

```sh
globberator rig resolve walker.json > original.json
rev=$(python3 -c 'import json; print(json.load(open("original.json"))["revision"])')
globberator rig resolve walker.json --limb fore --tip hoof --revision "$rev" --out hoof.json
globberator motion plan hoof.json --clips walk
globberator check hoof.json --out game
```

Omit `--out` to preview. Both sides change together. Look at the bones that go, where the
feet touch and the rebuilt clips.

`--tip` also takes a JSON file with [your own shapes](tips-and-hinges.md).
See [topology edits](topology-edits.md) to add a pair, replace the body
or repair stale tracks in one preview. Use [explicit support coordination](walks.md#coordinate-a-walk-to-the-body)
to compare new support schedules after each edit.

## Choose a body and limbs

An axial recipe uses a spine and optional `spine_body` or `profile_body`.
For a star, jelly or disc, omit the spine and use `radial_body`. You write its
shapes, and it finds a socket at the end of each arm.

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

Use `describe RECIPE` for positions and owners. Set `mount.socket` on an
attached limb or part. Use `mirror:false` for a single site. Attached chains follow their declared hierarchy. Axial support coordination requires a spine.

Limbs are joint chains: `segments`, `radii` and an optional
[tip](tips-and-hinges.md). An explicit `tip:null` removes the tip.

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

`section_PLANE.png` is a cut through the seat, with the host in grey, the sunk part in blue and
the rest in orange. Change one thing, run it again and compare.

After an edit to the host, look at `changedAttachments` in the preview. It lists the parts whose
seat moved.
