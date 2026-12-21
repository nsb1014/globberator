"""Run from rust/ after cargo build --locked --release --target TARGET."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

target = sys.argv[1]
platform, suffix, fmt = {
    "x86_64-unknown-linux-musl": ("linux-x64", "", "gztar"),
    "x86_64-unknown-linux-gnu": ("linux-gnu-x64", "", "gztar"),
    "x86_64-pc-windows-gnu": ("windows-x64", ".exe", "zip"),
}[target]
metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target
]))
packages = metadata["packages"]
version = next(p["version"] for p in packages if p["name"] == "gb-cli")
name = f"globberator-v{version}-{platform}"
dist = Path(metadata["target_directory"]) / "dist"
dist.mkdir(exist_ok=True)
binary = "globberator" + suffix
built = dist.parent / target / "release" / binary
if not built.is_file():
    raise SystemExit(
        f"Missing exact target binary {built}; build with `cargo build --locked --release --target {target}` first"
    )
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp) / name
    root.mkdir()
    shutil.copyfile(built, root / binary)
    (root / binary).chmod(0o755)
    shutil.copyfile("LICENSE", root / "LICENSE")
    shutil.copyfile("tools/cli-guide.md", root / "AGENTS.md")
    shutil.copyfile("viewer.html", root / "viewer.html")
    for folder in ["library", "examples"]:
        shutil.copytree(folder, root / folder, copy_function=shutil.copyfile)
    library = root / "library"
    hashes = {p.relative_to(library).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in library.rglob("*") if p.is_file() and p != library / "LOCK.json"}
    if hashes != json.loads((library / "LOCK.json").read_text()):
        raise SystemExit("Packaged library differs from LOCK.json")
    for package in packages:
        if package["source"]:
            dest = root / "licenses" / (package["name"] + "-" + package["version"])
            dest.mkdir(parents=True)
            for file in Path(package["manifest_path"]).parent.glob("LICENSE*"):
                if file.is_file():
                    shutil.copyfile(file, dest / file.name)
            if not any(dest.iterdir()):
                raise SystemExit(f"Missing license for {dest.name}")
    print(shutil.make_archive(str(dist / name), fmt, tmp, name))
