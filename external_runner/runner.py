"""Custodian-side external readiness protocol. No public score or author launch."""
import hashlib
import json
import os
import stat
import math
from pathlib import PureWindowsPath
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


def scan(root, target=None):
    """Walk the stopped, exclusively held tree without dereferencing links."""
    files, anomalies = {}, []

    def visit(p):
        name = p.relative_to(root).as_posix()
        info = p.lstat()
        if stat.S_ISLNK(info.st_mode):
            problem = "symlink"
        elif getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            problem = "reparse_point"
        elif stat.S_ISDIR(info.st_mode):
            if target:
                (target / name).mkdir()
            for child in sorted(p.iterdir()):
                visit(child)
            return
        elif not stat.S_ISREG(info.st_mode):
            problem = "special"
        elif info.st_nlink != 1:
            problem = "hardlink"
        else:
            if target:
                shutil.copyfile(p, target / name, follow_symlinks=False)
            files[name] = digest(p)
            return
        anomalies.append({"path": name, "type": problem})

    visit(root)
    return files, anomalies


def inventory(root):
    files, anomalies = scan(root)
    require(not anomalies, "link or special file in tree")
    return files


def check_members(archive):
    seen = set()
    if isinstance(archive, zipfile.ZipFile):
        entries = archive.infolist()
    else:
        entries = archive.getmembers()
    for entry in entries:
        if isinstance(entry, zipfile.ZipInfo):
            raw = entry.orig_filename
            mode = stat.S_IFMT(entry.external_attr >> 16)
            require(mode in (0, stat.S_IFDIR if entry.is_dir() else stat.S_IFREG)
                    and not entry.external_attr & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                    "non-regular ZIP member")
        else:
            raw = entry.name
            require(entry.isfile() or entry.isdir(), "non-regular tar member")
        name = raw.removesuffix("/")
        require(name and not PureWindowsPath(name).anchor and "\\" not in name
                and all(part not in ("", ".", "..") and not part.endswith((" ", "."))
                        and not PureWindowsPath(part).is_reserved()
                        and not re.search(r'[<>:"|?*\x00-\x1f]', part)
                        for part in name.split("/")), "invalid archive path")
        require(name.casefold() not in seen, "duplicate archive path")
        seen.add(name.casefold())


def validate_brief(brief, files):
    def number(v):
        return type(v) in (float, int) and math.isfinite(v)

    def names(v):
        return isinstance(v, list) and v and all(isinstance(x, str) and x.strip()
                                                 for x in v) and len(set(v)) == len(v)

    require(isinstance(brief, dict) and isinstance(brief.get("id"), str)
            and brief["id"].strip() and isinstance(brief.get("brief"), str)
            and brief["brief"].strip(), "missing identity or brief")
    actions = brief.get("actions")
    require(names(actions) and actions[0] == "idle"
            and all(re.fullmatch("[A-Za-z0-9_-]+", x) for x in actions), "actions")
    require(names(brief.get("required_features")), "features")
    require(names(brief.get("cameras")) and set(brief["cameras"]) <=
            {"side", "front", "top", "three_quarter"}, "camera")
    scale = brief.get("scale")
    require(isinstance(scale, dict) and number(scale.get("body_length_m"))
            and scale["body_length_m"] > 0, "scale")
    rules = brief.get("acceptance")
    require(isinstance(rules, list) and rules, "acceptance")
    for rule in rules:
        require(isinstance(rule, dict) and rule.get("id") in
                ("height_to_length", "ground_contacts"), "measure")
        bounds = rule.get("range")
        require(isinstance(bounds, list) and len(bounds) == 2 and all(map(number, bounds))
                and bounds[0] <= bounds[1] and number(rule.get("tolerance"))
                and rule["tolerance"] >= 0, "range or tolerance")
        # Same first non-idle rule as benchmark::locomotion_action.
        require(rule["id"] != "ground_contacts" or len(actions) > 1, "locomotion")
    refs = brief.get("references", [])
    if isinstance(refs, dict):
        require(set(refs) <= {"images", "text_only"} and isinstance(refs.get("images"), list)
                and refs.get("text_only", not refs["images"]) is (not refs["images"]),
                "reference declaration")
        refs = refs["images"]
    require(isinstance(refs, list), "references")
    paths = set()
    for ref in refs:
        require(isinstance(ref, dict) and all(isinstance(ref.get(k), str) and ref[k].strip()
                for k in ("path", "source", "permission")), "reference attribution")
        path = ref["path"]
        require(path.startswith("references/") and path in files and path not in paths,
                "missing or duplicate reference")
        paths.add(path)
    require(paths == set(files) - {"BRIEF.json"}, "undeclared reference")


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
                check_members(z)
                z.extractall(tmp)
        else:
            with tarfile.open(archive, "r:gz") as t:
                check_members(t)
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
    validate_brief(brief, files)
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
            finish["log"] = digest(run / "process.log")
            keep = run / "collected"
            files, anomalies = scan(pack, keep)
            finish["anomalies"] = anomalies
            finish["context_intact"] = (inventory(run / "input") == pre["inputs"]
                and inventory(tool) == pre["tools"]
                and {k: v for k, v in files.items() if k.startswith("workspace/")} == pre["context"])
            require(inventory(keep) == files, "snapshot changed")
            finish.update(collected=True, evidence=files)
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


def publish(run, name, build):
    """One custodian writer. Rename only a complete, sealed directory."""
    destination = run / name
    require(not destination.exists(), "receipt already committed")
    with tempfile.TemporaryDirectory(dir=run, prefix=".pending-") as tmp:
        stage = Path(tmp) / name
        stage.mkdir()
        build(stage)
        record(stage / "seal.json", inventory(stage))
        stage.rename(destination)


def sealed(folder):
    actual = inventory(folder)
    expected = read(folder / "seal.json")
    del actual["seal.json"]
    require(actual == expected, "receipt contents changed")


def author_report(run, end):
    note = {"blocked_requirements": [], "assisted_with": [], "diagnostics": []}
    try:
        if "run.json" not in end["evidence"]:
            raise ValueError("missing run.json")
        raw = read(run / "collected/run.json")
        json.dumps(raw, allow_nan=False)
        require(isinstance(raw, dict), "expected author report object")
        for key in ("blocked_requirements", "assisted_with", "external_interventions"):
            values = raw.get(key, [])
            if not isinstance(values, list):
                note["diagnostics"].append("invalid " + key)
            else:
                note[key] = values
        if raw.get("feedback_before_first_score") is not None and raw["feedback_before_first_score"] is not False:
            note["diagnostics"].append("feedback reported before scoring")
    except (ValueError, RecursionError) as exc:
        note["diagnostics"].append("unusable author report: " + str(exc))
    return note


def disposition(result, note):
    if not result["automatic"]:
        return "failed"
    if note["blocked_requirements"]:
        return "blocked"
    if note["assisted_with"] or note.get("external_interventions"):
        return "assisted"
    if note["diagnostics"]:
        return "needs_adjudication"
    return "pending_review"


def verify(run, tool, verifier):
    end = bound(run)
    pre = read(run / "prepared.json")
    require(end["outcome"] == "completed" and end["context_intact"] and
            inventory(tool) == pre["tools"], "ineligible delivery")
    note = author_report(run, end)
    if end["anomalies"]:
        note["diagnostics"].append("snapshot anomalies require adjudication")
    glb = run / "collected/delivery/creature.glb"
    expected = end["evidence"].get("delivery/creature.glb")
    brief = run / "input/BRIEF.json"

    def build(stage):
        views = stage / "review/blind"
        if expected is None or "delivery/recipe.json" not in end["evidence"]:
            result = dict(automatic=False, reason="missing delivery GLB or recipe", glb_sha256=expected)
        else:
            work = stage / "rendered"
            result = json.loads(subprocess.check_output(
                [verifier, glb, expected, brief, work], timeout=120))
            require(result["glb_sha256"] == expected and type(result["automatic"]) is bool,
                    "verification mismatch")
        state = disposition(result, note)
        record(stage / "verification.json", dict(verifier=digest(verifier), result=result,
               finish=digest(run / "finish.json"), state=state, author=note, eligible=False))
        if state == "pending_review":
            spec = read(brief)
            require(len(inventory(work)) == 24 + len(spec["cameras"]) + 12*len(spec["actions"]),
                    "incomplete render set")
            require(all(k.endswith(".png") for k in inventory(work)), "review metadata leak")
            views.parent.mkdir()
            work.rename(views)
            shutil.copytree(run / "input", stage / "review/reveal")
            record(stage / "handoff.json", dict(id=pre["id"], glb=expected,
                   verification=digest(stage / "verification.json"), review=inventory(stage / "review")))
        elif (stage / "rendered").exists():
            shutil.rmtree(stage / "rendered")
        bound(run)

    publish(run, "assessment", build)
    return read(run / "assessment/verification.json")["result"]


def check_response(run, blind, response):
    require(response["reviewer"] == blind["reviewer"] and
            response["recorded_before_reveal"] is True and
            isinstance(response["names_subject"], bool) and response["observations"].strip(),
            "incomplete review")
    for feature in read(run / "input/BRIEF.json")["required_features"]:
        require(isinstance(response["features"].get(feature), bool), "missing feature")


def status(run):
    end = bound(run)
    a, b, c = (run / key for key in ("assessment", "recognition", "decision"))
    if not a.exists():
        require(not b.exists() and not c.exists(), "missing assessment")
        if end["outcome"] != "completed":
            return end["outcome"]
        return "unverified" if end["context_intact"] else "invalid"
    require(end["context_intact"] and end["outcome"] == "completed", "unexpected assessment")
    sealed(a)
    v = read(a / "verification.json")
    expected = end["evidence"].get("delivery/creature.glb")
    require(v["finish"] == digest(run / "finish.json") and v["result"]["glb_sha256"] == expected
            and v["state"] == disposition(v["result"], v["author"]), "verification changed")
    if v["state"] != "pending_review":
        require(not (a / "handoff.json").exists() and not b.exists() and not c.exists(),
                "unexpected review")
        return v["state"]
    h = read(a / "handoff.json")
    require(h["id"] == end["id"] and h["glb"] == expected and
            h["review"] == inventory(a / "review") and
            h["verification"] == digest(a / "verification.json"), "handoff mismatch")
    if not b.exists():
        require(not c.exists(), "missing recognition")
        return "pending_review"
    sealed(b)
    blind = read(b / "recognition.json")
    require(blind["handoff"] == digest(a / "handoff.json"), "blind receipt changed")
    if not c.exists():
        return "pending_features"
    sealed(c)
    decision = read(c / "review.json")
    require(decision["recognition"] == digest(b / "recognition.json"), "decision changed")
    response = decision["receipt"]
    check_response(run, blind, response)
    return "reviewed" if response["names_subject"] and all(response["features"].values()) else "review_failed"


def ledger(vault):
    rows = []
    for run in sorted(vault.iterdir()):
        if not (run / "start.json").exists():
            continue
        state = "unfinished"
        if (run / "finish.json").exists():
            try:
                state = status(run)
            except (ValueError, OSError, KeyError, TypeError, AttributeError, RecursionError):
                state = "invalid"
        rows.append({"key": run.name, "outcome": state, "eligible": False})
    return rows


def blind_receipt(run, reviewer, observation):
    require(status(run) == "pending_review", "not ready for recognition")
    require(reviewer.strip() and observation.strip(), "missing blind response")
    publish(run, "recognition", lambda folder: record(folder / "recognition.json",
            dict(handoff=digest(run / "assessment/handoff.json"),
                 reviewer=reviewer, observation=observation, utc=time.time())))
    return run / "assessment/review/reveal"


def review_receipt(run, response):
    require(status(run) == "pending_features", "not ready for feature review")
    path = run / "recognition/recognition.json"
    check_response(run, read(path), response)
    publish(run, "decision", lambda folder: record(folder / "review.json",
            dict(receipt=response, utc=time.time(), recognition=digest(path), eligible=False)))
