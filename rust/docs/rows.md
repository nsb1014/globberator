# Thin pieces and rows

Rigid plate; row instances parts.

```json
{"uid": "scale", "part": "prims", "orient": "flush", "mirror": true, "inset": 0.008,
 "mount": {"bind": ["neck", "tail", 0], "theta": 60},
 "params": {"pitch": -72, "shapes": [{"type": "plate", "length": 0.05, "width": 0.05, "cup": 40}]},
 "row": {"count": 18, "to": [
   {"t": 0.5, "params": {"shapes": [{"length": 0.13, "width": 0.13}]}},
   {"t": 1, "mount": {"bind": ["neck", "tail", 1]}, "params": {"shapes": [{"length": 0.04, "width": 0.04}]}}]}}
```

## Plates

Own mesh, sub-voxel permitted, follows one bone without bending.

| field | meaning/default |
| --- | --- |
| length,width | required Y/X |
| thickness | Z=.06 width |
| outline | [along, width fraction] both [0,1]; blunt leaf; more points smoother |
| bend,cup | curl length/width toward Z in degrees, no stretch |
| segments | along/across [8,4] |
| center,pitch,yaw,roll,tone,bone,hinge | ordinary shape fields |

params.joint:true gives part-named bone (clip animatable, extra export/check cost).

## Rows

First authored piece; to final numbers or t∈[0,1] stops; linear interpolation, omitted unchanged. Numeric fields must exist in first item (e.g. yaw:0). at along limb (equal bone shares), mount.bind[2] along trunk, mount.theta around. Max 200, names scale_1 etc.; clip/on/part:scale_4 individually, part:scale whole row, connect by row UID all.

## Make a row less even

```json
{"uid": "whisker", "part": "prims", "at": 0.2,
 "params": {"joint": true, "yaw": 0, "dynamics": {"freq": 3, "damping": 0.3}, "shapes": [{"type": "plate", "length": 0.12, "width": 0.004}]},
 "row": {"count": 12, "to": {"at": 0.8}, "seed": 2, "clump": {"size": 3, "by": 0.5},
         "vary": {"params": {"yaw": 9, "shapes": [{"length": 0.03}], "dynamics": {"freq": 0.8}}}}}
```

vary: ± random offset, same shape as to, 0 unchanged. clump.size group size, clump.by 0–.9 default .5 gathers all interpolated to fields; spatial clump needs at/mount movement. seed deterministic. joint+dynamics.freq varies spring response not timing (stiffer end responds first); no motion without stimulus; exact timing via keys. Mirror shares variation; separate mirror:false rows for asymmetry.

## Seat them well

flush follows clay slope, surface may sink on narrowing; inset seats root. native follows trunk ([orient](creature-assembly.md#seat-a-part-on-the-surface)). Pieces entirely hidden except emerging in clips: check --only pieces reports buried warning, never failure.

## Keep overlapping pieces in order

```json
{"uid": "primary", "part": "prims", "row": {"count": 10, "to": {"at": 0.95}},
 "layer": {"next": "over"},
 "params": {"joint": true, "pitch": 90, "shapes": [{"type": "plate", "length": 0.4, "width": 0.06}]}}
```

layer.next over/under previous; over UID/list; gap default .1 voxel (model units); tilt 0–60° needs next, omit=minimum lean. Over=outward on body, facing side otherwise. Rest: side-by-side lean about length, sequential across; lift remaining touch. Clips: joint:true required, sequential open at root/others anticipatory lift; no bone=rest only. Held/carrying-grip pieces fixed, held list and cuts reported. Only rigid plates/kept one-bone mesh; [membrane](volumes-and-membranes.md#membranes) flexible.

Report layers: tilt/restLift/cutting, worst clip/time/depth; <.25 voxel ignored; steep >60° crossings no depth/correction. Clips opens degrees/lifts. Cutting advisory; large lift crowded → fewer/narrower/flatter pieces, one plate per piece; stacked plates lift whole row, covering feathers separate over row.
