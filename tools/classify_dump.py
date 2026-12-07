"""Classify every line of a tokens file with the Python reference.

    python tools/classify_dump.py tokens.txt --out py.json

One token per line; the JSON array mirrors `classify_dump.rs`:
``[{"token", "type", "decision", "rule"}]``. The Rust side is
``crates/parity/src/bin/classify_dump.rs``; ``tools/fuzz_classify.py``
runs both and diffs the tuples.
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

from qcaa_word_count.helpers import classify_span  # noqa: E402


def serialise(token: str) -> dict:
    span_type, record = classify_span(token)
    return {
        "token": token,
        "type": span_type.value,
        "decision": record.decision.value,
        "rule": record.rule_id,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("tokens")
    parser.add_argument("--out")
    args = parser.parse_args()

    tokens = Path(args.tokens).read_text(encoding="utf-8").splitlines()
    payload = [serialise(token) for token in tokens]
    text = json.dumps(payload, indent=2, ensure_ascii=False)
    if args.out:
        Path(args.out).write_text(text, encoding="utf-8")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
