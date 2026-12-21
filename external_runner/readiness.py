"""Disposable cases only. Usage in README."""
import json
import sys
import subprocess
from pathlib import Path
import runner as r

repo = Path(__file__).resolve().parents[1]
archive, verifier, d = (Path(x).resolve() for x in sys.argv[1:])
d.mkdir(mode=0o700)
vault = d / "private records"
vault.mkdir()
pin = dict(source="4b24ba8f5b0d99713dc1bce89a445ac793a5e464", target="linux-x64",
           archive="52ffa76139c045e37bb4c55848b34076fe7336de8c5b8499acc058d7713bf3a5",
           engine="5f3f65eceb7727257307466bb2c1c23c9f0f40e653dd6bada8c41146442fdff0",
           guide="a134b8fbaf52a75715dad9303f92913ed0b6aac45f492351afe91c0099535ebf",
           library="41ad726b880fef7537c88a401da56c0c62c39d41fc359501098827d2a159fc20")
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
def prepare(name):
    env = d / name
    env.mkdir()
    r.record(env / "BRIEF.json", dict(id=name, brief="Disposable oval.", actions=["idle"],
             required_features=["rounded ends"], scale={"body_length_m":1},
             cameras=["front","side","top","three_quarter"], references=[],
             acceptance=[{"id":"height_to_length","range":[0.1,0.9],"tolerance":0.01}]))
    hashes = r.inventory(env)
    def stage():
        return r.stage(vault, tool, pin, env, hashes, "Dot Linux x64 disposable")
    reject(lambda: r.stage(vault, tool, pin, env, {}, "invalid"))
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
    check=r.verify(run,tool,verifier)
    print(check)
    assert check["automatic"]
    handoff=r.read(run/"handoff.json")
    assert handoff["review"]==r.inventory(run/"review")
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
assert sorted(x["outcome"] for x in r.ledger(vault))==["completed","crash","timeout","unfinished"]
print(r.ledger(vault))

bad = d / "tamper-copy"
bad.mkdir()
import shutil
clone = bad / run.name
shutil.copytree(run, clone)
(clone/"collected/delivery/creature.glb").write_bytes(b"wrong")
assert r.ledger(bad)[0]["outcome"]=="invalid"
reject(lambda: r.verify(clone,tool,verifier))
print("tamper, duplicate, wrong digest, missing feature and unfinished checks passed")
