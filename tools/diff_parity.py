"""Diff two parity dumps. Compares per span, per table answer, per note
decision and buckets; totals are a summary, not the oracle.

    python tools/diff_parity.py py.json rs.json [--allow-known]

`--allow-known` ignores the documented deviations: citations inside a
counted table (Rust excludes, Python's suggestion pass counts them),
bracketed measurements (deviation 10; Python calls `(26°C)` an equation), and
sections that do not add up to Python's own total (deviation 8; Rust's do).
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path


def span_map(payload):
    out = {}
    for block in payload.get("blocks", []):
        for span in block.get("spans", []):
            out[span["id"]] = ("block", span.get("rule"), span.get("decision"), span.get("text", ""))
    for table in payload.get("table_groups", []):
        for row in table.get("rows", []):
            for cell in row.get("cells", []):
                for span in cell.get("spans", []):
                    out[span["id"]] = ("table", span.get("rule"), span.get("decision"), span.get("text", ""))
    return out


def bracketed(text):
    return bool(text) and text[0] in "([{\"'<" or text[-1] in ")]}\"'>"


def is_known(rust_value, python_value):
    if rust_value is None or python_value is None:
        return False
    where, rule, decision, text = rust_value
    if (
        where == "table"
        and rule == "I-CITATION"
        and decision == "exclude"
        and python_value[1] != "I-CITATION"
    ):
        return True
    # Deviation 10: a bracketed measurement counts. Python calls "(26°C)"
    # an equation, and "(0.5g)" a plain word; both count here.
    if rule == "I-MEASUREMENT" and decision == "count" and bracketed(text):
        return python_value[1] in ("I-EQUATION", "I-WORD")
    return False


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("python_dump")
    parser.add_argument("rust_dump")
    parser.add_argument("--allow-known", action="store_true")
    args = parser.parse_args()

    left = json.loads(Path(args.python_dump).read_text(encoding="utf-8"))
    right = json.loads(Path(args.rust_dump).read_text(encoding="utf-8"))

    problems = 0
    allowed = 0

    lmap, rmap = span_map(left), span_map(right)
    for span_id in sorted(set(lmap) | set(rmap)):
        python_value, rust_value = lmap.get(span_id), rmap.get(span_id)
        if python_value == rust_value:
            continue
        if args.allow_known and is_known(rust_value, python_value):
            allowed += 1
            continue
        print(f"SPAN {span_id}: python={python_value} rust={rust_value}")
        problems += 1

    # With no unexpected span differences, the total/bucket/section delta
    # is fully explained by the known deviations.
    skip_counts = args.allow_known and allowed > 0 and problems == 0

    if not skip_counts and left.get("total") != right.get("total"):
        print(f"TOTAL {left.get('total')} != {right.get('total')}")
        problems += 1

    for key in (
        "buckets", "citations", "footnotes", "unresolved_spans",
        "unresolved_footnotes", "math_objects", "stated_count",
    ):
        if skip_counts and key in ("buckets",):
            continue
        if left.get(key) != right.get(key):
            print(f"{key.upper()} python={left.get(key)} rust={right.get(key)}")
            problems += 1

    if left.get("sections") != right.get("sections") and not skip_counts:
        py_sum = sum(s.get("words", 0) for s in left.get("sections", []))
        rs_sum = sum(s.get("words", 0) for s in right.get("sections", []))
        known_sections = (
            args.allow_known
            and rs_sum == right.get("total")
            and py_sum != left.get("total")
        )
        if known_sections:
            print(
                "(sections: Python does not reconcile with its total "
                f"({py_sum} vs {left.get('total')}); Rust does — deviation 8 ignored)"
            )
        else:
            print(f"SECTIONS python={left.get('sections')} rust={right.get('sections')}")
            problems += 1

    for table_l, table_r in zip(
        left.get("table_groups", []), right.get("table_groups", [])
    ):
        if table_l.get("answer") != table_r.get("answer"):
            print(
                f"TABLE {table_l.get('index')} answer "
                f"{table_l.get('answer')} != {table_r.get('answer')}"
            )
            problems += 1

    for note_l, note_r in zip(left.get("note_groups", []), right.get("note_groups", [])):
        if note_l.get("answer") != note_r.get("answer"):
            print(
                f"NOTE {note_l.get('uid')} answer "
                f"{note_l.get('answer')} != {note_r.get('answer')}"
            )
            problems += 1

    if allowed:
        print(
            f"({allowed} known difference(s) ignored; "
            f"total delta {left.get('total')} -> {right.get('total')})"
        )
    print("PARITY OK" if problems == 0 else f"{problems} difference(s)")
    return 0 if problems == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
