"""Compare the Rust decision log against Python's for one document.

    python tools/compare_export.py fixtures/qcqa_stress_test.docx

Both sides start from the tool's own suggestions, which is what the app opens
with. Exits non-zero on any structural or value difference; bucket order is
ignored by construction (JSON objects compare unordered).
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = Path(os.environ.get("QCAA_PY") or (ROOT / "reference")).expanduser()
sys.path.insert(0, str(TOOL))

from qcaa_word_count.interactive import resolve_all  # noqa: E402
from qcaa_word_count.output.export import export_decisions  # noqa: E402
from qcaa_word_count.pipeline import _prepare  # noqa: E402
from qcaa_word_count.count import count_words  # noqa: E402


def rust_payload(docx: Path) -> dict:
    out = subprocess.run(
        ["cargo", "run", "-q", "-p", "qcaa-export", "--example", "dump", "--", str(docx)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(out.stdout)


def python_payload(docx: Path) -> dict:
    document = _prepare(str(docx))
    resolve_all(document, suggestions_only=True)
    return json.loads(export_decisions(document, count_words(document), "json"))


def diff(path: str, left, right, problems: list[str]) -> None:
    if type(left) is not type(right):
        problems.append(f"{path}: type {type(left).__name__} vs {type(right).__name__}")
        return
    if isinstance(left, dict):
        for key in sorted(set(left) | set(right)):
            if key not in left:
                problems.append(f"{path}.{key}: only in rust")
            elif key not in right:
                problems.append(f"{path}.{key}: only in python")
            else:
                diff(f"{path}.{key}", left[key], right[key], problems)
    elif isinstance(left, list):
        if len(left) != len(right):
            problems.append(f"{path}: length {len(left)} vs {len(right)}")
        for index, (a, b) in enumerate(zip(left, right)):
            diff(f"{path}[{index}]", a, b, problems)
    elif left != right:
        problems.append(f"{path}: python={left!r} rust={right!r}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("docx")
    args = parser.parse_args()

    docx = Path(args.docx).resolve()
    rusty = rust_payload(docx)
    python = python_payload(docx)

    problems: list[str] = []
    diff("$", python, rusty, problems)
    for problem in problems[:40]:
        print(problem)
    print(f"{len(problems)} difference(s)" if problems else "EXPORT MATCHES")
    return 0 if not problems else 1


if __name__ == "__main__":
    raise SystemExit(main())
