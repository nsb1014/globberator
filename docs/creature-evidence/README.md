# Creature assembly verification

[Watch the matched-speed walk comparison](walk.mp4) or
[try a paired foot swap](../../rust/docs/creature-assembly.md).
Enable `motion.wholeBody` to compare support-driven walking with the
original gait. The solver uses contact timing and support weights. It does
not guarantee dynamic balance or collision-free paths for arbitrary rigs.
The inspection overlay uses a mesh centroid as a visual proxy.

| Evidence | What was exercised |
| --- | --- |
| [Catalog matrix](catalog.json.gz) | Seed 55 covered 269 surface, 40 tip, 15 limb and four core families in 4,182 geometry cases. Reference placements included 47 mirrored tip/socket pairs. Two deliberately incompatible pairs were rejected. |
| [Native limb export](native-export.json) | All 15 default limb pairs on a quadruped host, weighted chain bones, GLB validation and nine reimported samples per clip. |
| [Boundary sweep](boundaries.jsonl) | 149 dense GLBs across all 19 constructors, including defaults, individual extremes and discrete options. Four rendered samples per GLB. Khronos validation returned no errors or warnings. |
| [Blender regression](../../tests/fk_handoff.py) | Blender 4.3.2 rejected direct exact export of keyed handles. After baking, the shipped walk had the expected 0.27 radian local X offset on the left forepaw. Other branches matched at 25 phases and idle was preserved. |

The boundary runs used the cce12bc Rust build. The catalog samples match
the later audit. The finer bird-leg run replaces all seven bird cases.
At size 3, a 0.048 voxel left too few tip-dominated vertices for reliable
contact. A 0.033 voxel passed. Use the finer resolution for thin toes.

The matrix records only the stages measured by the audit. The separate
export ledgers add fixture-specific coverage. Neither the sample bounds
nor a clean validator certify the look of a particular creature. Inspect
stance, toe clearance, silhouette and loop seams on the intended host.
New motion warnings remain advisory pending reference calibration.

## Reproduce from the repository root

```sh
gzip -dc docs/creature-evidence/catalog.json.gz > catalog.json
python3 pf.py rust describe --part foot_hoof --evidence catalog.json
python3 pf.py rust catalog audit --seed 55 > current.json
(cd rust && GB_NATIVE_EXPORT_LEDGER="$PWD/native-export.json" cargo test --release --locked -p gb-tools --test native_export --test native_cores)
python3 rust/tools/native_export_sweep.py rust/target/release/globberator current.json > boundaries.jsonl
python3 tests/fk_handoff.py
```

Adjust the binary path when using a custom Cargo target directory.
The sweep tests one control at a time by default. Use `--combined` to
include seeded combinations. The catalog fingerprint changes with engine
sources, so regenerate evidence when describe reports an untested revision.
