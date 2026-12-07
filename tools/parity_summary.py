"""Summarise two parity dumps: totals, span-diff categories, bucket diffs."""
from __future__ import annotations

import json
import sys
from collections import Counter
from pathlib import Path


def span_map(payload):
    out = {}
    for block in payload.get("blocks", []):
        for span in block.get("spans", []):
            out[span["id"]] = (span.get("rule"), span.get("decision"))
    for table in payload.get("table_groups", []):
        for row in table.get("rows", []):
            for cell in row.get("cells", []):
                for span in cell.get("spans", []):
                    out[span["id"]] = (span.get("rule"), span.get("decision"))
    return out


def main() -> int:
    left = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    right = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8"))
    print("totals", left.get("total"), right.get("total"))
    lmap, rmap = span_map(left), span_map(right)
    diffs = [
        (span_id, lmap.get(span_id), rmap.get(span_id))
        for span_id in sorted(set(lmap) | set(rmap))
        if lmap.get(span_id) != rmap.get(span_id)
    ]
    print("span diffs", len(diffs))
    counts = Counter(
        (str(a[0]) if a else "missing", str(b[0]) if b else "missing")
        for _, a, b in diffs
    )
    for pair, n in counts.most_common(15):
        print(f"  python={pair[0]:<16} rust={pair[1]:<16} {n}")
    for key in (
        "buckets", "citations", "footnotes", "unresolved_spans",
        "unresolved_footnotes", "math_objects", "stated_count",
    ):
        if left.get(key) != right.get(key):
            print(key, "PY", left.get(key), "RS", right.get(key))
    print(
        "tables PY", [(t["index"], t["answer"]) for t in left.get("table_groups", [])],
    )
    print(
        "tables RS", [(t["index"], t["answer"]) for t in right.get("table_groups", [])],
    )
    print(
        "notes PY", [(n["uid"], n["answer"]) for n in left.get("note_groups", [])],
    )
    print(
        "notes RS", [(n["uid"], n["answer"]) for n in right.get("note_groups", [])],
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
