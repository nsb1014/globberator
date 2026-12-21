"""Disposable Phase 9 staging probe. No author launch or score. Takes no real brief."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile

REV = "ad74593f4889fd08103a8b8bf40bae8d1678df4c"
LOCK = "41ad726b880fef7537c88a401da56c0c62c39d41fc359501098827d2a159fc20"
GUIDE = "a134b8fbaf52a75715dad9303f92913ed0b6aac45f492351afe91c0099535ebf"
repo, pkg = (Path(p).resolve(strict=True) for p in sys.argv[1:])
binary = "globberator.exe" if os.name == "nt" else "globberator"
engine = pkg / binary
assert subprocess.check_output(["git", "-C", repo, "rev-parse", "HEAD"], text=True).strip() == REV

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def frozen():
    return {f.name: digest(f) for f in (repo / "docs/benchmarks").glob("*.json")}

before = frozen()
assert digest(pkg / "AGENTS.md") == GUIDE
assert digest(pkg / "library/LOCK.json") == LOCK
with tempfile.TemporaryDirectory(prefix="Phase 9 disposable ") as td:
    d = Path(td).resolve()
    assert not d.is_relative_to(repo) and not d.is_relative_to(pkg)
    home = d / "empty home"
    home.mkdir()
    env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR") if k in os.environ}
    env.update(HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home))
    def run(app, *args, cwd=d, ok=True):
        proc = subprocess.run([str(app), *map(str, args)], capture_output=True,
                              cwd=cwd, env=env, timeout=90, encoding="utf-8")
        assert (proc.returncode == 0) == ok, (args, proc.stderr[:400])
        return proc.stdout if ok else proc.stderr

    valid = json.loads(run(engine, "benchmark", "validate", "--repo", repo))
    assert valid["ok"] and valid["series"] == "astra-medium-2"
    def prepare(name, brief, ok):
        return run(engine, "benchmark", "prepare", "--repo", repo,
                   "--out", d / (name+" packs"), "--runner", d / (name+" runner"),
                   "--revision", REV, "--engine", engine, "--brief", brief, ok=ok)

    prepare("public", "cat", True)
    public = d / "public packs/cat"
    assert digest(public / "bin/globberator") == digest(engine)
    assert not (public / "bin/library").exists()
    assert digest(public / "workspace/AGENTS.md") == digest(repo / "AGENTS.md") != GUIDE
    assert json.loads((public / "workspace/BRIEF.json").read_bytes())["id"] == "cat"
    assert "no brief matches" in prepare("refusal", "disposable-nonholdout-9", False)
    print("Stock prepare: public cat only, repo guide, extensionless binary, no adjacent library. External ID refused.")

    # Separate staging path. Never alter a prepared pack, lock, ledger or brief set.
    src = d / "disposable-source.json"
    src.write_text('{"id":"disposable-nonholdout-9","brief":"Packaging check only. Do not author an asset."}\n', encoding="utf-8", newline="\n")
    expected = digest(src)
    pack = d / "isolated author"
    ws = pack / "workspace"
    ws.mkdir(parents=True)
    (pack / "delivery").mkdir()
    shutil.copyfile(src, ws / "BRIEF.json")
    shutil.copyfile(pkg / "AGENTS.md", ws / "AGENTS.md")
    shutil.copytree(pkg, pack / "bin")
    app = pack / "bin" / binary
    assert digest(app) == digest(engine)
    assert digest(ws / "AGENTS.md") == GUIDE
    assert digest(ws / "BRIEF.json") == expected
    lib = app.parent / "library"
    assert digest(lib / "LOCK.json") == LOCK
    files = json.loads((lib / "LOCK.json").read_bytes())
    for key, value in files.items():
        assert digest(lib / key) == value, key
    assert run(app, "--version", cwd=ws).strip() == "globberator 0.1.0"
    assert "foot_hoof" in run(app, "search", "hoof", cwd=ws)
    assert not any((pack / "delivery").iterdir())
    assert not (pack / "docs/benchmarks").exists()
    assert not (pack / "bin/docs/benchmarks").exists()
    assert frozen() == before
    print(json.dumps(dict(source=REV, engine=digest(app), guide=GUIDE, library=LOCK,
                          files=len(files), brief=expected, launched=False, frozenUnchanged=True)))

