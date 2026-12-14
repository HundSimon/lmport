# SPDX-License-Identifier: GPL-3.0-or-later
"""Count which LiveMaker features the exported scripts use.

Usage: python3 tools/inventory.py <scripts_dir> [...]
Prints command types, operators, functions, component properties, novel
glyph types and a few argument values that drive the player's scope.
"""

import json
import sys
from collections import Counter
from pathlib import Path


def walk(v, cb):
    if isinstance(v, dict):
        cb(v)
        for x in v.values():
            walk(x, cb)
    elif isinstance(v, list):
        for x in v:
            walk(x, cb)


def main():
    cmds, ops, funcs, comp_props, glyphs, setprops = (Counter() for _ in range(6))
    for d in sys.argv[1:]:
        for p in Path(d).rglob("*.json"):
            data = json.loads(p.read_text(encoding="utf-8"))
            for c in data["commands"]:
                if c["mute"]:
                    continue
                cmds[c["type"]] += 1
                for k in c["args"]:
                    if k.startswith("PR_") or k == "Name":
                        comp_props[f'{c["type"]}.{k}'] += 1

                def cb(o):
                    t = o.get("$")
                    if t == "OpeData":
                        ops[o["type"]] += 1
                        if o["func"]:
                            funcs[o["func"]] += 1
                    elif t and t.startswith("TWd"):
                        glyphs[t] += 1

                walk(c["args"], cb)
                if c["type"] in ("SetProp", "GetProp"):
                    # property is the 2nd argument; record its literal value
                    prop = c["args"].get("ObjProp")
                    if prop:
                        vals = [
                            op["operands"][0]["value"]
                            for op in prop.get("entries", [])
                            if op["operands"]
                        ]
                        setprops[f'{c["type"]} {vals}'] += 1
    for title, ctr in [
        ("commands", cmds),
        ("operators", ops),
        ("functions", funcs),
        ("novel glyphs", glyphs),
        ("component props", comp_props),
        ("get/set props", setprops),
    ]:
        print(f"== {title} ({len(ctr)})")
        print("  " + ", ".join(f"{k}:{v}" for k, v in ctr.most_common()))


if __name__ == "__main__":
    main()
