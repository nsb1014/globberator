"""Custodian-side external readiness protocol. No public score or author launch."""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import tarfile
import tempfile
import time
import uuid
import zipfile

LOCK = "eeeff575b63528a5828ff8e956778638c430f65f523d2867dfe1c3532fce3b51"
SERIES = "astra-medium-2"
LIMIT = 7200
AGENT = {"model": "gpt-6.3-astra", "effort": "medium"}
TARGETS = {"linux-x64": "globberator", "linux-gnu-x64": "globberator",
           "windows-x64": "globberator.exe"}


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def read(p):
    return json.loads(p.read_bytes())


def record(path, obj):
    # Single custodian. Exclusive files prevent accidental rewrites.
    with path.open("xb") as f:
        f.write(json.dumps(obj, sort_keys=True, allow_nan=False).encode() + b"\n")
        f.flush()
        os.fsync(f.fileno())


def inventory(root):
    result = {}
    for p in sorted(root.rglob("*")):
        require(not p.is_symlink() and not getattr(p, "is_junction", lambda: False)(),
                "link in evidence tree")
        if not p.is_dir():
            require(p.is_file() and p.stat().st_nlink == 1, "special or linked file")
            result[p.relative_to(root).as_posix()] = digest(p)
    return result


def install(repo, archive, pin, tool):
    """Only the custodian supplies an independently approved archive digest."""
    frozen = repo / "docs/benchmarks"
    require(digest(frozen / "lock.json") == LOCK, "different series lock")
    lock = read(frozen / "lock.json")
    require(lock["series"] == SERIES and all(digest(frozen / k) == v
            for k, v in lock["files"].items()), "frozen input mismatch")
    require(digest(archive) == pin["archive"], "wrong archive")
    exe = TARGETS[pin["target"]]
    require(re.fullmatch("[a-f0-9]{40}", pin["source"]), "missing source")
    with tempfile.TemporaryDirectory(dir=tool.parent) as tmp:
        if exe.endswith(".exe"):
            with zipfile.ZipFile(archive) as z:
                z.extractall(tmp)
        else:
            with tarfile.open(archive, "r:gz") as t:
                t.extractall(tmp, filter="data")
        root, = Path(tmp).iterdir()
        require(root.name.endswith("-" + pin["target"]), "target mismatch")
        inventory(root)
        tool.mkdir()
        for name in (exe, "viewer.html", "LICENSE", "AGENTS.md"):
            shutil.copy2(root / name, tool / name)
        for name in ("library", "licenses"):
            shutil.copytree(root / name, tool / name)
    library = tool / "library"
    require(digest(tool / exe) == pin["engine"], "wrong executable")
    require(digest(tool / "AGENTS.md") == pin["guide"], "wrong guide")
    require(digest(library / "LOCK.json") == pin["library"], "wrong library")
    locked = read(library / "LOCK.json")
    require(inventory(library) == {**locked, "LOCK.json": pin["library"]},
            "library inventory mismatch")
    return tool / exe


def stage(vault, tool, pin, envelope, expected, hardware):
    """Envelope contains only BRIEF.json and optional references/. No public lookup."""
    files = inventory(envelope)
    require(files == expected and "BRIEF.json" in files, "envelope mismatch")
    require(all(k == "BRIEF.json" or k.startswith("references/") for k in files),
            "unexpected author context")
    brief = read(envelope / "BRIEF.json")
    require(isinstance(brief["id"], str) and brief["id"].strip(), "missing identity")
    require(brief["actions"][0] == "idle" and brief["required_features"] and
            brief["acceptance"] and brief["scale"]["body_length_m"] > 0, "incomplete brief")
    require(brief["cameras"] and set(brief["cameras"]) <=
            {"side", "front", "top", "three_quarter"}, "camera")
    require(all(re.fullmatch("[A-Za-z0-9_-]+", a) for a in brief["actions"]), "clip")
    # The same private ID has one attempt per target, across tool revisions.
    key = sha(json.dumps([SERIES, pin["target"], brief["id"]]).encode())
    run = vault / key
    run.mkdir(mode=0o700)
    shutil.copytree(envelope, run / "input")
    require(inventory(run / "input") == expected, "input changed")
    pack = run / "author"
    shutil.copytree(run / "input", pack / "workspace")
    shutil.copyfile(tool / "AGENTS.md", pack / "workspace/AGENTS.md")
    (pack / "delivery").mkdir()
    record(run / "prepared.json", dict(id=uuid.uuid4().hex, key=key, series=SERIES,
           kind="external_readiness", eligible=False, hardware=hardware,
           host=platform.platform(), required_agent=AGENT, frozen_lock=LOCK,
           package=pin, tools=inventory(tool), inputs=expected, context=inventory(pack)))
    return run


def intact(run, tool, prepared):
    return (inventory(run / "input") == prepared["inputs"] and
            inventory(tool) == prepared["tools"] and
            inventory(run / "author/workspace") ==
            {**prepared["inputs"], "AGENTS.md": prepared["package"]["guide"]})


def supervise(run, tool, probe, seconds=LIMIT):
    """Fixed Linux probes only. Never accept an author-selected command."""
    require(platform.system() == "Linux" and 0 < seconds <= LIMIT, "unsupported runtime")
    pre = read(run / "prepared.json")
    pack = run / "author"
    require(intact(run, tool, pre) and inventory(pack) == pre["context"], "preflight changed")
    cmd = ["bwrap", "--clearenv", "--unshare-user", "--unshare-pid", "--unshare-uts",
           "--unshare-ipc", "--die-with-parent", "--new-session", "--ro-bind", "/usr", "/usr",
           "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
           "--symlink", "usr/lib64", "/lib64", "--tmpfs", "/tmp", "--dev", "/dev", "--proc", "/proc",
           "--ro-bind", str(tool), "/tool", "--bind", str(pack), "/work",
           "--ro-bind", str(pack / "workspace"), "/work/workspace",
           "--chdir", "/work", "--setenv", "HOME", "/tmp",
           "--setenv", "PATH", "/tool:/usr/bin", "--", "/bin/sh", "-ec"]
    isolation = """
        test ! -e /workspace && test ! -e /tool/examples && test ! -e /work/start.json
        test -s workspace/BRIEF.json && test -s workspace/AGENTS.md
        if touch /tool/bad 2>/dev/null || touch workspace/bad 2>/dev/null; then exit 91; fi
        echo isolated
    """
    commands = {
        "crash": "echo partial >delivery/partial.txt; exit 17",
        "timeout": "echo partial >delivery/partial.txt; sleep 60",
        "complete": """
            globberator --version
            globberator search hoof | grep -q foot_hoof
            globberator new --name Creature --template blank --out delivery/recipe.json
            globberator build delivery/recipe.json --out build --lods 3000 --clips idle
            cp build/creature.glb delivery/creature.glb
            echo '{"readiness":true}' > run.json
        """,
    }
    cmd.append(isolation + commands[probe])
    t = time.monotonic()
    record(run / "start.json", dict(id=pre["id"], prepared=digest(run / "prepared.json"),
           utc=time.time(), timeout=seconds, actual_agent=None, probe=probe))
    outcome, code = "crash", None
    try:
        with (run / "process.log").open("xb") as log:
            p = subprocess.Popen(cmd, env={"PATH": "/usr/bin:/bin"}, stdout=log,
                                 stderr=subprocess.STDOUT, start_new_session=True)
            try:
                code = p.wait(timeout=max(0, seconds - (time.monotonic() - t)))
                outcome = "completed" if code == 0 else "crash"
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
                code = p.wait()
                outcome = "timeout"
    finally:
        elapsed = time.monotonic() - t
        if elapsed >= seconds:
            outcome = "timeout"
        finish = dict(id=pre["id"], start=digest(run / "start.json"), utc=time.time(),
                      elapsed=elapsed, exit_code=code, outcome=outcome, collected=False)
        try:
            finish["context_intact"] = intact(run, tool, pre)
            files = inventory(pack)
            keep = run / "collected"
            shutil.copytree(pack, keep)
            require(inventory(keep) == files, "snapshot changed")
            finish.update(collected=True, evidence=files, log=digest(run / "process.log"))
        finally:
            record(run / "finish.json", finish)
    return finish


def bound(run):
    pre, start, end = (read(run / f"{s}.json") for s in ("prepared", "start", "finish"))
    require(pre["id"] == start["id"] == end["id"] and pre["key"] == run.name and
            digest(run / "prepared.json") == start["prepared"] and
            digest(run / "start.json") == end["start"], "record mismatch")
    require(end["collected"] and inventory(run / "collected") == end["evidence"] and
            digest(run / "process.log") == end["log"] and
            inventory(run / "input") == pre["inputs"], "collected evidence changed")
    return end


def ledger(vault):
    rows = []
    for run in sorted(vault.iterdir()):
        if not (run / "start.json").exists():
            continue
        status = "unfinished"
        if (run / "finish.json").exists():
            try:
                end = bound(run)
                status = end["outcome"] if end["context_intact"] else "invalid"
            except (ValueError, OSError, KeyError, TypeError):
                status = "invalid"
        rows.append({"key": run.name, "outcome": status, "eligible": False})
    return rows


def verify(run, tool, verifier):
    end = bound(run)
    pre = read(run / "prepared.json")
    require(end["outcome"] == "completed" and end["context_intact"] and
            inventory(tool) == pre["tools"], "ineligible delivery")
    glb = run / "collected/delivery/creature.glb"
    require({"delivery/recipe.json", "run.json"} <= end["evidence"].keys(), "missing artifacts")
    expected = end["evidence"]["delivery/creature.glb"]
    brief = run / "input/BRIEF.json"
    out = run / "review"
    out.mkdir()
    views = out / "blind"
    result = json.loads(subprocess.check_output([verifier, glb, expected, brief, views], timeout=120))
    require(result["glb_sha256"] == expected, "verification mismatch")
    record(run / "verification.json", dict(verifier=digest(verifier), result=result,
           finish=digest(run / "finish.json"), state="pending_review" if result["automatic"] else "failed"))
    if not result["automatic"]:
        return result
    spec = read(brief)
    require(len(inventory(views)) == 24 + len(set(spec["cameras"])) + 12*len(spec["actions"]),
            "incomplete render set")
    require(all(k.endswith(".png") for k in inventory(views)), "review metadata leak")
    shutil.copytree(run / "input", out / "reveal")
    bound(run)
    record(run / "handoff.json", dict(id=pre["id"], glb=expected,
           verification=digest(run / "verification.json"), review=inventory(out)))
    return result


def blind_receipt(run, reviewer, observation):
    """Custodian records blind response first, before releasing the brief."""
    bound(run)
    h = read(run / "handoff.json")
    require(h["review"] == inventory(run / "review"), "review bytes changed")
    require(reviewer.strip() and observation.strip(), "missing blind response")
    record(run / "recognition.json", dict(handoff=digest(run / "handoff.json"),
           reviewer=reviewer, observation=observation, utc=time.time()))
    return run / "review/reveal"


def review_receipt(run, response):
    bound(run)
    blind = read(run / "recognition.json")
    h = read(run / "handoff.json")
    require(blind["handoff"] == digest(run / "handoff.json") and
            h["review"] == inventory(run / "review") and
            h["verification"] == digest(run / "verification.json") and
            read(run / "verification.json")["finish"] == digest(run / "finish.json"),
            "review chain changed")
    require(response["reviewer"] == blind["reviewer"] and
            response["recorded_before_reveal"] is True and
            isinstance(response["names_subject"], bool) and response["observations"].strip(),
            "incomplete review")
    for feature in read(run / "input/BRIEF.json")["required_features"]:
        require(isinstance(response["features"].get(feature), bool), "missing feature")
    record(run / "review.json", dict(receipt=response, utc=time.time(),
           recognition=digest(run / "recognition.json"), eligible=False))
