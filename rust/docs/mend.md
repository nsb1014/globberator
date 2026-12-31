# Put right the skin that a pose spoils

`globberator motion mend RECIPE --clip fold --bone hind_1_L --out DIR` produces a candidate editable [shape](shapes.md). The input, rest anatomy and joints stay unchanged. Inspect the ops with [try](try.md); apply to accept.

## Ask first if it is the right tool

| Problem | Control |
|---|---|
| Wrong pose or exceeded limit | Edit motion or [clear](clear.md). |
| Pinch at a small bend | [Weights](rig-controls.md), pivot or rest geometry. |
| General soft belly | [soft](soft.md). |

Report `first` identifies exceeded limits; a shape only hides them.

## A joint, or two parts

`--bone` fits the furthest bend with other joints at rest. The bend is relative to rest, including a bent rest pose. The follow shape applies across clips and mirrors if possible. It tests other clips and sides, restricting harmful use through `plays`.

`--between` measures contact at keys and midpoints while preserving seat depth. A clip-specific track eases over 0.25 seconds; regenerate after editing motion.

## Keep the form of a shoulder or hip

`--form` (also a possible bone fallback) reconstructs the clay contour at the bend and slides the skin over it, without moving joints or changing rest width.

- `offClay` measures visible skin against reconstructed clay at `deg`. `turnedAway` is the share facing the crease, at most 0.1. `unevenDeg` is the worst tenth of normal variation.
- `leaves` is the portion in a crease, inside other skin or at a fused join left to the bones. High values can mean the pose is infeasible.
- Set mount, radii and blend before fitting; regenerate on changes. Supports chain roots and joints, not trunk joints or multiple surfaces at the joint. Unrelated separate surfaces are supported. Glided roots stay placed.

## Options

`globberator help motion mend` lists `--between A,B` or `--bone BONE`, `--form`, time interval, working clay `--voxel`, `--shapes` (1–6, default 3), and `--id` (defaults to `mend_` plus bone or parts).

## Read the result

`before` and `after` describe the worst time in the rebuilt candidate. Healthy ranges are references, not guarantees.

| Field | Meaning (healthy reference) |
|---|---|
| `pressedTo` | Retained area (above 0.5). |
| `pulledTo` | Length multiplier (below 1.7). |
| `intoM` | Depth in metres (0); form excludes the worst hundredth and held skin. |
| `deepestM` | Worst point depth in metres including held skin (0); use touch for actual pair depth. |
| `turnedOver` | Folded share (0). |
| `volume` | Remaining volume (0.9–1.08). |

- `plays`, `narrowed`, `otherSide`: usable clips, restriction reason and need for a separate opposite-side fit.
- `checked` counts samples including soft recovery. Beyond 160 samples, distributed sampling is used (`of` is the total); brief faults may be missed. `not` lists motion.include exclusions. New or edited clips and exported detail levels are untested.
- `foldsDeeper`: worsening join fold. `formToo`: flattened, otherwise sound skin.
- `holdsTo`, `pastIt`: saturation bend and maximum bend before and after. `stopped`, `because`, `before`, `after`, `offClay`: first unacceptable fit and metrics. A hand-authored shape may work. For a held bend, `clip` names the measured angle.
- `heldBack`: contact-protected skin. `stillInto`: residual depth. `flattened`: weak weight influence. `offM`, `betweenM`, `elsewhereM`: fit, intermediate and unintended movement errors.

`fits:false` means no acceptable compact shape; nothing is written. `worseAt` or `because` gives the reason; `next` gives alternatives. New measured pinch, strain, fold or penetration rejects a fit. It does not assure every part of the skin is sound.

## Edit it

```json
"shapes":{"mend_hind_1_1":{"mend":{"clip":"fold","bone":"hind_1_L"},"pair":true,"follow":{"bones":["hind_1"],"by":[42,-1,-8]},"moves":{"reach":0.054,"at":[[0.17,0.46,-0.41,0.004,0.01,0.012]]}}}
```

The same purpose-tagged mend is regenerated, replacing manual edits too. Remove the tag to keep your own shape. Unrelated or untagged shapes are not replaced. Use `--id` for a second shape. [Edit places](shapes.md#place-by-place), `by` or track, or delete.

## Limits

Only clay moves; other shapes are included. [Protected](sculpting.md) and eye, claw or plate hosting skin stays unchanged. Anatomy detail needs your own shape ops. A tight fold without room may be impossible to fit. With `--between` on a limb's own root, fused skin hardly moves; it may leave a pit (remove the affected places).
