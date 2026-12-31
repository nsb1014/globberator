# Thin pieces and rows

A plate is rigid. A row creates instances of a part.

```json
{"uid": "scale", "part": "prims", "orient": "flush", "mirror": true, "inset": 0.008,
 "mount": {"bind": ["neck", "tail", 0], "theta": 60},
 "params": {"pitch": -72, "shapes": [{"type": "plate", "length": 0.05, "width": 0.05, "cup": 40}]},
 "row": {"count": 18, "to": [
   {"t": 0.5, "params": {"shapes": [{"length": 0.13, "width": 0.13}]}},
   {"t": 1, "mount": {"bind": ["neck", "tail", 1]}, "params": {"shapes": [{"length": 0.04, "width": 0.04}]}}]}}
```

## Plates

A plate has its own mesh, can be thinner than a voxel and follows one bone without bending.

| field | meaning/default |
| --- | --- |
| length,width | required Y/X |
| thickness | Z=.06 width |
| outline | [along, width fraction] both [0,1]; blunt leaf; more points smoother |
| bend,cup | curl length/width toward Z in degrees, no stretch |
| segments | along/across [8,4] |
| center,pitch,yaw,roll,tone,bone,hinge | ordinary shape fields |

params.joint:true gives a bone named after the part. Clips can animate it, with extra export and check cost.

## Rows

The authored piece is first. Set `to` to the final numbers or stops with t in [0,1]. Interpolation is linear; omitted values remain unchanged. Numeric fields must exist in the first item (e.g. yaw:0). at moves along the limb in equal bone shares, mount.bind[2] along the trunk, and mount.theta around it. A row has at most 200 pieces named scale_1, etc. Clips, on and part:scale_4 address individuals; part:scale frames the whole row. connect by row UID covers all pieces.

## Make a row less even

```json
{"uid": "whisker", "part": "prims", "at": 0.2,
 "params": {"joint": true, "yaw": 0, "dynamics": {"freq": 3, "damping": 0.3}, "shapes": [{"type": "plate", "length": 0.12, "width": 0.004}]},
 "row": {"count": 12, "to": {"at": 0.8}, "seed": 2, "clump": {"size": 3, "by": 0.5},
         "vary": {"params": {"yaw": 9, "shapes": [{"length": 0.03}], "dynamics": {"freq": 0.8}}}}}
```

vary gives a random offset in either direction, using the same structure as to; 0 leaves it unchanged. clump.size sets group size. clump.by ranges from 0 to 0.9 (default 0.5) and gathers every interpolated to field. A spatial clump needs at or mount movement. seed makes variation deterministic. joint with dynamics.freq changes spring response, not timing (the stiffer end responds first). There is no motion without a stimulus; keys give exact timing. Mirrored rows share variation; separate mirror:false rows allow asymmetry.

## Seat them well

flush follows the clay slope; surface may sink as the body narrows. inset seats the root. native follows the trunk ([orient](creature-assembly.md#seat-a-part-on-the-surface)). `check --only pieces` reports a buried warning, never a failure, for entirely hidden pieces except those that emerge in clips.

## Keep overlapping pieces in order

```json
{"uid": "primary", "part": "prims", "row": {"count": 10, "to": {"at": 0.95}},
 "layer": {"next": "over"},
 "params": {"joint": true, "pitch": 90, "shapes": [{"type": "plate", "length": 0.4, "width": 0.06}]}}
```

layer.next puts a piece over or under the previous piece; over names a UID or list. gap defaults to 0.1 voxel in model units. tilt ranges from 0 to 60 degrees and requires next; omission computes the minimum lean. Over means outward on the body, otherwise the facing side. At rest, side-by-side pieces lean about their length and sequential pieces lean across it; remaining touching pieces lift. Clips require joint:true. Sequential pieces open at their roots and others lift in advance. Pieces without a bone are ordered only at rest. Held pieces and those carrying grips stay fixed. The report lists held pieces and cuts. Only rigid plates or kept one-bone meshes are supported; use a [membrane](volumes-and-membranes.md#membranes) for flexibility.

The layers report gives tilt, restLift, cutting and the worst clip, time and depth. Cuts under a quarter voxel are ignored. steep counts crossings over 60 degrees, which have no measured depth or correction. Clips report opens in degrees and lifts. Cutting is advisory. Large lifts indicate crowding; fewer, narrower or flatter pieces may reduce it but change coverage or shape. One plate per piece is the independently layered unit. Stacked plates lift the whole row; a separate over row can layer covering pieces (such as feathers) independently.
