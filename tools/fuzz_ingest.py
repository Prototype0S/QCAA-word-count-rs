"""Feed damaged `.docx` files to the parser and demand a clean refusal.

    python tools/fuzz_ingest.py [--cases 60] [--seed N]

A review tool that crashes on a student's file is worse than one that counts
wrongly: it looks like data loss. So the contract is narrow and absolute:
for every input, the process either succeeds, or exits with an error message.
It must never panic, never hang.

Mutants are built from the stress fixture plus hand-written archives, written
to a temp directory, and each is run through `qcaa-parity`. A Rust panic exits
101 and prints "panicked at"; a hang trips the timeout. Both fail the run.

Exit code 0 means every mutant was refused or parsed politely.
"""
from __future__ import annotations

import argparse
import io
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "fixtures" / "qcqa_stress_test.docx"
BIN = ROOT / "target" / "debug" / ("qcaa-parity.exe" if sys.platform == "win32" else "qcaa-parity")
TIMEOUT = 20


def read_parts(path: Path) -> dict[str, bytes]:
    with zipfile.ZipFile(path) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def write_zip(target: Path, parts: dict[str, bytes], compression=zipfile.ZIP_DEFLATED) -> None:
    with zipfile.ZipFile(target, "w", compression) as archive:
        for name, data in parts.items():
            archive.writestr(name, data)


def mutate_bytes(data: bytes, rng: random.Random, flips: int) -> bytes:
    out = bytearray(data)
    for _ in range(flips):
        if not out:
            break
        index = rng.randrange(len(out))
        out[index] = rng.randrange(256)
    return bytes(out)


def cases(rng: random.Random, count: int):
    """Yield (name, bytes) mutants."""
    good = read_parts(FIXTURE)
    document = good["word/document.xml"]

    yield "empty-file", b""
    yield "not-a-zip", b"this is plainly not a zip archive" * 40
    yield "truncated-half", FIXTURE.read_bytes()[: FIXTURE.stat().st_size // 2]

    for name in ("word/document.xml", "word/footnotes.xml", "_rels/.rels"):
        parts = dict(good)
        parts.pop(name, None)
        yield f"missing-{name.replace('/', '-')}", zip_bytes(parts)

    yield "malformed-document-xml", zip_bytes({**good, "word/document.xml": b"<w:document><oops"})
    yield "empty-document-xml", zip_bytes({**good, "word/document.xml": b""})
    yield "document-is-text", zip_bytes({**good, "word/document.xml": b"\x00\x01\x02\x03" * 100})

    # Limits documented in crates/core/src/lib.rs and ingest.rs.
    yield "grid-too-tall", zip_bytes({**good, "word/document.xml": table_xml(rows=1001, cols=1)})
    yield "grid-too-wide", zip_bytes({**good, "word/document.xml": table_xml(rows=1, cols=1001)})
    yield "deep-nesting", zip_bytes({**good, "word/document.xml": nested_tables(depth=400)})
    yield "many-footnotes", zip_bytes({**good, "word/footnotes.xml": many_notes(4000)})

    # A zip with a preposterous number of entries.
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_STORED) as archive:
        for index in range(4100):
            archive.writestr(f"word/media/f{index}.bin", b"")
        archive.writestr("word/document.xml", document)
    yield "too-many-entries", buffer.getvalue()

    # Random corruption of the container and the document part.
    for index in range(max(0, count - 16)):
        mode = rng.choice(["bytes", "docxml", "truncate"])
        if mode == "bytes":
            yield f"flip-{index}", mutate_bytes(FIXTURE.read_bytes(), rng, rng.randint(1, 40))
        elif mode == "docxml":
            yield f"docxml-{index}", zip_bytes(
                {**good, "word/document.xml": mutate_bytes(document, rng, rng.randint(1, 80))}
            )
        else:
            data = FIXTURE.read_bytes()
            cut = rng.randrange(1, max(2, len(data) - 1))
            yield f"truncate-{index}", data[:cut]


def zip_bytes(parts: dict[str, bytes]) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in parts.items():
            archive.writestr(name, data)
    return buffer.getvalue()


NAMESPACES = (
    'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
    'xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"'
)


def table_xml(rows: int, cols: int) -> bytes:
    cell = "<w:tc><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc>"
    row = "<w:tr>" + cell * cols + "</w:tr>"
    return (
        f'<w:document {NAMESPACES}><w:body><w:tbl>{row * rows}</w:tbl></w:body></w:document>'
    ).encode("utf-8")


def nested_tables(depth: int) -> bytes:
    body = "<w:p><w:r><w:t>deep</w:t></w:r></w:p>"
    for _ in range(depth):
        body = f"<w:tbl><w:tr><w:tc>{body}</w:tc></w:tr></w:tbl>"
    return f'<w:document {NAMESPACES}><w:body>{body}</w:body></w:document>'.encode("utf-8")


def many_notes(count: int) -> bytes:
    notes = "".join(
        f'<w:footnote w:id="{index}"><w:p><w:r><w:t>note {index}</w:t></w:r></w:p></w:footnote>'
        for index in range(count)
    )
    return (
        f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        f"<w:footnotes {NAMESPACES}>{notes}</w:footnotes>"
    ).encode("utf-8")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--cases", type=int, default=60, help="total mutants, including fixed ones")
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--keep", action="store_true", help="keep the failing archives")
    args = parser.parse_args()

    if not BIN.is_file():
        print(f"missing {BIN}; run: cargo build -p qcaa-parity", file=sys.stderr)
        return 2

    rng = random.Random(args.seed)
    workdir = Path(tempfile.mkdtemp(prefix="qcaa-fuzz-ingest-"))
    failures: list[str] = []
    tried = 0
    slowest = 0.0

    try:
        for name, payload in cases(rng, args.cases):
            tried += 1
            target = workdir / f"{name}.docx"
            target.write_bytes(payload)
            started = time.perf_counter()
            try:
                proc = subprocess.run(
                    [str(BIN), str(target), "--out", str(workdir / "out.json")],
                    capture_output=True,
                    text=True,
                    timeout=TIMEOUT,
                )
                elapsed = time.perf_counter() - started
                slowest = max(slowest, elapsed)
                stderr = proc.stderr or ""
                if proc.returncode not in (0, 1):
                    failures.append(
                        f"{name}: exit {proc.returncode} ({stderr.strip().splitlines()[:2]})"
                    )
                elif "panicked" in stderr or "RUST_BACKTRACE" in stderr:
                    failures.append(f"{name}: panicked ({stderr.strip().splitlines()[:2]})")
            except subprocess.TimeoutExpired:
                failures.append(f"{name}: hung for {TIMEOUT}s")

        if failures and args.keep:
            kept = ROOT / ".fuzz-ingest"
            shutil.rmtree(kept, ignore_errors=True)
            shutil.copytree(workdir, kept)
            print(f"kept failing inputs in {kept}")
    finally:
        if not args.keep:
            shutil.rmtree(workdir, ignore_errors=True)

    print(f"cases: {tried}")
    print(f"slowest: {slowest:.2f}s")
    print(f"failures: {len(failures)}")
    for failure in failures:
        print(f"  {failure}")
    return 0 if not failures else 1


if __name__ == "__main__":
    raise SystemExit(main())
