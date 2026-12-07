"""Differential fuzz test: Rust classifier vs Python reference.

    python tools/fuzz_classify.py [--seed N] [--tokens corpus.txt]

Generates a seeded corpus of hand-picked and random tokens, writes it to a
temp file, runs ``tools/classify_dump.py`` and the ``classify_dump`` Rust
binary, then compares the ``(type, decision, rule)`` tuple per token.

Exit code is non-zero when any token disagrees. Mismatches are reported, not
fixed: the point is to map where the two implementations diverge.
"""
from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PY_DUMP = ROOT / "tools" / "classify_dump.py"
BIN = ROOT / "target" / "debug" / ("classify_dump.exe" if sys.platform == "win32" else "classify_dump")

FIXED = [
    # SI and electronic units
    "5kg", "100km", "2mL", "5v", "15V", "1000uF", "470uF,", "12rpm", "60hz",
    "60Hz", "30M", "10O", "5mA", "3m", "37xC", "37°C", "250℃",
    # superscripts and subscripts
    "m²", "m3", "H₂O", "H2O", "Ca²⁺", "CO2", "x²",
    # ordinals and tech adjectives
    "1st", "2nd", "21st", "3D", "3d", "4K", "5G", "2FA",
    # numbers, money, percentages, ranges
    "42", "3.14", "-5", "1,000", "$5.20", "50%", "10-20", "2020",
    # dates and times
    "1 November 2026", "2026-11-01", "10:30am", "1990s",
    # URLs, emails, DOIs
    "https://example.com/a?b=1", "jane.doe@example.edu", "10.1000/xyz123",
    # equations
    "x=2", "p<0.05", "2+2=4", "y = mx + c", "a/b", "5×3",
    # chemistry formulas, gene names, model codes
    "C6H12O6", "BRCA1", "TP53", "iPhone15", "RTX4090",
    # punctuation-wrapped versions
    "(5kg)", '"3D"', "470uF.", "5kg's", "[x=2]", "«5G»", "100km,",
    # non-ASCII decimal digits (Python treats these as numbers, plus the
    # superscript/circled compatibility forms)
    "٣", "٣٤", "١٢٣", "١٠٠", "١٠:٣٠", "٣٣.٥", "٣,٠٠٠", "٣%", "$٥",
    "٣+٤", "٣-٤", "٣/٤", "٣<٤", "٣>٤", "٣=٣", "٣kg", "٣km", "٣°C", "٣²",
    "०", "५०", "१२३", "۱۰۰", "①", "②", "⑩",
]

DIGIT_SCRIPTS = [
    "0123456789",
    "٠١٢٣٤٥٦٧٨٩",  # Arabic-Indic
    "۰۱۲۳۴۵۶۷۸۹",  # Extended Arabic-Indic
    "०१२३४५६७८९",  # Devanagari
    "０１２３４５６７８９",  # full-width
    "⁰¹²³⁴⁵⁶⁷⁸⁹",  # superscript
    "₀₁₂₃₄₅₆₇₈₉",  # subscript
]
UNIT_SUFFIXES = [
    "kg", "km", "m", "mL", "v", "V", "uF", "rpm", "hz", "Hz", "mA",
    "°C", "℃", "%", "s", "k", "d", "D", "G", "st", "nd", "rd", "th",
]
WRAPPERS = ["", "", "", "(", "[", '"', "'", "«"]
TAILS = ["", "", "", ")", "]", '"', "'", "»", ",", ".", "!", "?"]

ASCII_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
PUNCT = ".,;:()[]{}\"'/-+*=<>%$#@_|\\!?&"
UNICODE_CHARS = (
    "²³¹⁰⁴⁵⁶⁷⁸⁹₀₁₂₃₄₅₆₇₈₉°℃×±µΩαβγΔπ→–—’“”«»éüñ"
    "٠١٢٣٤٥٦٧٨٩۰۱۲۳۴۵۶۷۸۹०१२३४५६७८९０１２３４５６７８９①②③⑩"
)
ALPHABET = ASCII_CHARS + PUNCT + UNICODE_CHARS


def structured(rng: random.Random, count: int) -> list[str]:
    """Number/unit-shaped tokens so random bytes actually hit the rules."""
    tokens = []
    for _ in range(count):
        digits = rng.choice(DIGIT_SCRIPTS)
        number = "".join(rng.choice(digits) for _ in range(rng.randint(1, 4)))
        if rng.random() < 0.3:
            number += "." + "".join(rng.choice(digits) for _ in range(rng.randint(1, 2)))
        if rng.random() < 0.15:
            number = rng.choice("-+") + number
        suffix = rng.choice(UNIT_SUFFIXES)
        operator = rng.choice(["", "", "", "+", "-", "/", "<", ">", "=", "×"])
        token = rng.choice(WRAPPERS) + number + suffix + operator + rng.choice(TAILS)
        tokens.append(token)
    return tokens


def generate(seed: int, count: int = 5000) -> list[str]:
    rng = random.Random(seed)
    tokens = list(FIXED)
    for _ in range(count):
        length = rng.randint(1, 12)
        tokens.append("".join(rng.choice(ALPHABET) for _ in range(length)))
    tokens.extend(structured(rng, count // 4))
    # Tabs and carriage returns would break the line format.
    return [t for t in tokens if t.strip() and "\t" not in t]


def build_binary() -> None:
    if BIN.exists():
        return
    print(f"building {BIN.name}...", file=sys.stderr)
    subprocess.run(
        ["cargo", "build", "-p", "qcaa-parity", "--bin", "classify_dump"],
        cwd=ROOT,
        check=True,
    )


def run_dumps(tokens_path: Path, py_out: Path, rs_out: Path) -> None:
    subprocess.run(
        [sys.executable, str(PY_DUMP), str(tokens_path), "--out", str(py_out)],
        cwd=ROOT,
        check=True,
    )
    build_binary()
    subprocess.run(
        [str(BIN), str(tokens_path), "--out", str(rs_out)],
        cwd=ROOT,
        check=True,
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tokens", help="reuse an existing tokens file")
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--count", type=int, default=5000)
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="fuzz_classify_") as tmp:
        tmp_dir = Path(tmp)
        if args.tokens:
            tokens_path = Path(args.tokens)
        else:
            tokens = generate(args.seed, args.count)
            tokens_path = tmp_dir / "tokens.txt"
            tokens_path.write_text("\n".join(tokens) + "\n", encoding="utf-8")

        py_out = tmp_dir / "py.json"
        rs_out = tmp_dir / "rs.json"
        run_dumps(tokens_path, py_out, rs_out)

        py_rows = json.loads(py_out.read_text(encoding="utf-8"))
        rs_rows = json.loads(rs_out.read_text(encoding="utf-8"))

        total = max(len(py_rows), len(rs_rows))
        mismatches = []
        for index in range(total):
            if index >= len(py_rows) or index >= len(rs_rows):
                mismatches.append((index, None, None))
                continue
            py = py_rows[index]
            rs = rs_rows[index]
            py_key = (py["type"], py["decision"], py["rule"])
            rs_key = (rs["type"], rs["decision"], rs["rule"])
            if py_key != rs_key:
                mismatches.append((index, py, rs))

        matched = total - len(mismatches)
        print(f"total tokens: {total}")
        print(f"matches:      {matched}")
        print(f"mismatches:   {len(mismatches)}")
        if not mismatches:
            return 0

        print("\nfirst 20 mismatches grouped by rule id:")
        groups: dict[str, list[tuple]] = defaultdict(list)
        for index, py, rs in mismatches[:20]:
            if py is None or rs is None:
                groups["<row-count>"].append((index, py, rs))
                continue
            key = f"rust={rs['rule'] or '<none>'} python={py['rule'] or '<none>'}"
            groups[key].append((index, py, rs))
        for rule, rows in groups.items():
            print(f"\n[{rule}] {len(rows)} shown")
            for index, py, rs in rows:
                if py is None or rs is None:
                    print(f"  #{index}: missing row on one side")
                    continue
                print(
                    f"  #{index} {rs['token']!r}: "
                    f"py={(py['type'], py['decision'], py['rule'])} "
                    f"rs={(rs['type'], rs['decision'], rs['rule'])}"
                )

        all_groups: dict[str, int] = defaultdict(int)
        decision_mismatches = 0
        for index, py, rs in mismatches:
            if py is None or rs is None:
                all_groups["<row-count>"] += 1
                continue
            all_groups[f"rust={rs['rule'] or '<none>'} python={py['rule'] or '<none>'}"] += 1
            if py["decision"] != rs["decision"]:
                decision_mismatches += 1
        print("\nall mismatches by rule id:")
        for rule, count in sorted(all_groups.items(), key=lambda item: -item[1]):
            print(f"  {rule}: {count}")
        print(f"\ndecision-changing mismatches: {decision_mismatches}")
        print(f"label-only mismatches:        {len(mismatches) - decision_mismatches}")
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
