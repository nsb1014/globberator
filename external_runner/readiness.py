"""Disposable cases only. Usage in README."""
import shutil
import zipfile
from unittest.mock import patch
import sys
import subprocess
from pathlib import Path
import runner as r

repo = Path(__file__).resolve().parents[1]
archive, verifier, d = (Path(x).resolve() for x in sys.argv[1:4])
d.mkdir(mode=0o700)
vault = d / "private records"
vault.mkdir()
pin = dict(source="4b24ba8f5b0d99713dc1bce89a445ac793a5e464", target="linux-x64",
           archive="52ffa76139c045e37bb4c55848b34076fe7336de8c5b8499acc058d7713bf3a5",
           engine="5f3f65eceb7727257307466bb2c1c23c9f0f40e653dd6bada8c41146442fdff0",
           guide="a134b8fbaf52a75715dad9303f92913ed0b6aac45f492351afe91c0099535ebf",
           library="41ad726b880fef7537c88a401da56c0c62c39d41fc359501098827d2a159fc20")
if len(sys.argv) == 5:
    pin = r.read(Path(sys.argv[4]))
tool = d / "package"
def reject(fn):
    try:
        fn()
    except (ValueError, FileExistsError):
        return
    raise AssertionError("accepted invalid input")

reject(lambda: r.install(repo, archive, dict(pin,archive="0"*64), tool))
r.install(repo, archive, pin, tool)
print("verified", pin)
# Positive extraction test only. The text placeholder is never executed.
zip_path = d / "ordinary package.zip"
with zipfile.ZipFile(zip_path, "w") as z:
    prefix = "sample-windows-x64/"
    z.writestr(prefix + "globberator.exe", b"placeholder")
    for item in sorted(tool.rglob("*")):
        if item.name != "globberator":
            z.write(item, prefix + item.relative_to(tool).as_posix())
windows = dict(pin, target="windows-x64", engine=r.sha(b"placeholder"), archive=r.digest(zip_path))
assert r.install(repo, zip_path, windows, d / "zip tool").read_bytes() == b"placeholder"


def prepare(name, actions=None):
    env = d / name
    env.mkdir()
    r.record(env / "BRIEF.json", dict(id=name, brief="Disposable oval.", actions=actions or ["idle"],
             required_features=["rounded ends"], scale={"body_length_m":1},
             cameras=["front","side","top","three_quarter"], references=[],
             acceptance=[{"id":"height_to_length","range":[0.1,0.9],"tolerance":0.01}]))
    hashes = r.inventory(env)
    def stage():
        return r.stage(vault, tool, pin, env, hashes, "Dot Linux x64 disposable")
    reject(lambda: r.stage(vault, tool, pin, env, {}, "invalid"))
    spec = r.read(env / "BRIEF.json")
    rule = spec["acceptance"][0]
    for change in (dict(id="typo"), dict(range=[1,0]), dict(range=[0]),
                   dict(tolerance=-1), dict(tolerance=float("inf")),
                   dict(id="ground_contacts")):
        if change.get("id") == "ground_contacts" and actions:
            continue
        reject(lambda: r.validate_brief(dict(spec, acceptance=[dict(rule, **change)]), hashes))
    ref = dict(path="references/sample.txt", source="mock", permission="owned")
    with_ref = dict(spec, references=[ref])
    reject(lambda: r.validate_brief(with_ref, hashes))
    before = set(vault.iterdir())
    (env / "BRIEF.json").unlink()
    r.record(env / "BRIEF.json", with_ref)
    reject(lambda: r.stage(vault, tool, pin, env, r.inventory(env), "mock"))
    assert set(vault.iterdir()) == before
    (env / "BRIEF.json").unlink()
    r.record(env / "BRIEF.json", spec)
    r.validate_brief(with_ref, {**hashes, ref["path"]: r.sha(b"sample")})
    if actions:
        spec["acceptance"].append(dict(id="ground_contacts", range=[0,4], tolerance=0))
        (env / "BRIEF.json").unlink()
        r.record(env / "BRIEF.json", spec)
        hashes = r.inventory(env)
    run = stage()
    reject(stage)
    return run

for kind in ("timeout","crash","complete"):
    run = prepare("disposable-"+kind)
    result = r.supervise(run, tool, kind, 1 if kind=="timeout" else 60)
    print(kind, result["id"], result["outcome"], result["elapsed"], result["exit_code"])
    assert result["outcome"] == {"complete":"completed"}.get(kind,kind), (run/"process.log").read_text()[:500]
    assert "isolated" in (run/"process.log").read_text()
    reject(lambda: r.supervise(run, tool, kind))
    if kind!="complete":
        assert (run/"collected/delivery/partial.txt").read_text().strip()=="partial"
        reject(lambda: r.verify(run,tool,verifier))
        continue
    try:
        r.verify(run, tool, Path("/usr/bin/false"))
        raise AssertionError("expected verifier failure")
    except subprocess.CalledProcessError:
        assert not (run/"assessment").exists() and not list(run.glob(".pending-*"))
        assert r.status(run) == "unverified"
    check=r.verify(run,tool,verifier)
    print(check)
    assert check["automatic"] and "counts" in check["motion_audit"]
    handoff=r.read(run/"assessment/handoff.json")
    assert handoff["review"]==r.inventory(run/"assessment/review")
    print("review files",len(handoff["review"]), "brief",handoff["review"]["reveal/BRIEF.json"])
    r.blind_receipt(run, "mock only", "Disposable observation, no human evaluation.")
    mock = dict(reviewer="mock only", recorded_before_reveal=True, names_subject=False,
                observations="Synthetic failure for receipt protocol", features={})
    reject(lambda: r.review_receipt(run, mock))
    mock["features"]["rounded ends"] = False
    r.review_receipt(run, mock)
    reject(lambda: r.review_receipt(run, mock))
    glb=run/"collected/delivery/creature.glb"
    wrong=subprocess.run([verifier,glb,"0"*64,run/"input/BRIEF.json"],capture_output=True)
    assert wrong.returncode and b"digest mismatch" in wrong.stderr
    # The custodian's copy survives modifications in the stopped author's work area.
    (run/"author/delivery/creature.glb").write_bytes(b"changed")
    assert r.bound(run)["outcome"]=="completed"
    print("sealed GLB", r.digest(glb))

pending=prepare("disposable-lost-supervisor")
r.record(pending/"start.json",{"probe":"deliberately interrupted"})
assert sorted(x["outcome"] for x in r.ledger(vault))==["crash","review_failed","timeout","unfinished"]
print(r.ledger(vault))

bad = d / "tamper-copy"
bad.mkdir()
clone = bad / run.name
shutil.copytree(run, clone)
for receipt in ("assessment/verification.json", "assessment/handoff.json",
                "recognition/recognition.json", "decision/review.json"):
    path = clone / receipt
    original = path.read_bytes()
    path.write_bytes(original + b" ")
    assert r.ledger(bad)[0]["outcome"] == "invalid"
    path.write_bytes(original)
    assert r.ledger(bad)[0]["outcome"] == "review_failed"
(clone/"collected/delivery/creature.glb").write_bytes(b"wrong")
assert r.ledger(bad)[0]["outcome"]=="invalid"
reject(lambda: r.verify(clone,tool,verifier))
print("tamper, duplicate, wrong digest, missing feature and unfinished checks passed")

# Only this test harness changes the fixed probe's last shell lines.
popen = subprocess.Popen
def probe(name, suffix, actions=None):
    case = prepare("disposable-" + name, actions)
    def synthetic(cmd, **kwargs):
        return popen([*cmd[:-1], cmd[-1] + "\n" + suffix], **kwargs)
    with patch.object(subprocess, "Popen", synthetic):
        end = r.supervise(case, tool, "complete", 60)
    return case, end


case, end = probe("links", """echo safe >delivery/ordinary.txt
echo original >original
ln original copy
ln -s original pointer
exit 17""")
assert r.status(case) == "crash" and end["log"] == r.digest(case/"process.log")
assert (case/"collected/delivery/ordinary.txt").read_text().strip() == "safe"
assert {a["path"]:a["type"] for a in end["anomalies"]} == {
    "original":"hardlink", "copy":"hardlink", "pointer":"symlink"}
assert all(not (case/"collected"/a["path"]).is_symlink()
           and not (case/"collected"/a["path"]).exists() for a in end["anomalies"])

for name, suffix, state in [
    ("text", "echo ordinary >delivery/creature.glb", "failed"),
    ("missing", "", "failed"),
    ("blocked", """echo '{"blocked_requirements":["shape"]}' >run.json""", "blocked"),
    ("help", """echo '{"assisted_with":["shape"]}' >run.json""", "assisted"),
    ("note", "echo incomplete >run.json", "needs_adjudication"),
]:
    case, end = probe(name, suffix, ["idle","swim"] if name == "missing" else None)
    result = r.verify(case, tool, verifier)
    assert r.status(case) == state and not (case/"assessment/handoff.json").exists()
    assert result["automatic"] == (state != "failed")
    reject(lambda: r.blind_receipt(case, "mock", "mock"))
    if name == "text":
        assert "decode" in result["reason"]
    if name == "missing":
        assert result["clips"][1]["plays"] is False and result["clips"][1]["reason"]
        assert result["measurements"][1]["detail"]["reason"] == "missing locomotion clip"
    print(name, state)
print("Disposable protocol checks passed", [row["outcome"] for row in r.ledger(vault)])
