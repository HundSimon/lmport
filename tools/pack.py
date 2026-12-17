# SPDX-License-Identifier: GPL-3.0-or-later
"""Build a game pack (game.pak) from an original LiveMaker game exe.

Usage: uv run tools/pack.py <game.exe> <out_dir>
       uv run tools/pack.py --font <game.pak>   (refresh the font subset)

Steps: extract the exe's archive with pylivemaker, compile every LSB script
into a compact JSON IR, convert GAL images to PNG, parse LPM menus, copy
audio and LiveCinema files, then write everything into one flat pak file
that the player reads (on Android straight from APK assets).

Pak layout (little endian):
  b"LMPK" u32 version=1 u32 count
  count x { u16 name_len, name (utf-8), u64 offset, u64 length }
  data...
Names are normalized: lower case, forward slashes.
"""

import enum
import io
import os
import json
import shutil
import struct
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

import numpy
from PIL import Image

import livemaker.GalImagePlugin  # noqa: F401 - registers the GAL decoder
from livemaker.lpb import LMProject
from livemaker.lsb import LMScript


def norm(name):
    return name.replace("\\", "/").lower()


# ---------------------------------------------------------------- scripts


def param(p):
    t, v = p.type.name, p.value
    if t == "Var":
        return ["v", v]
    if t == "Int":
        return ["i", int(v)]
    if t == "Float":
        return ["f", float(numpy.asarray(v).reshape(-1)[0])]
    if t == "Flag":
        return ["b", int(v)]
    return ["s", "" if v is None else str(v)]


def raw_param(p):
    t, v = str(p.type), p.value
    return {"Var": ["v", v], "Int": ["i", v], "Float": ["f", v], "Flag": ["b", v]}.get(t, ["s", "" if v is None else str(v)])


def parser(lp):
    if lp is None:
        return None
    return [
        [op.type.name, op.name, op.func.name if op.func is not None else None, [param(p) for p in op.operands]]
        for op in lp.entries
    ]


def plain(v):
    """Generic conversion for the rare argument types."""
    if isinstance(v, enum.Enum):
        return v.name
    if v is None or isinstance(v, (bool, int, str)):
        return v
    if isinstance(v, numpy.ndarray):
        return [plain(x) for x in v.tolist()]
    if isinstance(v, (float, numpy.floating)):
        return float(v)
    if isinstance(v, numpy.integer):
        return int(v)
    if isinstance(v, (list, tuple)):
        return [plain(x) for x in v]
    if isinstance(v, dict):
        return {str(k): plain(x) for k, x in v.items()}
    cls = type(v).__name__
    if cls == "LiveParser":
        return {"$p": parser(v)}
    if hasattr(v, "entries") and isinstance(getattr(v, "entries"), list) and all(hasattr(x, "operands") for x in v.entries):
        # A raw construct parser (some command args are not wrapped in LiveParser).
        return [
            [str(op.type), op.name, None if op.func is None else str(op.func), [raw_param(p) for p in op.operands]]
            for op in v.entries
        ]
    if hasattr(v, "__dict__"):
        out = {"$": cls}
        for k, x in vars(v).items():
            if not k.startswith("_"):
                out[k] = plain(x)
        return out
    return str(v)


def tpword(tw):
    body = []
    for g in tw._body:
        cls = type(g).__name__
        cond = getattr(g, "condition", None)
        if cls == "TWdChar":
            key = (g.text_speed, g.decorator, cond, g.link, g.link_name or "")
            if body and body[-1][0] == "t" and tuple(body[-1][2:]) == key:
                body[-1][1] += g.ch
            else:
                body.append(["t", g.ch, *key])
        elif cls == "TWdOpeReturn":
            body.append(["r", int(g.break_type), cond])
        elif cls == "TWdOpeEvent":
            body.append(["e", g.event, cond])
        elif cls == "TWdOpeVar":
            body.append(["v", g.name, g.decorator, cond])
        else:
            body.append(["x", cls, plain({k: v for k, v in vars(g).items() if not k.startswith("_")})])
    return {
        "dec": [plain(d) for d in (tw.decorators or [])],
        "cond": [plain(c) for c in (tw.conditions or [])],
        "links": [plain(lk) for lk in (tw.links or [])],
        "body": body,
    }


def command(c):
    a = {}
    for k, v in c.args.items():
        if v is None:
            continue
        cls = type(v).__name__
        if cls == "LiveParser":
            a[k] = parser(v)
        elif cls == "LiveParserArray":
            a[k] = [parser(p) for p in v.parsers]
        elif cls == "LabelReference":
            a[k] = [norm(str(v.Page)), v.Label]
        elif cls == "TpWord":
            a[k] = tpword(v)
        else:
            a[k] = plain(v)
    out = {"t": c.type.name, "n": c.Indent, "a": a}
    if c.Mute:
        out["m"] = 1
    return out


def compile_scripts(src):
    scripts = {}
    for p in sorted(src.rglob("*")):
        if p.suffix.lower() == ".lsb":
            lsb = LMScript.from_file(str(p))
            scripts[norm(str(p.relative_to(src)))] = [command(c) for c in lsb.commands]
    return scripts


# ---------------------------------------------------------------- images


def gal_frames(path):
    im = Image.open(path)
    n = getattr(im, "n_frames", 1)
    frames = []
    for i in range(n):
        try:
            im.seek(i)
            im.load()
            frames.append(im.convert("RGBA") if im.mode != "RGB" else im.copy())
        except Exception:  # noqa: BLE001 - plugin can't decode every frame
            break
    if not frames:
        im = Image.open(path)
        im.load()
        frames = [im.convert("RGBA") if im.mode != "RGB" else im]
    return frames


def png_bytes(im):
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=False, compress_level=6)
    return buf.getvalue()


# ---------------------------------------------------------------- menus


def lpm(path):
    raw = path.read_bytes()
    text = raw.decode("cp932", errors="replace")
    text = text.split("?>", 1)[1] if text.startswith("<?xml") else text
    root = ET.fromstring(text)

    def node(e):
        kids = list(e)
        if not kids:
            return e.text or ""
        d = {}
        for k in kids:
            v = node(k)
            if k.tag in d:
                if not isinstance(d[k.tag], list) or k.tag != "Item":
                    d[k.tag] = [d[k.tag]] if not isinstance(d[k.tag], list) else d[k.tag]
                d[k.tag].append(v)
            else:
                d[k.tag] = [v] if k.tag == "Item" else v
        return d

    return node(root)


# ---------------------------------------------------------------- main


# Any Noto Sans CJK (or other CJK) .ttc/.otf works; the first face is used.
FONT_SRC = os.environ.get("VNPORT_FONT", "/usr/share/fonts/noto-cjk/NotoSansCJK-Light.ttc")


def font_subset(entries, src=FONT_SRC):
    """Subset a CJK font to the characters the game can show."""
    from fontTools import subset
    from fontTools.ttLib import TTCollection

    chars = set(chr(c) for c in range(0x20, 0x7F))
    chars |= set("…‥―ー─「」『』（）！？、。・〜～“”‘’　✓")
    for n, data in entries.items():
        if n == "scripts.json" or n.endswith(".txt") or n.endswith(".lpm.json"):
            chars |= set(data.decode("utf-8", errors="ignore"))
    chars = {c for c in chars if ord(c) >= 0x20}
    from fontTools.ttLib import TTFont

    font = TTCollection(src).fonts[0] if src.lower().endswith(".ttc") else TTFont(src)  # Japanese face first
    opts = subset.Options()
    opts.layout_features = ["kern", "palt"]
    opts.name_IDs = ["*"]
    opts.hinting = False
    sub = subset.Subsetter(opts)
    sub.populate(text="".join(sorted(chars)))
    sub.subset(font)
    buf = io.BytesIO()
    font.save(buf)
    return buf.getvalue()


def write_pak(entries, path):
    names = sorted(entries)
    header = io.BytesIO()
    index_size = 12 + sum(2 + len(n.encode()) + 16 for n in names)
    off = index_size
    header.write(b"LMPK" + struct.pack("<II", 1, len(names)))
    for n in names:
        nb = n.encode()
        header.write(struct.pack("<H", len(nb)) + nb + struct.pack("<QQ", off, len(entries[n])))
        off += len(entries[n])
    with open(path, "wb") as f:
        f.write(header.getvalue())
        for n in names:
            f.write(entries[n])
    return len(names), off


def read_pak(path):
    entries = {}
    with open(path, "rb") as f:
        assert f.read(4) == b"LMPK"
        _ver, count = struct.unpack("<II", f.read(8))
        idx = []
        for _ in range(count):
            (ln,) = struct.unpack("<H", f.read(2))
            name = f.read(ln).decode()
            off, size = struct.unpack("<QQ", f.read(16))
            idx.append((name, off, size))
        for name, off, size in idx:
            f.seek(off)
            entries[name] = f.read(size)
    return entries


def main():
    if sys.argv[1] == "--font":
        # Re-pack an existing pak with a fresh font subset.
        pak = Path(sys.argv[2])
        entries = read_pak(pak)
        entries["font.ttf"] = font_subset(entries)
        n, size = write_pak(entries, pak)
        print(f"{pak}: {n} entries, {size / 1048576:.1f} MiB, font {len(entries['font.ttf']) // 1024} KiB")
        return
    exe, out = Path(sys.argv[1]), Path(sys.argv[2])
    work = out / "extracted"
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    subprocess.run(["lmar", "x", str(exe), "-o", str(work)], check=True, capture_output=True)

    entries = {}
    meta_images = {}

    proj = LMProject.from_file(str(work / "live.lpb"))
    settings = [{"name": s["name"], "type": s["type"], "value": plain(s["value"])} for s in proj.system_settings]

    scripts = compile_scripts(work)
    entries["scripts.json"] = json.dumps(scripts, ensure_ascii=False, separators=(",", ":")).encode()

    width, height = 1024, 768
    for p in sorted(work.rglob("*")):
        if not p.is_file():
            continue
        rel = norm(str(p.relative_to(work)))
        ext = p.suffix.lower()
        if ext == ".gal":
            frames = gal_frames(p)
            meta_images[rel] = {"w": frames[0].width, "h": frames[0].height, "frames": len(frames)}
            for i, f in enumerate(frames):
                entries[f"img/{rel}#{i}.png"] = png_bytes(f)
        elif ext == ".lpm":
            m = lpm(p)
            entries[rel + ".json"] = json.dumps(m, ensure_ascii=False).encode()
            if "Width" in m and rel.endswith("タイトルコントロール.lpm"):
                width, height = int(m["Width"]), int(m["Height"])
        elif ext == ".txt":
            entries[rel] = p.read_bytes().decode("cp932", errors="replace").encode()
        elif ext in (".ogg", ".wav", ".lcm", ".cur", ".dat"):
            entries[rel] = p.read_bytes()

    game = {
        "title": proj.project_name,
        "width": width,
        "height": height,
        "init": norm(proj.init_lsb),
        "exit": norm(proj.exit_lsb),
        "settings": settings,
        "images": meta_images,
    }
    entries["game.json"] = json.dumps(game, ensure_ascii=False).encode()
    entries["font.ttf"] = font_subset(entries)
    count, off = write_pak(entries, out / "game.pak")
    shutil.rmtree(work)
    print(f"{out / 'game.pak'}: {count} entries, {off / 1048576:.1f} MiB, {width}x{height}")


if __name__ == "__main__":
    main()
