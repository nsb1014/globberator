"""Compose matched-speed walk playback from verify_walks.py dense GLBs."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def compare(binary, controls, output, pairs):
    with tempfile.TemporaryDirectory() as tmp:
        inputs = []
        speed = duration = None
        for view in ("side", "three_quarter"):
            for mode in ("legacy", "enabled"):
                folder = controls / f"{mode}-{pairs}"
                report = json.loads((folder / "creature.report.json").read_text())
                clip, = report["clips"]
                current = clip["speed"] * report["metersPerUnit"]
                if speed is None:
                    speed, duration = current, clip["duration"]
                assert abs(speed - current) < 1e-6 and abs(duration - clip["duration"]) < 1e-6
                video = Path(tmp) / f"{view}-{mode}.mp4"
                subprocess.run([binary, "video", "--glb", folder / report["glb"],
                                "--clips", "walk", "--view", view, "--seconds", str(2.9 * duration),
                                "--size", "480x320", "--fps", "30", "--no-label", "--out", video],
                               check=True, stdout=subprocess.DEVNULL)
                inputs.extend(["-i", video])
        filters = ("[0:v][1:v]hstack[side];[2:v][3:v]hstack[angle];"
                   "[side][angle]vstack,pad=960:688:0:48:color=0x162433")
        for x, label in [(16, "Legacy"), (496, "Coordinated")]:
            filters += (f",drawtext=text='{label}  /  {2*pairs} legs  /  {speed:.3f} m/s'"
                        f":x={x}:y=14:fontsize=18:fontcolor=white")
        subprocess.run(["ffmpeg", "-loglevel", "error", *inputs, "-filter_complex", filters,
                        "-c:v", "libx264", "-crf", "19", "-pix_fmt", "yuv420p", "-movflags",
                        "+faststart", output], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("controls", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--pairs", type=int, choices=[2, 3], default=2)
    args = parser.parse_args()
    compare(args.binary, args.controls, args.output, args.pairs)
