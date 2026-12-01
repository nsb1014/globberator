"""Check the finished default mesh against each family's published proportion limits.

blender -b -t 2 --python-exit-code 1 -P tests/phase_e_proportions.py -- --out out/proportions.json
"""
import argparse
import json
import math
from pathlib import Path
import sys

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import catalog, finish, part_info
from tests import phase_e_feeding, phase_e_locomotion, phase_e_sensory


def evaluate(part):
    card = part_info.load(part.id)
    targets = card["spec_card"]["default_proportions"]
    if not targets:
        raise ValueError(f"{part.id} has no default proportion target")
    _, pieces = finish.part_regions(part, part.defaults())
    points = np.asarray([point for slots in pieces.values() for _, vertices, _ in slots for point in vertices])
    width, height, length = np.ptp(points, axis=0)
    if not np.isfinite(points).all() or min(width, height, length) <= 0:
        raise ValueError(f"{part.id} has empty, flat or nonfinite bounds")
    measures = {"width/length": width / length, "height/length": height / length, "width/height": width / height}
    if part.category in ("locomotion", "manipulation"):
        helper = phase_e_locomotion
    elif part.category == "feeding":
        helper = phase_e_feeding
    else:
        helper = phase_e_sensory
    if any(t["metric"] not in measures for t in targets):
        measures.update(helper.measure(part, card, points))
    result = {}
    for target in targets:
        key = target["metric"]
        if key in result or not target["basis"].strip():
            raise ValueError(f"{part.id}: duplicate metric or missing basis for {key}")
        value = float(measures[key])
        low, high = target["min"], target["max"]
        if not all(map(math.isfinite, (value, low, high))) or low > high:
            raise ValueError(f"{part.id}: invalid value or range for {key}")
        result[key] = {"value": round(value, 7), "passed": low <= value <= high}
    return result


def check_all(check, parts):
    report = {}
    for part in parts:
        try:
            result = evaluate(part)
            for name, row in result.items():
                check(row["passed"], f"{part.id}: {name} = {row['value']} within spec")
            report[part.id] = result
        finally:
            finish.clear_cache()
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("ids", nargs="*")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])
    failed = []
    def check(ok, message):
        if not ok:
            failed.append(message)
    report = check_all(check, [catalog.BY_ID[i] for i in args.ids] if args.ids else catalog.PARTS)
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(f"{len(report)} families, {sum(map(len, report.values()))} measurements, {len(failed)} failures")
    if failed:
        raise ValueError("\n".join(failed))
