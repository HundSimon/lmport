# SPDX-License-Identifier: GPL-3.0-or-later
"""Export every LSB script of an extracted LiveMaker game to JSON.

Usage: uv run tools/export_lsb.py <extracted_dir> <out_dir>

Each script becomes <out_dir>/<relative path>.json holding a list of
commands. Objects from pylivemaker are walked generically, so the JSON
mirrors pylivemaker's model:

  command   {"type": "Calc", "line": 3, "indent": 0, "mute": false, "args": {...}}
  parser    {"$": "LiveParser", "entries": [op, ...]}         (expression)
  op        {"$": "OpeData", "type": "Plus", "name": "...", "func": null,
             "operands": [{"$": "Param", "type": "Var", "value": "x"}]}
  label ref {"$": "LabelReference", "Page": "x.lsb", "Label": 12}
  novel     {"$": "TpWord", ...}
"""

import enum
import json
import sys
from pathlib import Path

import numpy

from livemaker.lsb import LMScript


def conv(v):
    if isinstance(v, enum.Enum):
        return v.name
    if v is None or isinstance(v, (bool, int, str)):
        return v
    if isinstance(v, numpy.ndarray):
        return [conv(x) for x in v.tolist()]
    if isinstance(v, (float, numpy.floating)):
        return float(v)
    if isinstance(v, numpy.integer):
        return int(v)
    if isinstance(v, bytes):
        return v.decode("cp932", errors="replace")
    if isinstance(v, dict):
        return {str(k): conv(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        return [conv(x) for x in v]
    cls = type(v).__name__
    if cls == "LiveParserArray":
        return [conv(p) for p in v.parsers]
    if hasattr(v, "__dict__"):
        out = {"$": cls}
        for k, x in vars(v).items():
            if k == "_body":
                k = "body"
            elif k.startswith("_"):
                continue
            out[k] = conv(x)
        return out
    raise TypeError(f"cannot export {cls}: {v!r}")


def export_script(path):
    lsb = LMScript.from_file(str(path))
    cmds = []
    for c in lsb.commands:
        args = {}
        for k, x in c.args.items():
            if x is not None:
                args[k] = conv(x)
        cmds.append(
            {
                "type": c.type.name,
                "line": c.LineNo,
                "indent": c.Indent,
                "mute": bool(c.Mute),
                "args": args,
            }
        )
    return {"version": lsb.version, "commands": cmds}


def main():
    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    bad = 0
    for p in sorted(src.rglob("*")):
        if p.suffix.lower() != ".lsb":
            continue
        rel = p.relative_to(src)
        out = dst / (str(rel) + ".json")
        out.parent.mkdir(parents=True, exist_ok=True)
        try:
            data = export_script(p)
        except Exception as e:  # noqa: BLE001 - report and continue
            bad += 1
            print(f"FAILED {rel}: {type(e).__name__}: {e}", file=sys.stderr)
            continue
        out.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    print(f"exported scripts from {src} ({bad} failures)")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
