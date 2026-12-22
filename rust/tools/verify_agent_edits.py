"""Exercise revision-bound editing through both public transports."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def verify(binary, folder, audit=None):
    def cli(*args, error=False):
        process = subprocess.run([binary, *args], text=True, capture_output=True)
        assert process.returncode == int(error), process.stderr
        return json.loads(process.stderr if error else process.stdout)

    def mcp(name, args, error=False):
        request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": name, "arguments": args}}
        response = subprocess.check_output([binary, "mcp"], text=True,
                                           input=json.dumps(request) + "\n")
        result = json.loads(response)["result"]
        assert result["isError"] == error, result["content"]
        return json.loads(result["content"][0]["text"])

    if audit:
        for size, expected in [(0.4, True), (0.400001, False)]:
            controls = json.dumps({"size": size})
            direct = cli("search", "hoof", "--socket", "foot", "--verified", "attachment",
                         "--evidence", audit, "--controls", controls)
            tool = mcp("search", dict(term="hoof", socket="foot", verified="attachment",
                                      evidence=str(audit), controls=controls))
            assert tool == direct
            hit = any(row["id"] == "foot_hoof" for row in direct["results"])
            assert hit == expected
            print(json.dumps(dict(controls=controls, verifiedHoofAttachment=hit)))

    source = folder / "walker.json"
    legacy = Path(__file__).resolve().parents[1] / "crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json"
    source.write_text(legacy.read_text())
    recipe = json.loads(source.read_text())
    recipe["clay"]["voxel"] = 0.019
    recipe["motion"] = {"wholeBody": True, "include": ["walk"]}
    recipe["expectations"] = {"clips": ["walk"]}
    source.write_text(json.dumps(recipe))
    original = source.read_bytes()
    revision = cli("rig", "resolve", source)["revision"]
    for case, tip, token, code in [
        ("paired", "foot_hoof", revision, None),
        ("invalid", "hand_pincer", revision, "socket.incompatible"),
        ("stale", "foot_hoof", "stale", "rig.stale"),
    ]:
        left, right = (folder / f"{case}-{transport}.json" for transport in ("cli", "mcp"))
        bad = code is not None
        direct = cli("rig", "resolve", source, "--limb", "fore", "--tip", tip,
                     "--revision", token, "--out", left, error=bad)
        tool = mcp("rig", dict(action="resolve", recipe=str(source), limb="fore",
                               tip=tip, revision=token, out=str(right)), error=bad)
        assert direct == tool and source.read_bytes() == original
        if bad:
            assert direct["diagnostic"]["code"] == code
            assert not left.exists() and not right.exists()
            print(json.dumps(direct["diagnostic"]))
        else:
            assert direct["applicable"] and left.read_bytes() == right.read_bytes()
            assert len([limb for limb in direct["limbs"] if limb["uid"] == "fore"]) == 2
            plan = cli("motion", "plan", left, "--clips", "walk")
            assert plan == mcp("motion", dict(action="plan", recipe=str(right), clips="walk"))
            schedule = plan["clips"][0]["schedule"]
            assert len(schedule["supports"]) == 4
            print(json.dumps(dict(tip=tip, revision=direct["revision"],
                                  supports=4, feasible=schedule["feasible"])))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--audit", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        verify(args.binary.resolve(), Path(directory), args.audit)
