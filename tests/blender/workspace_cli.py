"""Exercise a portable two-stage workspace handoff through the real Blender launcher.

Run with host Python: python3 tests/blender/workspace_cli.py
Requires Blender on PATH and a graphics environment for Workbench renders.
"""
import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "tests" / "fixtures" / "workspace"
LAUNCHER = ["blender", "-b", "-t", "2", "--python-exit-code", "1", "-P", str(ROOT / "pf.py"), "--"]
ENV = {
    key: value for key, value in os.environ.items()
    if key != "GLOBBERATOR_WORKSPACE" and not key.endswith("_API_KEY")
}
PROJECT = "sprig"
RECIPE = "work/recipe.json"
REVIEW = "scratch/review"
REVIEW_RECORD = f"{REVIEW}/review.json"
VIEWS = ("front", "side", "threequarter", "head")
PATH_INPUT = "work/src/walk-path.json"
EXPORT = f"scratch/export/{PROJECT}.glb"
REPORT = f"scratch/export/{PROJECT}.report.json"
PROVENANCE = "work/src/build.json"
RESULT = "GLOBBERATOR_RESULT "


def pf(cwd, *args, workspace=None):
    env = dict(ENV)
    if workspace is not None:
        env["GLOBBERATOR_WORKSPACE"] = str(workspace)
    command = [*LAUNCHER, *map(str, args)]
    result = subprocess.run(command, cwd=cwd, env=env, text=True,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    assert result.returncode == 0, f"{shlex.join(command)}\n{result.stdout}"
    return result.stdout


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args], env=ENV)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def framework_inventory():
    names = git("ls-files", "-z", "--cached", "--others", "--exclude-standard",
                "--", "pf.py", "globberator").decode().split("\0")
    return {name: digest(ROOT / name) for name in names if name and (ROOT / name).is_file()}


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


def status(cwd, workspace, project, *labels):
    args = [arg for label in labels for arg in ("--verify", label)]
    output = pf(cwd, "project", "status", project, *args, workspace=workspace)
    records = [json.loads(line.removeprefix(RESULT)) for line in output.splitlines()
               if line.startswith(RESULT)]
    assert len(records) == 1, output
    record = records[0]
    assert record["format"] == "globberator.result" and record["version"] == 1, record
    assert record["project_health"] == "ok", record
    return record


def accepted_export(project_dir):
    pf(project_dir, "review", RECIPE, "--out", REVIEW)
    for view in VIEWS:
        assert (project_dir / REVIEW / f"{view}.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    # Fixture acceptance records the PNG smoke checks only.
    pf(project_dir, "review", RECIPE, "--out", REVIEW, "--accept", "Fixture PNG smoke checks")
    args = ("build", RECIPE, "--review", REVIEW_RECORD, "--path", PATH_INPUT,
            "--out", "scratch/export", "--formats", "glb", "--preview")
    pf(project_dir, *args)
    report = load(project_dir / REPORT)
    assert report["legs"] == 4, report["warnings"]
    assert report["path"]["clip"] == "walk_path", report["path"]
    assert report["path"]["finished"], report["path"]

    blender = subprocess.check_output(["blender", "--version"], env=ENV, text=True).splitlines()[0]
    head = git("rev-parse", "HEAD").decode().strip()
    dirty = bool(git("status", "--porcelain", "--", "pf.py", "globberator"))
    write(project_dir / PROVENANCE, {
        "commands": [
            f"pf review {RECIPE} --out {REVIEW}",
            f"pf review {RECIPE} --out {REVIEW} --accept 'Fixture PNG smoke checks'",
            f"pf {shlex.join(args)}",
        ],
        "runtime": f"{blender}. Globberator {head}",
        "limitations": ["Framework runtime has local changes"] if dirty else [],
    })


def save(project_dir, workspace, project, label):
    evidence = (REVIEW_RECORD, REPORT, *(f"{REVIEW}/{view}.png" for view in VIEWS))
    args = [arg for path in evidence for arg in ("--evidence", path)]
    pf(project_dir, "project", "save", project, label,
       "--deliverable", EXPORT, *args, "--provenance", PROVENANCE, workspace=workspace)


def revision_inventory(path):
    return {file.relative_to(path).as_posix(): digest(file)
            for file in path.rglob("*") if file.is_file()}


def verified_deliverable(cwd, workspace, project, label):
    current = status(cwd, workspace, project, label)
    row, = (record for record in current["revisions"] if record["label"] == label)
    assert row["integrity"] == "verified", current
    manifest_path = workspace / "projects" / project / row["manifest"]
    snapshot = manifest_path.parent
    manifest = load(manifest_path)
    deliverable, = (file for file in manifest["files"] if file["role"] == "deliverable")
    export = snapshot / deliverable["path"]
    assert digest(export) == deliverable["sha256"]
    assert export.stat().st_size == deliverable["size"]
    return snapshot, manifest, export


def check_playback(cwd, export, destination):
    pf(cwd, "audit", export, "--clip", "walk_path", "--frame-step", "4", "--out", destination)
    audit = load(destination)
    assert audit["sha256"] == digest(export)
    assert audit["clips"]["walk_path"]["playback"] == "moving", audit["clips"]


def prepare_first_fit(cwd, workspace):
    pf(cwd, "describe", "--part", "eye_camera")
    pf(cwd, "workspace", "init", "--workspace", workspace)
    pf(cwd, "project", "new", PROJECT, workspace=workspace)
    project_dir = workspace / "projects" / PROJECT
    for fixture in FIXTURES.iterdir():
        shutil.copyfile(fixture, project_dir / "work" / "src" / fixture.name)
    shutil.copyfile(FIXTURES / "leg-shape.json", project_dir / "work" / "references" / "shape-reference.json")
    fits = (("local-front", ".75", "-40", "1.22"), ("local-rear", ".23", "-45", "1"))
    for uid, position, angle, scale in fits:
        pf(project_dir, "attach", RECIPE, "work/src/leg-shape.json", "--uid", uid,
           "--u", position, "--theta", angle, "--scale", scale, "--out", "scratch/fitted.json")
        (project_dir / "scratch/fitted.json").replace(project_dir / RECIPE)
    first = load(project_dir / RECIPE)
    front, = (limb for limb in first["limbs"] if limb["uid"] == "local-front")
    assert front["segments"] == load(FIXTURES / "leg-shape.json")["segments"]
    assert not front.get("family")
    accepted_export(project_dir)
    save(project_dir, workspace, PROJECT, "first-fit")
    first_save, _, _ = verified_deliverable(cwd, workspace, PROJECT, "first-fit")
    return revision_inventory(first_save)


def revise_from_handoff(cwd, workspace, project, brief):
    live = status(cwd, workspace, project)
    saved, = live["revisions"]
    assert saved["integrity"] == "unverified", saved
    first_save, manifest, export = verified_deliverable(cwd, workspace, project, saved["label"])
    assert export.suffix == ".glb"
    assert manifest["provenance"]["commands"][-1].startswith("pf build ")
    assert f"--path {PATH_INPUT}" in manifest["provenance"]["commands"][-1]
    assert any(row["path"] == REVIEW_RECORD and row["role"] == "evidence" for row in manifest["files"])
    assert (first_save / "work/credits.md").is_file()
    project_dir = workspace / "projects" / project
    check_playback(cwd, export, project_dir / "scratch/audit-first.json")

    assert live["recipe_review"] == "accepted" and live["review_images"] == "complete", live
    reference_image = project_dir / REVIEW / "front.png"
    hidden_image = reference_image.with_suffix(".missing")
    reference_image.rename(hidden_image)
    missing = status(cwd, workspace, project)
    assert missing["recipe_review"] == "accepted" and missing["review_images"] == "incomplete", missing
    hidden_image.rename(reference_image)

    shape = project_dir / brief["source"]
    updated_shape = load(shape)
    updated_shape["radii"] = brief["radii"]
    write(shape, updated_shape)
    source_only = status(cwd, workspace, project)
    assert source_only["recipe_review"] == "accepted" and source_only["review_images"] == "complete", source_only

    ops_path = "work/src/revise-fit.json"
    write(project_dir / ops_path, [{"op": "set_limb", "uid": brief["uid"], "radii": brief["radii"]}])
    pf(project_dir, "apply", RECIPE, ops_path, "--out", "scratch/revised.json")
    (project_dir / "scratch/revised.json").replace(project_dir / RECIPE)
    changed = status(cwd, workspace, project)
    assert changed["recipe_review"] == "stale", changed
    old, = (limb for limb in load(first_save / RECIPE)["limbs"] if limb["uid"] == brief["uid"])
    new, = (limb for limb in load(project_dir / RECIPE)["limbs"] if limb["uid"] == brief["uid"])
    assert old["radii"] != new["radii"] == brief["radii"]
    assert old["segments"] == new["segments"]

    accepted_export(project_dir)
    save(project_dir, workspace, project, "second-fit")
    _, _, second_export = verified_deliverable(cwd, workspace, project, "second-fit")
    assert digest(export) != digest(second_export)
    check_playback(cwd, second_export, project_dir / "scratch/audit-second.json")


def main():
    before = framework_inventory()
    with tempfile.TemporaryDirectory(prefix="globberator-workspace-test-") as directory:
        cwd = Path(directory).resolve()
        workspace = cwd / "workspace"
        first_inventory = prepare_first_fit(cwd, workspace)
        moved = workspace.rename(cwd / "moved workspace with spaces")
        brief = {"uid": "local-front", "source": "work/src/leg-shape.json", "radii": [0.12, 0.096, 0.068, 0.052]}
        revise_from_handoff(cwd, moved, PROJECT, brief)
        final = status(cwd, moved, PROJECT, "first-fit", "second-fit")
        assert final["recipe_review"] == "accepted" and final["review_images"] == "complete", final
        assert {row["label"]: row["integrity"] for row in final["revisions"]} == {
            "first-fit": "verified", "second-fit": "verified"
        }, final
        first_save = moved / "projects" / PROJECT / "saved" / "first-fit"
        assert revision_inventory(first_save) == first_inventory
        assert not list(moved.rglob("inert_authoring.ran"))
    assert framework_inventory() == before
    print("Workspace handoff passed: both saved GLBs reimported and walk_path playback moved.")


if __name__ == "__main__":
    main()
