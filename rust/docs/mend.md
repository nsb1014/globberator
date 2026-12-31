# Put right the skin that a pose spoils

`motion mend` generates editable [corrective shapes](shapes.md) for volume loss, pinch or intersecting skin; authored joint transforms, rest anatomy and input stay unchanged (unlike [clear](clear.md)).

```sh
globberator motion mend RECIPE --clip fold --bone hind_1_L --out DIR
globberator motion mend RECIPE --clip press --between fin_L,body --out DIR
globberator try RECIPE DIR/ops.json --clip fold --compare
globberator apply RECIPE DIR/ops.json
```

## Ask first if it is the right tool

Wrong pose/limits → clip or [clear](clear.md); small-bend pinch → [weights](rig-controls.md), pivot/rest geometry; general soft belly → [soft](soft.md); joint skin → `--bone`; lost form → `--form`; clip-specific press → `--between`. `first` reports a joint past limit; a shape would hide it.

## A joint, or two parts

- `--bone`: furthest bend with other joints at rest; `follow` shape for all clips, mirrored if possible. Checks other clips/sides, restricts harmful use (`plays`). Angle rest-relative, including bent rest.
- `--between`: overlapping keys/midpoints, built seat depth preserved. Clip-specific shape track eases 0.25 s around contact; regenerate on motion edit.

## Keep the form of a shoulder or hip

Reconstruct clay contour at that bend, slide existing skin over it; no joint movement/rest widening.

```sh
globberator motion mend RECIPE --clip hang --bone arm_0_L --form --out DIR
```

- `--bone` may fall back to reconstruction; `--form` requests directly.
- `offClay`: visible skin vs reconstructed clay at `deg`; `turnedAway`: share facing crease (max 0.1); `unevenDeg`: worst tenth normal variation.
- `leaves`: share in crease/other skin/fused join left to bones; high can mean infeasible pose.
- Set mount/radii/blend first; regenerate after changes. Supports `chain` root/joints, not trunk joints or multi-surface skin at joint. Unrelated separate surfaces fine; glided root stays placed.

## Options

| Option | Meaning |
| --- | --- |
| `--form` | Only preserve built form |
| `--from S`, `--to S` | Clip interval |
| `--shapes N` | Max 1–6; default 3 |
| `--id NAME` | Default `mend_` + bone/parts |
| `--voxel V` | Working clay voxel |

## Read the result

`before`/`after`: worst time, read from rebuilt candidate.

| Metric | Healthy reference (not guarantee) | Meaning |
| --- | --- | --- |
| `pressedTo` | >0.5 | Most compressed area's retained share |
| `pulledTo` | <1.7 | Greatest length multiplier |
| `intoM` | 0 | Depth into other skin, m; form excludes worst hundredth and held skin |
| `deepestM` | 0 | Worst single point, held or not; part overlap needs motion touch |
| `turnedOver` | 0 | Folded-over share |
| `volume` | 0.9–1.08 | Volume remaining around joint |

- `plays`, `narrowed`, `otherSide`: permitted clips, restriction reason, separate opposite-side fit needed.
- `checked`: clips/sample counts incl soft recovery. >160 samples distributed (`of` total), may miss brief faults; `not`: motion.include exclusions. New/changed clips and actual export LODs untested.
- `foldsDeeper`: worsened join fold; `formToo`: sound skin, flattened contour (form may help).
- `holdsTo`, `pastIt`: saturation/max bend before/after; `stopped`, `because`, `before`, `after`, `offClay`: first unacceptable bend + metrics. Hand-authored shape may work; held bend `clip` is measured angle.
- `heldBack`: skin untouched to protect contact; `stillInto`: residual motion overlap; `flattened`: too little weight influence (fix weights).
- `offM`, `betweenM`, `elsewhereM`: fit, inter-shape, unwanted elsewhere movement errors.

`fits:false`: no acceptable compact shape, nothing written; `worseAt`/`because` reason, `next` alternatives. Rejects measured new pinch/stretch/fold/penetration; no all-skin guarantee.

## Edit it

```json
"shapes": {"mend_hind_1_1": {"mend": {"clip": "fold", "bone": "hind_1_L"}, "pair": true, "follow": {"bones": ["hind_1"], "by": [42, -1, -8]},
  "moves": {"reach": 0.054, "at": [[0.17, 0.46, -0.41, 0.004, 0.01, 0.012]]}}}
```

`mend` records purpose. Same command replaces it incl manual edits; remove `mend` to own it. Untagged/other clip or joint never replaced; `--id` adds another. Standard shape: [edit places](shapes.md#place-by-place), `by`, track, or delete.

## Limits

- Skin shape, not anatomy; no kneecap/tendon/fold detail (author shape `ops`).
- Includes/adds to other shapes; [protected](sculpting.md) and eye/claw/plate hosting skin unchanged.
- Clay only; tightly folded limbs with no room may be unfittable.
- `--between` own root: fused skin hardly moves; possible pit at join, remove offending places if visible.
