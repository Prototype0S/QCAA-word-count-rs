# Fixtures

Committed:

- `qcqa_stress_test.docx` — synthetic, exercises every rule. Regenerate with
  `python fixtures/make_stress_test.py` from this directory.
- `qcqa_stress_test_qcaa_decisions.json` — v3 decisions file, for load tests.

Generated, ignored: `py.json`, `rs.json`, any `*_qcaa_preview.html`.

Real student reports go in `corpus/` at the repo root and are **never
committed**; the parity harness accepts a directory.
