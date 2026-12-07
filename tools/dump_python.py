"""Emit the same parity report as `qcaa-parity`.

The Python package lives in `reference/` (a verbatim copy). Override with
QCAA_PY to compare against a different checkout:

    set QCAA_PY=C:\\...\\QCAA word count tool
    python tools/dump_python.py fixtures\\qcqa_stress_test.docx --out py.json

The schema mirrors `parity::dump`; `tools/diff_parity.py` compares the
per-span maps, not just totals.
"""
from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

TOOL = Path(
    os.environ.get("QCAA_PY")
    or (Path(__file__).resolve().parent.parent / "reference")
).expanduser()
if not (TOOL / "qcaa_word_count").is_dir():
    raise SystemExit(f"qcaa_word_count not found in {TOOL}; set QCAA_PY")
if str(TOOL) not in sys.path:
    sys.path.insert(0, str(TOOL))

from qcaa_word_count.count import count_words  # noqa: E402
from qcaa_word_count.interactive import resolve_all  # noqa: E402
from qcaa_word_count.model import Region  # noqa: E402
from qcaa_word_count.output.stats import compute_statistics  # noqa: E402
from qcaa_word_count.pipeline import _prepare  # noqa: E402
from qcaa_word_count.state import load_decisions  # noqa: E402
from qcaa_word_count.stated import extract_stated_count  # noqa: E402


def serialise_span(span):
    rec = span.decision_record
    return {
        "id": f"{span.source.block_index}:{span.source.char_start}",
        "text": span.text,
        "type": span.span_type.value,
        "decision": rec.decision.value,
        "rule": rec.rule_id,
        "reason": rec.reason,
        "confidence": rec.confidence,
        "source": rec.source,
        "tags": sorted(span.tags),
    }


def serialise_block(block):
    rec = block.region_record
    return {
        "index": block.block_index,
        "type": block.block_type.value,
        "region": block.region.value,
        "region_decision": rec.decision.value,
        "region_rule": rec.rule_id,
        "region_confidence": rec.confidence,
        "region_source": rec.source,
        "text": block.text,
        "is_visual": block.is_visual,
        "spans": [serialise_span(span) for span in block.spans],
    }


def serialise_table(table):
    rows = []
    for row in table.rows:
        rows.append({
            "cells": [
                {
                    "block_index": cell.block_index,
                    "text": cell.text,
                    "spans": [serialise_span(span) for span in cell.spans],
                }
                for cell in row
            ]
        })
    evidence = getattr(table, "evidence", None) or None
    return {
        "index": table.table_index,
        "region": table.region.value,
        "suggestion": table.suggestion.value,
        "confidence": table.suggestion_confidence,
        "evidence": evidence,
        "answer": table.answer.value if table.answer else None,
        "headers_only_row": table.header_row_index,
        "rows": rows,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("docx")
    parser.add_argument("--out")
    parser.add_argument("--load", help="restore this decisions file before counting")
    parser.add_argument("--no-suggestions", action="store_true")
    args = parser.parse_args()

    document = _prepare(args.docx)
    if args.load:
        stats = load_decisions(document, args.load)
        print(f"restore: {stats}", file=sys.stderr)
    elif not args.no_suggestions:
        resolve_all(document, suggestions_only=True)
    result = count_words(document)
    result["stated_count"] = extract_stated_count(document)
    stats = compute_statistics(document, result)

    payload = {
        "filename": document.filename,
        "total": result["total"],
        "buckets": result["buckets"],
        "bucket_samples": result.get("bucket_samples", {}),
        "tables": result.get("tables", []),
        "citations": result.get("citations", {}),
        "footnotes": result.get("footnotes", {}),
        "math_objects": result.get("math_objects", 0),
        "unresolved_spans": result.get("unresolved_spans", 0),
        "unresolved_footnotes": result.get("unresolved_footnotes", 0),
        "stated_count": result.get("stated_count"),
        "notices": document.notices,
        "sections": stats.get("sections", []),
        "blocks": [serialise_block(b) for b in document.blocks],
        "table_groups": [serialise_table(t) for t in document.tables],
        "note_groups": [
            {
                "uid": note.uid,
                "id": note.footnote_id,
                "kind": note.kind,
                "text": note.text,
                "suggestion": note.suggestion,
                "confidence": note.suggestion_confidence,
                "answer": note.answer,
            }
            for note in document.footnotes
        ],
        "citation_groups": [
            {
                "text": citation.text,
                "occurrences": citation.occurrences,
                "source": citation.source,
                "pattern": citation.pattern_name,
            }
            for citation in document.citations
        ],
    }
    text = json.dumps(payload, indent=2, ensure_ascii=False)
    if args.out:
        Path(args.out).write_text(text, encoding="utf-8")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
