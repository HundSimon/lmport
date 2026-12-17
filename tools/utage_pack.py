# SPDX-License-Identifier: GPL-3.0-or-later
"""Build a game pack (game.pak) from a Unity game made with the Utage engine.

Usage: uv run tools/utage_pack.py <game_dir> <out_dir> [--patch zip]... [--title T]

<game_dir> is the folder with the game's exe. Every *.zip given with --patch
is laid over the game's StreamingAssets folder before extraction; a file in a
patch replaces the game's file with the same path.

What goes into the pak (same LMPK layout as tools/pack.py):
  game.json               engine "utage", title, screen size, patches
  scenario.json           every sheet: {name: {"header": [...], "rows": [[row, comment, [cells]]]}}
  img/<path>.png          a texture bundle's image; <path> is the bundle path
                          without ".asset", lower case (e.g. img/texture/bg/bg_black.png)
  dice/<path>.json        a Dicing bundle: cell size, padding and each pattern's cells
  dice/<path>/<atlas>.png its atlas images
  snd/<path>.ogg          an audio bundle, re-encoded to Ogg Vorbis
  ui.json, ui/*, fonts/*  the UI scene and what it uses (see utage_ui.py)

Next to the pak it writes icon.png, the exe's icon, which
build_android.sh turns into the APK's launcher icon.
"""

import io
import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import UnityPy
from PIL import Image

from pack import read_pak, write_pak
from utage_ui import Scene


def find_root(game_dir):
    """The StreamingAssets/<project>/<platform> folder that holds the bundles."""
    for data in sorted(Path(game_dir).glob("*_Data")):
        for scen in sorted((data / "StreamingAssets").glob("*/*/*.scenarios.asset")):
            return scen.parent
    raise SystemExit(f"{game_dir}: no Utage scenario bundle found")


def gather(root, patches):
    """Map each bundle's relative path (lower case) to a loader of its bytes."""
    files = {}
    for p in root.rglob("*.asset"):
        files[p.relative_to(root).as_posix().lower()] = ("file", str(p))
    proj = "/".join(root.parts[-2:]).lower() + "/"
    for zp in patches:
        with zipfile.ZipFile(zp) as z:
            for n in z.namelist():
                if n.lower().startswith(proj) and n.lower().endswith(".asset"):
                    files[n[len(proj):].lower()] = ("zip", str(zp), n)
    return files


def load(src):
    if src[0] == "file":
        return Path(src[1]).read_bytes()
    with zipfile.ZipFile(src[1]) as z:
        return z.read(src[2])


def png(im):
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=False, compress_level=6)
    return buf.getvalue()


def grid(g):
    rows = [[r["rowIndex"], r["isCommentOut"], r["strings"]] for r in g["rows"] if not r["isEmpty"]]
    hdr = next((r[2] for r in rows if r[0] == g["headerRow"]), [])
    return {"header": hdr, "rows": [r for r in rows if r[0] != g["headerRow"]]}


def scenario(data):
    env = UnityPy.load(data)
    sheets, chapters = {}, []
    for o in env.objects:
        if o.type.name != "MonoBehaviour":
            continue
        d = o.read_typetree()
        for g in d.get("importGridList", []):
            sheets[g["name"].split(":")[-1]] = grid(g)
        if "settingList" in d:
            chapters.append(d.get("chapterName", ""))
            for g in d["settingList"]:
                sheets[g["name"].split(":")[-1]] = grid(g)
    return {"chapters": chapters, "sheets": sheets}


def ogg(wav):
    r = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", "pipe:0", "-c:a", "libvorbis", "-q:a", "3", "-f", "ogg", "pipe:1"],
        input=wav, capture_output=True, check=True,
    )
    return r.stdout


def convert(item):
    """Turn one bundle into pak entries. Runs in a worker process."""
    rel, src = item
    key = rel[: -len(".asset")]
    out = {}
    env = UnityPy.load(load(src))
    textures, dicing = {}, None
    for o in env.objects:
        t = o.type.name
        if t == "Texture2D":
            tex = o.read()
            textures[tex.m_Name] = tex.image
        elif t == "MonoBehaviour":
            d = o.read_typetree()
            if "textureDataList" in d:
                dicing = d
        elif t == "AudioClip":
            clip = o.read()
            for _, wav in clip.samples.items():
                out[f"snd/{key}.ogg"] = ogg(wav)
                break
    if dicing:
        out[f"dice/{key}.json"] = json.dumps({
            "cell": dicing["cellSize"],
            "pad": dicing["padding"],
            "patterns": {
                p["name"]: {"atlas": p["atlasName"], "w": p["width"], "h": p["height"],
                            "cells": p["cellIndexList"], "clear": p["transparentIndex"]}
                for p in dicing["textureDataList"]
            },
        }, separators=(",", ":")).encode()
        for name, im in textures.items():
            out[f"dice/{key}/{name.lower()}.png"] = png(im)
    elif textures:
        im = next(iter(textures.values()))
        out[f"img/{key}.png"] = png(im)
    return out


CJK_SRC = "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc"
# Font file -> (face index in CJK_SRC, the text columns it has to cover).
# Japanese text sits in the "Text" column of scenario sheets; the Latin
# languages are drawn with the Japanese face too.
CJK_FONTS = {
    "ja": (0, {"Text", "NameText", "Japanese", "English", "Spanish", "Swedish", "Title"}),
    "ko": (1, {"Korean"}),
    "sc": (2, {"ChineseSimplified"}),
    "tc": (3, {"ChineseTraditional"}),
}


# Unity's built-in font (LegacyRuntime) is Arial; Liberation Sans has the
# same metrics. Set VNPORT_LATIN_FONT to use another file.
LATIN_SRC = os.environ.get("VNPORT_LATIN_FONT", "/usr/share/fonts/liberation/LiberationSans-Regular.ttf")


def legacy_font(ui):
    """A subset of an Arial-compatible font for legacy uGUI Text, if one is installed."""
    from fontTools import subset
    from fontTools.ttLib import TTFont

    if not os.path.exists(LATIN_SRC):
        return {}
    # Symbols can come from the string tables, not only from the labels in the scene.
    used = set(chr(c) for c in range(0x20, 0x7F)) | set("…‥―–—‘’“”■□▲△▼▽●○◆◇★☆♪←→↑↓×÷")
    for n in ui["nodes"].values():
        for c in n["comps"]:
            if c["type"] in ("Text", "UguiNovelText") and isinstance(c.get("m_Text"), str):
                used |= set(c["m_Text"])
    font = TTFont(LATIN_SRC)
    opts = subset.Options()
    opts.hinting = False
    sub = subset.Subsetter(opts)
    sub.populate(text="".join(sorted(used)))
    sub.subset(font)
    buf = io.BytesIO()
    font.save(buf)
    return {"fonts/legacy.ttf": buf.getvalue()}


# TMP's "NotoSans" (atlas only, so not extractable) is Noto Sans; its Latin letters are wider than the
# CJK family's, so lines wrap differently without it. Set VNPORT_NOTOSANS to use another file.
NOTO_SRC = os.environ.get("VNPORT_NOTOSANS", "/usr/share/fonts/noto/NotoSans-Regular.ttf")


def tmp_noto_fonts(scen, ui):
    """A Noto Sans subset under each UI font named like "...NotoSans0 SDF", if it is installed."""
    from fontTools import subset
    from fontTools.ttLib import TTFont

    names = set()
    used = set(chr(c) for c in range(0x20, 0x7F)) | set("…‥―—–‘’“”　")
    for n in ui["nodes"].values():
        for c in n["comps"]:
            asset = c.get("m_fontAsset")
            if isinstance(asset, dict) and re.search(r"NotoSans\d* SDF$", asset.get("font", "")):
                names.add(asset["font"].removesuffix(" SDF").replace(" ", "").lower())
            for key in ("m_text", "m_Text"):
                if isinstance(c.get(key), str):
                    used |= set(c[key])
    if not names or not os.path.exists(NOTO_SRC):
        return {}
    for sheet in (scen or {}).get("sheets", {}).values():
        for r in sheet["rows"]:
            for cell in r[2]:
                used |= set(cell)
    font = TTFont(NOTO_SRC)
    opts = subset.Options()
    opts.hinting = False
    sub = subset.Subsetter(opts)
    sub.populate(text="".join(sorted(c for c in used if ord(c) >= 0x20)))
    sub.subset(font)
    buf = io.BytesIO()
    font.save(buf)
    return {f"fonts/{name}.ttf": buf.getvalue() for name in names}


def cjk_fonts(scen, ui):
    """Subsets of Noto Sans CJK, one per script, cut to the characters used."""
    from fontTools import subset
    from fontTools.ttLib import TTCollection

    base = set(chr(c) for c in range(0x20, 0x7F)) | set("…‥―ー─「」『』（）！？、。・〜～“”‘’　")
    used = {k: set(base) for k in CJK_FONTS}
    for sheet in scen["sheets"].values():
        hdr = sheet["header"]
        for k, (_, cols) in CJK_FONTS.items():
            idx = [i for i, h in enumerate(hdr) if h in cols]
            for r in sheet["rows"]:
                for i in idx:
                    if i < len(r[2]):
                        used[k] |= set(r[2][i])
    for n in ui["nodes"].values():
        for c in n["comps"]:
            if isinstance(c.get("m_text"), str):
                used["ja"] |= set(c["m_text"])
            if isinstance(c.get("m_Text"), str):
                used["ja"] |= set(c["m_Text"])
    # A Chinese line is drawn with the Japanese face wherever its font asset has
    # the character (the message window's own asset is the Japanese one).
    atlas = set("".join(v["chars"] for n, v in ui.get("tmp_fonts", {}).items() if "NotoSansJP" in n))
    used["ja"] |= (used["sc"] | used["tc"]) & atlas
    out = {}
    for k, (face, _) in CJK_FONTS.items():
        font = TTCollection(CJK_SRC).fonts[face]  # fresh: faces share tables
        opts = subset.Options()
        opts.layout_features = ["kern", "palt", "vert"]
        opts.name_IDs = ["*"]
        opts.hinting = False
        sub = subset.Subsetter(opts)
        sub.populate(text="".join(sorted(c for c in used[k] if ord(c) >= 0x20)))
        sub.subset(font)
        buf = io.BytesIO()
        font.save(buf)
        out[f"fonts/{k}.otf"] = buf.getvalue()
    return out


def write_icon(game_dir, out):
    """Save the game exe's largest icon as <out>/icon.png."""
    from PIL import Image

    from exe_icon import largest_icon

    for exe in sorted(game_dir.glob("*.exe")):
        if exe.name.startswith("UnityCrashHandler"):
            continue
        data = largest_icon(exe.read_bytes())
        if data:
            Image.open(io.BytesIO(data)).convert("RGBA").save(out / "icon.png")
            print(f"{out / 'icon.png'}: from {exe.name}")
            return


def main():
    args = sys.argv[1:]
    patches, title = [], None
    while "--patch" in args:
        i = args.index("--patch")
        patches.append(Path(args[i + 1]))
        del args[i : i + 2]
    if "--title" in args:
        i = args.index("--title")
        title = args[i + 1]
        del args[i : i + 2]
    ui_only = "--ui-only" in args
    if ui_only:
        args.remove("--ui-only")
    game_dir, out = Path(args[0]), Path(args[1])
    out.mkdir(parents=True, exist_ok=True)
    write_icon(game_dir, out)
    root = find_root(game_dir)
    if ui_only:
        # Re-export only the UI scene into an existing pack.
        entries = read_pak(out / "game.pak")
        data_dir = root.parents[2]
        version = UnityPy.load(str(data_dir / "level0")).objects[0].assets_file.unity_version
        scene = Scene(data_dir, version)
        ui = scene.export()
        entries["ui.json"] = json.dumps(ui, ensure_ascii=False, separators=(",", ":")).encode()
        entries.update(scene.entries)
        entries.update(legacy_font(ui))
        scen = json.loads(entries["scenario.json"])
        entries.update(tmp_noto_fonts(scen, ui))
        entries.update(cjk_fonts(scen, ui))
        count, size = write_pak(entries, out / "game.pak")
        print(f"{out / 'game.pak'}: {count} entries, {size / 2**20:.1f} MiB (ui only)")
        return
    files = gather(root, patches)

    entries = {}
    scen_key = next(k for k in files if k.endswith(".scenarios.asset"))
    scen = scenario(load(files.pop(scen_key)))
    entries["scenario.json"] = json.dumps(scen, ensure_ascii=False, separators=(",", ":")).encode()

    items = sorted(files.items())
    with ProcessPoolExecutor(max(1, (os.cpu_count() or 2) - 1)) as ex:
        for i, part in enumerate(ex.map(convert, items, chunksize=4)):
            entries.update(part)
            if i % 200 == 0:
                print(f"  {i}/{len(items)} bundles", flush=True)

    data_dir = root.parents[2]
    version = UnityPy.load(str(data_dir / "level0")).objects[0].assets_file.unity_version
    scene = Scene(data_dir, version)
    ui = scene.export()
    entries["ui.json"] = json.dumps(ui, ensure_ascii=False, separators=(",", ":")).encode()
    entries.update(scene.entries)
    entries.update(scene.fonts())
    entries.update(cjk_fonts(scen, ui))
    entries.update(legacy_font(ui))
    entries.update(tmp_noto_fonts(scen, ui))

    game = {
        "engine": "utage",
        "title": title or game_dir.name.strip(),
        "width": 1920,
        "height": 1080,
        "project": root.parts[-2],
        "patches": [p.name for p in patches],
    }
    entries["game.json"] = json.dumps(game, ensure_ascii=False).encode()
    count, size = write_pak(entries, out / "game.pak")
    print(f"{out / 'game.pak'}: {count} entries, {size / 1048576:.1f} MiB")


if __name__ == "__main__":
    main()
