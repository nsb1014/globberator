---
name: globberator-match-reference
description: Match a Globberator creature or GLB to supplied photos, drawings, measured landmarks, calibrated views or captured motion. Use for explicit reference matching or fitting, not an unconstrained original design.
---

# Match reference

A silhouette from one view does not uniquely determine depth, joint position or anatomy. Complementary views, measured landmarks or observed motion reduce that ambiguity. Distinguish features visible in the reference from inferred structures, and keep the intended style and proportions separate from measurement uncertainty. Use a held-out view or sample when available to discover a fit that only works from one camera.

For shape comparisons, reference measurement and a calibrated lock give repeatable evidence; changing the camera to make an edit score better defeats that comparison. For rigs and motion, measured landmarks or calibrated observations can constrain selected points, while other joints and unobserved directions remain author choices. Small fitting residuals can coexist with poor surface shape or unnatural movement.

Consult the actual input formats with `help reference measure`, `help reference lock manifest`, `help reference compare`, `help rig fit`, or `help motion fit`; capture adapters have their own command help. Choose the measurements that answer the question rather than maximizing an arbitrary score.

Compare the actual colored asset or exported movement with the relevant references under comparable views and timing. Report where evidence is missing or conflicting rather than inventing accuracy.
