# Put right the skin that a pose spoils

`globberator motion mend RECIPE --clip fold --bone hind_1_L --out DIR`; candidate editable [shape](shapes.md), input/rest anatomy/joints unchanged. Inspect ops with [try](try.md), apply to accept.

## Ask first if it is the right tool

Wrong pose/limit: edit/[clear](clear.md); small-bend pinch: [weights](rig-controls.md)/pivot/rest geometry; general belly: [soft](soft.md). Report `first` identifies exceeded limits (shape only hides).

## A joint, or two parts

--bone fits furthest bend (others rest), rest-relative incl bent rest; follow in all clips mirrored if possible, tests and restricts harmful clips/sides via plays. --between measures contact keys/midpoints preserving seat, clip-specific track ease 0.25s; regenerate after motion edit.

## Keep the form of a shoulder or hip

--form (or bone fallback) reconstructs clay contour at bend, slides skin not joint/rest width. offClay visible vs clay at deg; turnedAway crease-facing share ≤0.1; unevenDeg worst tenth normal variation; leaves crease/inside/fused share left to bones (high infeasible). Fit after mount/radii/blend; regenerate if changed. Chain roots/joints only (no trunk/multi-surface at joint, unrelated separate fine); glided root retained.

## Options

`globberator help motion mend`: --between A,B or --bone BONE, --form, time interval, shapes 1–6 default3, --id default mend_+bone/parts, --voxel working clay.

## Read the result

before/after worst time from rebuilt candidate. Healthy references, not guarantees:

| Field | Meaning (healthy) |
|---|---|
| pressedTo | Retained area (>0.5) |
| pulledTo | Length multiplier (<1.7) |
| intoM | Depth m (0); form excludes worst hundredth/held skin |
| deepestM | Worst point depth m incl held (0); actual pair depth touch |
| turnedOver | Folded share (0) |
| volume | Remaining volume (0.9–1.08) |

plays/narrowed/otherSide: usable clips/restriction/separate opposite fit; checked incl soft recovery, >160 distributed (of total), brief faults missed; not = motion.include exclusions, new/edited clips + export LODs untested. foldsDeeper worsening join; formToo flattened sound skin. holdsTo/pastIt saturation/max bend before/after; stopped/because/before/after/offClay first bad fit/metrics; manual shape may work; held bend clip measured angle. heldBack contact protected; stillInto residual; flattened weak weights; offM/betweenM/elsewhereM fit/inter-shape/other movement error.

fits:false no acceptable compact shape, nothing written; worseAt/because reason, next alternatives; rejects measured new pinch/stretch/fold/penetration, not all-skin assurance.

## Edit it

```json
"shapes":{"mend_hind_1_1":{"mend":{"clip":"fold","bone":"hind_1_L"},"pair":true,"follow":{"bones":["hind_1"],"by":[42,-1,-8]},"moves":{"reach":0.054,"at":[[0.17,0.46,-0.41,0.004,0.01,0.012]]}}}
```

Same purpose tagged mend regenerated incl manual edits; remove tag to own; unrelated/untagged not replaced, --id second. [Edit places](shapes.md#place-by-place), by/track/delete.

## Limits

Only clay, includes other shapes, [protected](sculpting.md)/eye/claw/plate host unchanged. No anatomy detail (own shape ops). No room in tight fold → unfittable; own root fused skin hardly moves with between, possible pit (remove places).
