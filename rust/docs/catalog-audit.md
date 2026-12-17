# Locked part settings audit

For the current 328-family matrix, run `pf rust catalog audit --seed 55`.
The audit checks 269 surface families on neutral hosts and all 47 tip/socket
claims across 40 tips. Each claimed class gets a mirrored reference chain.
There are 472 mirrored placements across the sampled controls for these
47 distinct claims. The 11 native terminal probes bring the placement
row count to 483. Each native terminal seats a reference tip and rejects an
incompatible tip through the actual rig layout. The matrix records applied
controls, selected geometry variants, topology choices, and the seed for four
combined control cases per family. Native limbs and cores run their control
sweeps in the actual recipe slots.

The 15 limbs and four cores also build and reimport a dense GLB at default
controls. Each export row records the action, weighted moving channels,
sampled surface displacement, and the maximum vertex discrepancy against the
in-memory reference. The flexible arm and tails use `curl`, an action selected
explicitly with `motion.include`. Its distributed bend uses the fitted chain
and returns to its initial pose. The separate `rust/tools/native_export_sweep.py`
runner builds and renders boundary and topology cases from the matrix. Pass
`--combined` to include the seeded control combinations. Behavior and fit
outside these fixtures still require measurement or visual review. Saved
evidence applies to the engine and locked library that produced it. See
[creature assembly](creature-assembly.md) for lookup.

## Original baseline

This section records the earlier baseline audit. For follow-up work, see the
[representative fit study](fit-follow-up.md) and
[native tip rigging](native-tip-rig.md).

The native evaluator ran every locked family. That is not the same as building
328 complete creatures. The two suites check the geometry and use the recipe
slot that actually consumes it; they don't insert a limb sculpt as an ornament
and count it as a working limb.

| Locked kind | Families | Native evaluation cases | Default placement exercised |
| --- | ---: | ---: | --- |
| Surface | 269 | 2,153 | 259 body sites, 9 bilateral limb sites, 1 body-plan site on a neutral proxy |
| Tip | 40 | see total below | 47 tip/socket combinations, including the native paw override |
| Limb | 15 | see total below | Authored geometry only; the chain constructor doesn't instantiate these sculpts |
| Core | 4 | see total below | Authored geometry only; the body constructors are spine_body and profile_body |

The 59 non-surface families contributed **416** evaluation cases, for **2,569**
total. This is one-control-at-a-time coverage of defaults, min/max, integer
choices, and exported topology assignments, not a Cartesian product. The
surface suite also tests 538 scaled span measurements: both published size
limits on 260 families, explicit 0.5 and 2 on nine without a published range.
Both suites check native geometry and compare exported control metadata against
the cards. A size-1 evaluator alone cannot test instance scaling.

## What the fixtures show

- Surface: 178 families had positive mesh samples both inside and outside the
  neutral host, 89 only inside, and two only outside (`antenniform_feeling_leg`,
  `suckers`). These are sampled rest positions on one host, not a proof of
  watertight attachment or a judgment of fit on the species. Native
  orientation, host thickness, site, and clay resolution all affect exposure.
- Tips: all 47 combinations had sampled overlap; 46 also had exposed material.
  On the round-cone fixture, the default `burrowing_forefoot` disappeared into
  the limb. A rest render and two cuts confirmed the effect; an explicit
  `tip.fit.length: 0.35` exposed it on that fixture. That isn't a new default.
- Seven surface assembly cases cover a dorsal shell, a hinged jaw, the same
  spine mount sized by controls and by host span, two limb-mounted features,
  and a part-on-part mount. The horn on a part host read as seated; the fine
  feather patch on a round limb was hard to distinguish even with a finer
  voxel. A bite strip showed the jaw moving where the part camera obscured it.
- Six tips were separately assembled for rest views, section plots and motion
  strips: `foot_hoof`, `paw_digitigrade`, `hand_pincer`,
  `crustacean_tail_fan`, `claws`, and `burrowing_forefoot`. The combined CLI
  fixture exercised a default spine mount, child of a part, mirrored knee
  mounts, and fitted hooves together through a six-frame walk. Beagle, moth,
  and ray each passed all five export gates; none substitutes for per-family
  visual review.
- The visible crest of `crest_dorsal` disappeared below a straight neutral
  host at the family seat. Rendering the same recipe with top-level
  `"inset": 0` brought the spines above the surface. Changing a recipe isn't
  evidence for changing the family's authored inset. No locked library data
  changed in this audit.

The original audit recorded 19 rejected native slots. The updated ledger records their default layouts. Limb `family` can provide motion metadata; it doesn't replace chain
geometry. Some catalog tips publish anatomical contacts or hinges that the
generic tip path doesn't transfer to its motion rig. The checks here do not
certify these capabilities, every control combination, or every species/pose.

## Settings and diagnostics

- A library surface with no explicit mount now uses its card's nominal
  arc-length position and angle for a body host. A limb-host card needs the
  target limb UID; its nominal position and angle are used when `at` and
  `theta` are absent. Explicit mounts still take precedence. On a mirrored
  limb, the counterpart is parented on the matching side; a single limb
  doesn't grow a phantom twin. A nominal midline body site isn't duplicated
  merely because a sculpt's card calls it a pair. Provide explicit sites if
  distinct roots are needed.
- `attach --on-limb UID` sets a tip for a tip shape but adds a surface child
  for a surface shape. Tip replacement preserves `fit` and `rot`. A generic
  dual-socket tip prefers a compatible limb-family socket, then a compatible
  role, then its first supported kind. The fit report names the socket.
- Surface `inset` is an optional top-level instance override in root radii:
  positive sinks inward, zero places the pivot on the surveyed surface.
  `mount.depth` is the probe starting point, not the final seat. A restored
  silhouette still needs a section or another view to check overlap.
- For fitting, width/length targets must be positive numbers. A catalog
  foot's stance is used when there isn't an explicit stance or stock preset.
  Both the card's numeric dewclaw toggle and legacy booleans work on the paw.
- Principal-span diagnostics project the positive primitive vertices onto
  covariance axes and sort the three projected spans, as 37 cards specify.
  Axis-aligned metrics are unchanged. These are pre-union measurements, not
  measurements of the final visible silhouette after mounting or subtraction.
- Search and describe now report native slots for all 328 cards. The audit tests default placement separately from the control sweep.

## Reproduce and inspect

Run from the repo root in a shell with Cargo, Python 3, and (for full export
gates) the configured Khronos validator. Generated data stays outside the repo:

```sh
out=$(mktemp -d)
mkdir -p "$out/surface" "$out/other"
GB_SURFACE_AUDIT_ARTIFACTS="$out/surface" cargo test --release --locked -p gb-rig \
  --test surface_catalog_audit -- --nocapture > "$out/surface.log"
GB_NON_SURFACE_AUDIT_OUT="$out/other" cargo test --release --locked -p gb-tools \
  --test non_surface_catalog_audit -- --nocapture
python3 tools/catalog_audit_ledger.py "$out/surface.log" "$out/other/non-surface.json" > "$out/catalog.tsv"
cargo test --release --locked --workspace
```

The TSV lists every locked ID, evaluation count, fixture, probe outcome or
unsupported reason. The surface JSONL rows add orientation-related placement
inputs, distances, sampled fraction, fit ratios and notes. The non-surface
JSON contains all evaluated cases, socket kinds and probe counts. The
optional output directories also contain sections and recipe/renderer
artifacts. Without the output variables the core checks run without writing
those artifacts.

For a specific assignment, pass JSON text as `--controls` to search
(or `controls` to MCP search) alongside the saved audit.

```sh
pf rust search hoof --socket foot --evidence audit.json --verified attachment --controls '{"size":0.4}'
```

Matching is exact, including which defaults were omitted. Use `{}` for
the default case. The result names the sampled case and resolved variant.
An untested intermediate value has no verified hit. A geometry boundary
does not inherit the default export result. Socket-specific placement
requires the matching class at the same assignment. This describes the
reference host in the evidence. Check the actual host with rig resolve
and inspect its animated export.
