"""Run the review checks over the stock rigs and every library part, for triage.

    python3 tests/review_sweep.py OUT_DIR [--parts ID ...]

Each part is mounted on a stock quadruped with its own parts removed, on a host it suits (see
`mounted`). Core body plans are skipped. Writes OUT_DIR/findings.json and
OUT_DIR/findings.md.

A finding is not proof of a defect, and a clean result is not proof of correctness: the library is
itself generated. Triage each finding by looking at the asset (`pf part`, `pf render`), then record
it in research/review_sweep/README.md as a defect to fix through the research process, or as a
misfire that should narrow the check.
"""
import argparse
import json
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator import builder, catalog, ops, recipe as R, review_checks as rc  # noqa: E402
from globberator.cli import objs, pose_at, reset  # noqa: E402
from tests import rigs  # noqa: E402

STOCK = ("quadruped", "humanoid", "hopper", "winged_quadruped", "winged_biped", "legless", "clawed_hexapod",
         "pawed_quadruped", "knuckle_walker", "metaball_swimmer", "metaball_flyer")


def _family_for(kinds):
    """First limb family whose socket kind a tip accepts."""
    return next((p.id for p in sorted(catalog.BY_ID.values(), key=lambda p: p.id)
                 if p.attach == "limb" and p.socket and p.socket.get("kind") in kinds), None)


def mounted(part):
    """A quadruped carrying one library part on a host it suits, or None for kinds the sweep skips.

    Foot tips replace the tip on all four legs. Other tips go on an added limb of a family with a
    matching socket. Leg families (foot sockets) replace both leg pairs; other families are added
    as a flank limb. Body parts use their default placement; limb-hosted parts go on the fore limb.
    """
    base = rigs.quadruped()
    base["parts"] = []
    if part.attach == "core":
        return None
    if part.attach == "tip":
        kinds = part.mount["kinds"]
        if "foot" in kinds:
            operations = [{"op": "set_limb", "uid": uid, "tip": part.id} for uid in ("fore", "hind")]
        else:
            family = _family_for(kinds)
            if family is None:
                raise ValueError(f"no limb family has a socket of kind {kinds}")
            operations = [{"op": "add_limb", "uid": "x", "family": family, "u": .8, "theta": rigs.FLANK,
                           "tip": part.id}]
    elif part.attach == "limb":
        if (part.socket or {}).get("kind") == "foot":
            for limb in base["limbs"]:
                if limb["uid"] in ("fore", "hind"):    # the family's default tip: omit tip
                    limb["family"] = part.id
                    for key in ("tip", "tip_params", "segments", "radii"):
                        limb.pop(key, None)
            operations = [{"op": "reground"}]
        else:
            operations = [{"op": "add_limb", "uid": "x", "family": part.id, "u": .5, "theta": rigs.FLANK}]
    elif part.host == "limb":
        operations = [{"op": "add_part", "uid": "x", "part": part.id, "on": "fore"}]
    else:
        operations = [{"op": "add_part", "uid": "x", "part": part.id}]
    recipe, errors = ops.apply_all(base, operations)
    if errors:
        raise ValueError("; ".join(errors))
    return recipe


def check(recipe):
    reset()
    started = time.time()
    res = builder.build(recipe, "final")
    pose_at(res, None)    # the pose pf review checks and renders
    seat, islands = rc.seating(objs(res), res["report"]["length"], {}, rc.subjects(res["rig"], limbs=True))
    checks = {"warnings": {"failures": [], "findings": rc.warning_findings(res["report"])}, "seating": seat,
              "buried": rc.buried(islands, res["parts"], rc.subjects(res["rig"])),
              "below_ground": rc.below_ground(islands, res["report"]["length"], {}),
              "duplicates": rc.duplicates(R.normalize(recipe)[0])}
    findings = [{"id": f["id"], "message": f["message"]} for c in checks.values() for f in c["findings"]]
    failures = [text for c in checks.values() for text in c["failures"]]
    return {"findings": findings, "failures": failures, "seconds": round(time.time() - started, 1)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", help="output directory")
    parser.add_argument("--parts", nargs="*", help="only these part IDs (default: every part and stock rig)")
    args = parser.parse_args(argv)
    os.makedirs(args.out, exist_ok=True)
    results = {}
    subjects = [("rig", name) for name in ([] if args.parts else STOCK)]
    subjects += [("part", pid) for pid in (args.parts or sorted(catalog.BY_ID))]
    for kind, name in subjects:
        key = f"{kind}:{name}"
        try:
            recipe = getattr(rigs, name)() if kind == "rig" else mounted(catalog.get(name))
            results[key] = {"status": "skipped"} if recipe is None else check(recipe)
        except Exception as error:   # record and continue: one broken part must not stop the sweep
            results[key] = {"status": "error", "error": f"{type(error).__name__}: {error}"}
        flagged = results[key].get("findings") or results[key].get("failures") or results[key].get("error")
        print(key, "flagged" if flagged else results[key].get("status", "clean"), flush=True)
    Path(args.out, "findings.json").write_text(json.dumps(results, indent=1, sort_keys=True) + "\n")
    lines = ["# Review check sweep", "",
             "Generated by `python3 tests/review_sweep.py`. Each row needs triage: defect or misfire.", "",
             "| Subject | Finding | Message |", "| --- | --- | --- |"]
    counts = {"clean": 0, "flagged": 0, "error": 0, "skipped": 0}
    for key, result in sorted(results.items()):
        if result.get("status") in ("error", "skipped"):
            counts[result["status"]] += 1
            if result["status"] == "error":
                lines.append(f"| {key} | error | {result['error'][:160]} |")
            continue
        items = [(f["id"], f["message"]) for f in result["findings"]] + [("failure", t) for t in result["failures"]]
        counts["flagged" if items else "clean"] += 1
        lines += [f"| {key} | `{fid}` | {message[:160]} |" for fid, message in items]
    lines[2:2] = [", ".join(f"{count} {name}" for name, count in counts.items()), ""]
    Path(args.out, "findings.md").write_text("\n".join(lines) + "\n")
    print("GLOBBERATOR_SWEEP", json.dumps(counts))
    return 0


if __name__ == "__main__":
    sys.exit(main())
