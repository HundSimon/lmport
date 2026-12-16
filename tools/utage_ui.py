# SPDX-License-Identifier: GPL-3.0-or-later
"""Export the UI scene of a Unity game (level0) as data for the player.

Used by utage_pack.py. Needs UnityPy and TypeTreeGeneratorAPI: the main data
files of a built game carry no type trees, so the layouts of script
components are generated from the game's Managed/*.dll.

Output entries:
  ui.json            {"root": [scene root ids], "prefabs": [prefab root ids],
                      "nodes": {id: node}, "sprites": {key: border}, "assets": {name: fields}}
                     Node ids are the level0 path id, or "<file>:<path id>" for prefabs.
                     node = {"name", "active", "rect": {...}, "children": [ids],
                             "comps": [{"type": class name, ...fields}]}
                     A reference to another scene object becomes {"node": id}
                     (a GameObject) or {"comp": id} (a component); a sprite
                     {"sprite": key}, a texture {"image": key}, an audio clip
                     {"clip": key}, a TMP font {"font": name}, anything else
                     {"asset": "<class>:<name>"} (script assets also go in "assets").
  ui/<key>.png       sprites, cropped from their atlases; border in ui.json
  ui/<key>.ogg       audio clips referenced by the scene
  fonts/<name>.ttf   font files embedded in the game (TMP atlases are skipped)
  loc/<name>.tsv     the UI string tables (Key, then one column per language)
"""

import io
import os
import struct
import subprocess
from pathlib import Path

import UnityPy
from UnityPy.helpers.TypeTreeGenerator import TypeTreeGenerator

# Fields that only matter to the Unity editor or to input navigation.
SKIP = {
    "m_GameObject", "m_Enabled", "m_Script", "m_Name", "m_EditorClassIdentifier",
    "m_Navigation", "m_Material", "m_RaycastPadding", "m_RaycastTarget",
    "m_OnCullStateChanged", "m_sharedMaterial", "m_fontSharedMaterials",
    "m_fontMaterial", "m_fontMaterials", "m_Maskable", "m_fontColorGradientPreset",
    "m_spriteAsset", "m_StyleSheet", "m_TextStyleHashCode", "m_EditorClassIdentifier",
    "m_renderer", "m_maskType", "m_hasFontAssetChanged", "m_baseMaterial",
    "m_maskOffset", "m_isUsingLegacyAnimationComponent", "m_isVolumetricText",
    "m_VertexBufferAutoSizeReduction", "m_IsTextObjectScaleStatic",
    "m_ActiveFontFeatures", "m_isInputParsingRequired", "m_inputSource",
}


def _png(im):
    buf = io.BytesIO()
    im.save(buf, "PNG", compress_level=6)
    return buf.getvalue()


def _ogg(wav):
    return subprocess.run(
        ["ffmpeg", "-v", "error", "-i", "pipe:0", "-c:a", "libvorbis", "-q:a", "3", "-f", "ogg", "pipe:1"],
        input=wav, capture_output=True, check=True,
    ).stdout


class Scene:
    def __init__(self, data_dir, unity_version):
        data_dir = Path(data_dir)
        gen = TypeTreeGenerator(unity_version)
        gen.load_local_game(str(data_dir.parent))
        files = [p for p in data_dir.iterdir()
                 if p.is_file() and p.suffix not in (".json", ".info", ".config")]
        files += list((data_dir / "Resources").iterdir())
        self.env = UnityPy.load(*map(str, files))
        self.env.typetree_generator = gen
        self.objs = {}
        for o in self.env.objects:
            self.objs[(os.path.basename(o.assets_file.name).lower(), o.path_id)] = o
        self.scripts = {}
        for (f, pid), o in self.objs.items():
            if o.type.name == "MonoScript":
                self.scripts[(f, pid)] = o.read().m_ClassName
        self.entries = {}
        self.sprites = {}

    def resolve(self, owner, fid, pid):
        if pid == 0:
            return None
        f = owner.assets_file
        name = os.path.basename(f.name) if fid == 0 else os.path.basename(f.externals[fid - 1].path)
        return self.objs.get((name.lower(), pid))

    def oid(self, o):
        f = os.path.basename(o.assets_file.name)
        return str(o.path_id) if f == "level0" else f"{f.lower()}:{o.path_id}"

    def ref(self, owner, ptr):
        o = self.resolve(owner, ptr["m_FileID"], ptr["m_PathID"])
        if o is None:
            return None
        t = o.type.name
        if t == "GameObject":
            self.queue.append(o)
            return {"node": self.oid(o)}
        if t == "Sprite":
            return {"sprite": self.sprite(o)}
        if t == "AudioClip":
            return {"clip": self.clip(o)}
        if t == "Texture2D":
            key = f"{o.peek_name()}#{o.path_id}".lower()
            if f"ui/{key}.png" not in self.entries:
                self.entries[f"ui/{key}.png"] = _png(o.read().image)
            return {"image": key}
        try:
            name = o.peek_name() or ""
        except Exception:
            name = ""
        if (os.path.basename(o.assets_file.name) == "level0" or t in ("RectTransform", "Transform")
                or (t == "MonoBehaviour" and not name)):
            return {"comp": self.oid(o)}
        if t == "MonoBehaviour" and name.endswith(" SDF"):
            return {"font": name}
        if t == "MonoBehaviour" and name and name not in self.assets and not name.endswith((".scenarios", ".chapter")):
            self.assets[name] = None
            try:
                self.assets[name] = self.clean(o, o.read_typetree())
            except Exception:
                pass
        return {"asset": f"{t}:{name}"}

    def sprite(self, o):
        key = f"{o.peek_name()}#{o.path_id}".lower()
        if key not in self.sprites:
            s = o.read()
            self.entries[f"ui/{key}.png"] = _png(s.image)
            b = s.m_Border
            self.sprites[key] = {"border": [b.x, b.y, b.z, b.w], "ppu": s.m_PixelsToUnits}
        return key

    def clip(self, o):
        key = f"{o.peek_name()}#{o.path_id}".lower()
        if f"ui/{key}.ogg" not in self.entries:
            for _, wav in o.read().samples.items():
                self.entries[f"ui/{key}.ogg"] = _ogg(wav)
                break
        return key

    def clean(self, owner, v):
        if isinstance(v, dict):
            if set(v) == {"m_FileID", "m_PathID"}:
                return self.ref(owner, v)
            return {k: self.clean(owner, x) for k, x in v.items() if k not in SKIP}
        if isinstance(v, list):
            return [self.clean(owner, x) for x in v]
        if isinstance(v, float):
            return round(v, 4)
        return v

    def component(self, o):
        t = o.type.name
        if t == "MonoBehaviour":
            fid, pid = struct.unpack_from("<iq", o.get_raw_data(), 16)
            s = self.resolve(o, fid, pid)
            name = self.scripts.get((os.path.basename(s.assets_file.name).lower(), s.path_id), "?") if s else "?"
            try:
                d = o.read_typetree()
            except Exception:
                return {"type": name, "id": self.oid(o), "unreadable": True}
            out = {"type": name, "id": self.oid(o), "enabled": d.get("m_Enabled", 1)}
            out.update(self.clean(o, d))
            return out
        if t in ("RectTransform", "Transform", "CanvasRenderer"):
            return None
        d = o.read_typetree()
        out = {"type": t, "id": self.oid(o)}
        out.update(self.clean(o, d))
        return out

    def node(self, o):
        d = o.read_typetree()
        comps, rect, children, parent, tf = [], None, [], None, None
        for c in d["m_Component"]:
            co = self.resolve(o, c["component"]["m_FileID"], c["component"]["m_PathID"])
            if co is None:
                continue
            if co.type.name in ("RectTransform", "Transform"):
                t = co.read_typetree()
                for ch in t["m_Children"]:
                    cto = self.resolve(co, ch["m_FileID"], ch["m_PathID"])
                    if cto is not None:
                        g = cto.read_typetree()["m_GameObject"]
                        go = self.resolve(cto, g["m_FileID"], g["m_PathID"])
                        if go is not None:
                            children.append(self.oid(go))
                            self.queue.append(go)
                parent = t["m_Father"]["m_PathID"]
                tf = self.oid(co)
                r = lambda k: [round(x, 3) for x in t[k].values()] if k in t else None
                rect = {"pos": r("m_LocalPosition"), "scale": r("m_LocalScale"), "rot": r("m_LocalRotation")}
                if co.type.name == "RectTransform":
                    rect.update(amin=r("m_AnchorMin"), amax=r("m_AnchorMax"), apos=r("m_AnchoredPosition"),
                                size=r("m_SizeDelta"), pivot=r("m_Pivot"))
                continue
            comp = self.component(co)
            if comp:
                comps.append(comp)
        n = {"name": d["m_Name"], "active": d["m_IsActive"], "rect": rect, "children": children, "comps": comps, "tf": tf}
        return n, parent == 0

    def export(self):
        nodes, roots, prefabs = {}, [], []
        self.queue = [o for o in self.env.objects
                      if os.path.basename(o.assets_file.name) == "level0" and o.type.name == "GameObject"]
        self.assets = {}
        while self.queue:
            o = self.queue.pop()
            i = self.oid(o)
            if i in nodes:
                continue
            nodes[i] = None
            n, top = self.node(o)
            nodes[i] = n
            if top:
                (roots if os.path.basename(o.assets_file.name) == "level0" else prefabs).append(i)
        return {"root": roots, "prefabs": prefabs, "nodes": nodes, "sprites": self.sprites, "assets": self.assets}

    def fonts(self):
        """Embedded font files, plus the UI's string tables (TSV text assets)."""
        out = {}
        for o in self.env.objects:
            if o.type.name == "TextAsset":
                t = o.read()
                data = t.m_Script.encode("utf-8", "surrogateescape") if isinstance(t.m_Script, str) else bytes(t.m_Script)
                if data.lstrip(b"\xef\xbb\xbf").startswith(b"Key\t"):
                    out[f"loc/{t.m_Name.lower()}.tsv"] = data
        for o in self.env.objects:
            if o.type.name == "Font":
                f = o.read()
                data = bytes(f.m_FontData) if f.m_FontData else b""
                if len(data) > 1024:
                    out[f"fonts/{f.m_Name.lower()}.ttf"] = data
        return out
