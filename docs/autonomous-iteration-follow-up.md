# Follow-up: autonomous iteration to a game-ready clay asset

This plan follows the [construction roadmap](construction-roadmap.md) and
its reduced-scope [Phase 8 closeout](construction-roadmap.md#phase-8).
It is separate from the current Phase 9 work. It does not reopen the
benchmark, authorize paid runs, or change the release criteria.

## Outcome

One human brief starts an agent-led build and review loop. The deliverable
is an editable recipe and a game-ready neutral-clay GLB: the form reads as
specified, the rig deforms cleanly, and the required actions look natural
and play correctly in the exported file. Fine materials, textures, hair,
fur and similar surface detail belong in an optional later pass. A shape
that defines the silhouette can be represented simply in clay.

Globberator should make a good result faster to reach, not make a weaker
result easier to approve. Passing technical checks only establishes what
those checks measure. In the [Phase 8 roster](https://github.com/nsb1014/globberator/pull/66#issuecomment-7924579832),
the spider passed its engine build gates, but its leg angles visibly broke
in the exported walk. The workflow must recognize that as unfinished.

## Decision loop

1. **Lock the brief criteria.** Capture the intended form, style and required
   actions, with references when supplied. Separate must-haves from
   preferences and record the views needed to judge each. Do not lower the
   bar mid-run. Build the first export, run the technical checks, and
   review the actual GLB. Do not treat the first valid export as delivery.
2. **Keep a best-so-far baseline.** Save the recipe, exact export and review
   evidence. Name the most consequential miss and one credible hypothesis.
   Build a reversible challenger on a copy. Keep the original and the
   ability to roll back; the builder can choose the tools and scope of the
   edit rather than follow a creature-specific recipe.
3. **Compare blind.** Give a fresh reviewer the original brief and
   anonymized A/B exports in randomized order. Use the same framing,
   lighting, scale, playback speed and relevant clip phases. Show the
   full action when timing matters, plus a close or alternate view when
   the main angle doesn't establish the criterion. Hide candidate lineage,
   builder rationale and gate results until the observations are recorded.
   For each relevant criterion, return A, B, tie, or insufficient evidence,
   with a visible cue or clip timestamp. Insufficient evidence calls for a
   better view, not a pass. Preserve the original evidence and verdict.
4. **Accept, reject or try again.** Promote a challenger only when the
   reviewer finds a meaningful improvement against the brief and it
   preserves the required behaviors and previously working qualities.
   Independently check for technical regressions. A tie or regression
   leaves the baseline intact. A local edit gets a focused recheck; a
   rig or body change also gets a wider check of affected clips. Before
   delivery, review the whole best export against the brief, not just
   the region that improved most.
5. **Stop on readiness, or escalate a plateau.** If the best export meets
   the brief and technical requirements, deliver without human review.
   If it still misses, keep iterating while there is a credible, materially
   different next move. A rejected edit alone is not a plateau. Escalate
   when distinct plausible attempts stop producing meaningful improvements,
   or the agent can show why no further credible edit is available with
   the current tools. At that point, show the best export, the remaining
   defect, the most useful blind comparison and one concrete decision
   for the human. Record a budget or infrastructure interruption separately:
   save the best result as unfinished rather than calling it ready or
   pretending a plateau was demonstrated.

Blind preference answers **whether an edit is better**. A separate brief
review answers **whether the asset is ready**. A candidate can win its
comparison and still be far from ready. Do not turn the qualitative
decision into a single score or allow good form to cancel a broken action.

## Rust tools should shorten the edit loop

The Rust CLI and MCP should make **inspect → edit → preview → compare →
keep or undo** cheaper than juggling files by hand. Let the builder choose
the approach and let the reviewer judge the result. The tools should handle
bookkeeping and make problems easier to locate, not impose a fixed modeling
sequence or turn review findings into new build gates.

- **Inspect the region that matters.** Point to the actual part, bone,
  control, clip and time range when known. Let an agent request a close-up,
  joint overlay or short playback at that location without rebuilding or
  rerendering the entire creature. Return the evidence and candidate ID
  through both CLI and MCP. Distinguish a measured fault from an uncertain
  diagnosis.
- **Make a small edit cheap and reversible.** Use the existing recipe tools.
  Preview the exact change on a copy, show which values and targets changed,
  and retain a known-good baseline. Reuse unchanged work where valid. A
  failed check must not erase the candidate or prevent a diagnostic preview;
  it still blocks delivery when the defect violates a required condition.
  Reject ambiguous edit targets before writing and report a usable fix.
- **Produce comparable evidence by default.** Generate matching views or
  playback from the exact candidate exports with one call, without making
  the agent rebuild camera settings or stitch screenshots together. For
  blind review, withhold candidate identity, edit history and check results.
  Partial previews can guide an edit; only review of the actual export can
  justify delivery.
- **Keep state in the project workspace.** Store candidate revisions,
  previews and review evidence outside the source repository. Give the
  agent clear operations to keep, reject and restore a candidate, without
  requiring it to maintain its own set of `NEXT.json` files or use a browser
  by default. CLI and MCP should expose the same controls and results.

Start by measuring one local fit edit and one motion edit, with the same
input, affected region and output on the current and proposed paths. Log
tool calls, manual file steps, and cold and warm time from edit to a usable
matched comparison. Verify that undo restores the exact baseline and that
cached evidence goes stale when its inputs change. Keep changes that save
time or remove a meaningful failure mode without weakening the comparison.
Do not add a wrapper or approval step that simply makes the same edit longer.

## Build in stages

1. **Prototype the loop with existing tools.** Keep candidate recipes,
   exports and renders in the project workspace, outside the source
   repository. Generate matched review packets from exact exports and
   record decisions by candidate ID. First demonstrate a successful
   promotion, a rejected regression, and rollback to the known-good state.
2. **Test the reviewer, not just the builder.** Use development assets
   with visible faults, including a technically valid but unacceptable
   action, a non-grounded action, and at least one body plan unlike the
   original showcase rigs. Include identical exports, a deliberately
   worsened action, an improved action with a collateral regression,
   and two views where one is insufficient. Swap A/B order to check
   whether verdicts follow the evidence. Make sure the reviewer can
   disagree with the builder and say it cannot tell.
3. **Compare workflows.** On matched development briefs, use the same
   builder model, tool access and total budget for the existing workflow
   and the new loop. Account for reviewer cost and report author and
   reviewer time separately. Let an independent evaluator judge final
   exports blind against the same readiness bar. Report readiness rate,
   time/usage to that bar, accepted improvements, regressions caught, and
   human interventions. Count unfinished and blocked cases. Test a cheaper
   builder explicitly rather than extrapolating from stronger models.
4. **Integrate only what pays for itself.** Make targeted preview and
   compare calls cheap before adding broad rules. Reuse the current
   validators, editable recipes and export tools. Expose machine-readable
   next actions and keep the user-facing result simple: ready, stopped
   at a quality plateau, or unfinished for another stated reason.
   Keep the frozen benchmark and its holdouts separate. Make an autonomous
   readiness claim only after independent evidence supports it.
