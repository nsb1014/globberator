"""Render the animation deck as portable pose sheets and a local catalog."""

import argparse
from collections import Counter
from filecmp import cmp
from functools import lru_cache
import json
import math
from pathlib import Path
from shutil import copyfile
import sys
from tempfile import TemporaryDirectory

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

PAPER = "#ecf1ee"
PANEL = "#f9fcfa"
GRID = "#e6ece9"
INK = "#182925"
MUTED = "#495e57"
ACCENT = "#007368"
PALETTE = {
    "body": ("#2b4942", "#d4e4db", 3.7),
    "head": ("#2b4942", "#d4e4db", 3.5),
    "limb": ("#2b4942", "#d4e4db", 4.7),
    "far": ("#839b92", "#edf2ee", 3.2),
    "accent": ("#007368", "#d1ede5", 3.2),
    "ground": ("#94aca0", "#edf2ee", 1.6),
    "waterline": ("#518ca4", "#e4f3fb", 2.2),
    "tail": ("#4c675b", "#d4e4db", 3.6),
}
SIZE = (1440, 906)
FRAME_COUNT = 8
SUBPIXELS = 3


@lru_cache(maxsize=None)
def font(size, weight="regular"):
    name = {"regular": "DejaVuSans.ttf", "bold": "DejaVuSans-Bold.ttf", "mono": "DejaVuSansMono.ttf"}[weight]
    try:
        return ImageFont.truetype(name, size)
    except OSError:
        return ImageFont.load_default(size=size)


def caption(value):
    return value.replace("_", " ").capitalize()


def fit_text(draw, text, width, *, size=22, weight="regular"):
    """Fit metadata to one line without truncating the underlying manifest."""
    face = font(size, weight)
    if draw.textlength(text, font=face) <= width:
        return text
    suffix = "…"
    shortened = ""
    for word in text.split():
        candidate = " ".join(filter(None, (shortened, word)))
        if draw.textlength(candidate + suffix, font=face) > width:
            break
        shortened = candidate
    # Keep a useful prefix even if a single unbroken word fills the line.
    if not shortened:
        for char in text:
            if draw.textlength(shortened + char + suffix, font=face) > width:
                break
            shortened += char
    return shortened.rstrip() + suffix


def check_frames(entry, frames):
    if len(frames) != FRAME_COUNT:
        raise ValueError(f"{entry['id']}: expected {FRAME_COUNT} frames, got {len(frames)}")
    signatures = set()
    for i, frame in enumerate(frames, 1):
        if not isinstance(frame["phase"], str) or not frame["phase"].strip() or not frame["paths"]:
            raise ValueError(f"{entry['id']}: frame {i} has no phase label or no pose")
        trace = []
        for path in frame["paths"]:
            role, points, closed = path["role"], path["points"], path["closed"]
            if role not in PALETTE or not isinstance(closed, bool):
                raise ValueError(f"{entry['id']}: invalid path style in frame {i}")
            if len(points) < (3 if closed else 2):
                raise ValueError(f"{entry['id']}: underspecified path in frame {i}")
            for x, y in points:
                if not (math.isfinite(x) and math.isfinite(y) and 0 <= x <= 1 and 0 <= y <= 1):
                    raise ValueError(f"{entry['id']}: out-of-frame point {(x, y)} in frame {i}")
            if role not in {"ground", "waterline"}:
                trace.append((role, closed, tuple((round(x, 5), round(y, 5)) for x, y in points)))
        if not trace:
            raise ValueError(f"{entry['id']}: frame {i} contains only the ground")
        signatures.add(tuple(trace))
    if len(signatures) < 2:
        raise ValueError(f"{entry['id']}: every frame repeats the same pose")
    return len(signatures)


def draw_pose(image, paths, bounds):
    left, top, width, height = bounds
    # Use the same mapping in every frame so vertical travel and limb
    # extension remain measurable across the sequence.
    layer = Image.new("RGBA", (width * SUBPIXELS, height * SUBPIXELS))
    draw = ImageDraw.Draw(layer)
    for path in paths:
        color, fill, thickness = PALETTE[path["role"]]
        stroke = max(1, round(thickness * SUBPIXELS))
        # Pixel margins keep the stroke from clipping at a normalized boundary.
        p = stroke / 2 + 1
        points = [(x * (layer.width - 2 * p - 1) + p, y * (layer.height - 2 * p - 1) + p)
                  for x, y in path["points"]]
        if path["closed"]:
            draw.polygon(points, fill=fill)
            points = [*points, points[0]]
        draw.line(points, fill=color, width=stroke, joint="curve")
        if not path["closed"]:
            radius = stroke / 2
            for x, y in (points[0], points[-1]):
                draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=color)
    layer = layer.resize((width, height), Image.Resampling.LANCZOS)
    image.paste(layer, (left, top), layer)


def frame_times(entry):
    divisor = FRAME_COUNT if entry["loop"] else FRAME_COUNT - 1
    return [round(i * entry["seconds"] / divisor, 3) for i in range(FRAME_COUNT)]


def render_sheet(entry, frames, output):
    image = Image.new("RGB", SIZE, PAPER)
    draw = ImageDraw.Draw(image)
    draw.line((48, 43, 100, 43), fill=ACCENT, width=4)
    header = f"{caption(entry['archetype'])}  /  {caption(entry['category'])}"
    draw.text((48, 58), header, font=font(18, "bold"), fill=ACCENT)
    draw.text((45, 82), fit_text(draw, entry["title"], 1344, size=50, weight="bold"),
              font=font(50, "bold"), fill=INK)
    notes = fit_text(draw, entry["notes"], 1324, size=20)
    draw.text((48, 153), notes, font=font(20), fill=MUTED)

    for i, (frame, time) in enumerate(zip(frames, frame_times(entry)), 1):
        left = 48 + ((i - 1) % 4) * 340
        top = 200 + ((i - 1) // 4) * 293
        draw.rounded_rectangle((left, top, left + 324, top + 274), radius=13, fill=PANEL, outline="#d2ddd6")
        draw.text((left + 13, top + 12), f"{i:02d}", font=font(14, "mono"), fill=ACCENT)
        draw.text((left + 309, top + 12), f"{time:.2f} s", font=font(14, "mono"), fill=MUTED, anchor="ra")
        art_left, art_top, art_width, art_height = left + 24, top + 43, 276, 204
        for x in range(art_left + 14, art_left + art_width, 22):
            draw.line((x, art_top, x, art_top + art_height), fill=GRID)
        for y in range(art_top + 14, art_top + art_height, 22):
            draw.line((art_left, y, art_left + art_width, y), fill=GRID)
        draw_pose(image, frame["paths"], (art_left, art_top, art_width, art_height))
        phase = fit_text(draw, frame["phase"], 298, size=15, weight="bold")
        draw.text((left + 162, top + 249), phase, font=font(15, "bold"), fill=INK, anchor="ma")

    text = f"{entry['seconds']:.2f} s  /  {'Loop' if entry['loop'] else 'One-shot'}"
    draw.text((48, 799), text, font=font(16, "mono"), fill=INK)
    draw.text((1391, 799), entry["id"], font=font(16, "mono"), fill=MUTED, anchor="ra")
    draw.text((48, 832), "Original authored schematic", font=font(18, "bold"), fill=ACCENT)

    output.parent.mkdir(parents=True, exist_ok=True)
    # Palette encoding keeps the deck small while preserving fine line work.
    image.quantize(colors=256, dither=Image.Dither.NONE).save(output, compress_level=7)
    with Image.open(output) as saved:
        if saved.size != SIZE or saved.format != "PNG":
            raise ValueError(f"{output}: sheet format or dimensions changed")
        saved.verify()


INDEX = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Creature motion library</title>
<style>
*{box-sizing:border-box}
:root{color-scheme:light;--ink:#182925;--muted:#495e57;--accent:#006b60;--paper:#ecf1ee}
body{max-width:1440px;margin:0 auto;padding:clamp(20px,4.5vw,68px);font:16px/1.5 system-ui,sans-serif;color:var(--ink);background:var(--paper)}
header{margin-bottom:30px;border-top:4px solid var(--accent);padding-top:24px}
h1{font-size:clamp(36px,6vw,68px);letter-spacing:-.055em;line-height:1.04;margin:0 0 .25em}
header p{margin:.55em 0;color:var(--muted);max-width:70ch}
header nav{display:flex;gap:20px;margin-top:14px;flex-wrap:wrap}
a{color:var(--accent);text-underline-offset:3px}
.filters{display:grid;grid-template-columns:2fr 1fr 1fr 1fr 1fr;gap:12px;border-block:1px solid #becdc4;padding:18px 0}
label{display:grid;align-content:start;gap:6px;font-size:14px;font-weight:650}
input,select,button{font:inherit;color:inherit;border:1px solid #a7bcb1;border-radius:5px;background:#fbfdfa;padding:10px;min-width:0}
:focus-visible{outline:3px solid #007368;outline-offset:3px}
#count{margin:14px 0;color:var(--muted)}
#grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,315px),1fr));align-items:start;gap:18px}
article{background:#fbfdfa;border:1px solid #ccd9d0;border-radius:10px;overflow:hidden}
article img{width:100%;height:auto;display:block;border-bottom:1px solid #ccd9d0}
.details{padding:14px 16px 16px}
h2{font-size:20px;line-height:1.2;margin:5px 0 8px}
.meta{color:var(--muted);font-size:13px;margin:0}
.note{margin:.5em 0;font-size:14px}
details{font-size:14px;color:var(--muted)}
summary{cursor:pointer}
#more{margin-top:22px;cursor:pointer;font-weight:650}
@media(max-width:880px){.filters{grid-template-columns:1fr 1fr}.filters label:first-child{grid-column:1/-1}}
</style>
</head>
<body>
<header>
<h1>Creature motion library</h1>
<p>Frame-by-frame pose studies grouped by creature type. Open a sheet to inspect its timing. An existing clip binding means the bake command can use that action on a compatible rig.</p>
<nav aria-label="Library documentation">
<a href="manifest.json">Manifest</a>__CHECKLIST_LINK__
</nav>
</header>
<main>
<section class="filters" aria-label="Filter studies">
<label>Find a motion<input type="search" id="query" placeholder="Gallop, feed, hover…"></label>
<label>Creature type<select id="archetype"><option value="">All creature types</option></select></label>
<label>Action type<select id="category"><option value="">All action types</option></select></label>
<label>Clip binding<select id="binding"><option value="">All studies</option><option value="native">Existing clip</option><option value="study">Reference sheet only</option></select></label>
</section>
<p id="count" role="status" aria-live="polite"></p>
<section id="grid" aria-label="Motion studies"></section>
<button id="more" type="button">Show more</button>
<noscript>Open <a href="manifest.json">the manifest</a> for sheet paths and motion details.</noscript>
</main>
<script type="application/json" id="library-data">__LIBRARY_DATA__</script>
<script>
const entries = JSON.parse(document.getElementById("library-data").textContent);
const inputs = ["query","archetype","category","binding"].map(id=>document.getElementById(id));
const [query, archetype, category, binding] = inputs;
const grid = document.getElementById("grid");
const count = document.getElementById("count");
const more = document.getElementById("more");
const pretty = s => s.replaceAll("_"," ").replace(/^./, c=>c.toUpperCase());
const node = (tag,text,cls) => {
  const element = document.createElement(tag);
  if (text) element.textContent=text;
  if (cls) element.className=cls;
  return element;
};
for(const [select,key] of [[archetype,"archetype"],[category,"category"]]){
  for(const value of [...new Set(entries.map(entry=>entry[key]))].sort()) {
    const option=node("option",pretty(value)); option.value=value; select.append(option);
  }
}
function card(entry) {
  const article=node("article");
  const link=node("a");
  link.href=entry.sheet;
  link.setAttribute("aria-label","Open sheet for " + entry.title + " (" + pretty(entry.archetype) + ")");
  const image=node("img");
  image.src=entry.sheet; image.loading="lazy"; image.decoding="async"; image.width=1440; image.height=906;
  image.alt=entry.title + " frame sheet";
  link.append(image); article.append(link);
  const details=node("div",null,"details");
  details.append(node("p",pretty(entry.archetype)+" · "+pretty(entry.category),"meta"));
  const title=node("h2");
  const titleLink=node("a",entry.title); titleLink.href=entry.sheet;
  title.append(titleLink); details.append(title);
  details.append(node("p",entry.seconds.toFixed(2)+" s · "+(entry.loop?"Loop":"One-shot")+
      " · "+(entry.native_clip?"Existing clip: "+entry.native_clip:"Reference sheet only"),"meta"));
  details.append(node("p",entry.notes,"note"));
  details.append(node("p","Original authored schematic","meta"));
  article.append(details);
  return article;
}
let limit=24;
function redraw() {
  const needle=query.value.trim().toLowerCase();
  const filtered=entries.filter(e=>
    (!archetype.value || e.archetype===archetype.value) &&
    (!category.value || e.category===category.value) &&
    (!binding.value || (binding.value==="native")===Boolean(e.native_clip)) &&
    (!needle || [e.id, e.title, e.notes].filter(Boolean).join(" ").toLowerCase().includes(needle)));
  grid.replaceChildren(...filtered.slice(0,limit).map(card));
  count.textContent=filtered.length
    ? "Showing " + Math.min(limit,filtered.length) + " of " + filtered.length + " studies"
    : "No studies match these filters.";
  more.hidden=filtered.length<=limit;
}
for(const input of inputs) input.addEventListener(input===query?"input":"change",()=>{limit=24; redraw()});
more.addEventListener("click",()=>{limit+=24; redraw()});
redraw();
</script>
</body>
</html>
"""


def build_library(entries, make_frames, output):
    records = []
    for entry in sorted(entries, key=lambda item: (item["archetype"], item["category"], item["action"])):
        frames = make_frames(entry, count=FRAME_COUNT)
        distinct = check_frames(entry, frames)
        rel = Path("sheets") / entry["archetype"] / f"{entry['action']}.png"
        render_sheet(entry, frames, output / rel)
        records.append(dict(entry, sheet=rel.as_posix(), frame_count=FRAME_COUNT,
                            distinct_frames=distinct, frame_times=frame_times(entry),
                            phases=[frame["phase"] for frame in frames]))
    manifest = {
        "schema_version": 1,
        "count": len(records),
        "archetypes": dict(sorted(Counter(e["archetype"] for e in records).items())),
        "categories": dict(sorted(Counter(e["category"] for e in records).items())),
        "existing_clip_bindings": sum(bool(e.get("native_clip")) for e in records),
        "entries": records,
    }
    (output / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    embedded = json.dumps(records, ensure_ascii=False).replace("<", "\\u003c")
    checklist = '<a href="CHECKLIST.md">Coverage checklist</a>' if (output / "CHECKLIST.md").is_file() else ""
    html = INDEX.replace("__CHECKLIST_LINK__", checklist).replace("__LIBRARY_DATA__", embedded)
    (output / "index.html").write_text(html, encoding="utf-8")
    return manifest


def check_library(entries, make_frames, output):
    """Regenerate the artifacts without modifying the requested directory."""
    with TemporaryDirectory() as directory:
        expected = Path(directory)
        if (output / "CHECKLIST.md").is_file():
            copyfile(output / "CHECKLIST.md", expected / "CHECKLIST.md")
        manifest = build_library(entries, make_frames, expected)
        expected_sheets = {Path(entry["sheet"]) for entry in manifest["entries"]}
        actual_sheets = {path.relative_to(output) for path in (output / "sheets").rglob("*.png")}
        differences = [f"extra: {path}" for path in sorted(actual_sheets - expected_sheets)]
        for path in sorted(expected_sheets | {Path("index.html"), Path("manifest.json")}):
            actual = output / path
            if not actual.is_file():
                differences.append(f"missing: {path}")
            elif not cmp(actual, expected / path, shallow=False):
                differences.append(f"changed: {path}")
        return manifest["count"], differences


def main(argv=None):
    from globberator.animation_catalog import load_catalog
    from globberator.animation_studies import frames

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, default=ROOT / "animation_library",
                        help="directory containing the JSON motion decks")
    parser.add_argument("--out", type=Path, default=ROOT / "animation_library",
                        help="destination for sheets and indexes")
    parser.add_argument("--check", action="store_true", help="verify generated artifacts without overwriting them")
    args = parser.parse_args(argv)
    entries = load_catalog(args.catalog)
    if not entries:
        parser.error("the animation catalog is empty")
    if args.check:
        count, differences = check_library(entries, frames, args.out)
        if differences:
            print("\n".join(differences), file=sys.stderr)
            parser.exit(1, "Animation artifacts are out of date. Rerun without --check.\n")
        print(f"Verified {count} current PNG pose sheets, the index, and the manifest.")
        return
    args.out.mkdir(parents=True, exist_ok=True)
    manifest = build_library(entries, frames, args.out)
    print(f"Rendered {manifest['count']} verified PNG pose sheets in {args.out.resolve()}")


if __name__ == "__main__":
    main()
