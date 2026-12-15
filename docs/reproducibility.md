# Reproducibility

Noetheris v0.1.0 is designed around deterministic local replay.

## Deterministic Inputs

Primary inputs are JSON Structural IR files under `examples/structural_ir/`. Each IR object has canonical serialization and a SHA-256 hash. Legacy graph examples remain runnable for compatibility, but the release kernel centers on Structural IR.

## Canonical JSON and Hash Contract

Noetheris canonical hashing uses the JSON Canonicalization Scheme (JCS), standardized by [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785.html). The canonicalization contract is versioned as `noetheris-jcs-v1`.

- Canonical output is UTF-8 JSON with no insignificant whitespace.
- Object properties are sorted recursively by their unescaped names, compared as unsigned UTF-16 code units. Array element order is preserved; objects inside arrays are canonicalized recursively.
- Strings are emitted using the RFC 8785 escaping rules. Unicode code points are preserved as supplied; Unicode normalization is not performed.
- Numbers use ECMAScript-compatible IEEE 754 binary64 serialization. Negative zero is serialized as `0`; exponent notation follows the RFC's ECMAScript rules.
- NaN, positive/negative infinity, invalid Unicode, non-string object keys, byte-buffer values, and integer JSON values outside the inclusive range [-(2^53 - 1), 2^53 - 1] are rejected. This deliberately applies the safe-integer restriction even to larger integer magnitudes that happen to be exactly representable as binary64, matching the Python `rfc8785` implementation. IEEE-754 float values remain governed by JCS binary64 serialization, including integral floats above that integer range. Applications requiring larger exact integers must encode them as strings under an explicit schema.
- Explicit `null` is distinct from an omitted property. Canonicalization does not add, remove, or default schema fields. Producers must first agree on the same schema and field-presence rules.
- SHA-256 is computed over the canonical UTF-8 bytes and rendered as `sha256:<lowercase-hex>`.

Rust uses `serde_jcs`; Python uses the Trail of Bits `rfc8785` implementation. Both consume the shared vectors in `tests/fixtures/canonical_json_v1.json`. The vectors are the executable compatibility contract for nested objects, arrays, Unicode and escaping, negative zero, subnormal values, exponent formatting, and digest equality.

Changing the canonicalization algorithm or the serialized schema changes fingerprints. Such a change requires a new canonicalization/schema version and an explicit migration plan. The `sha256:` prefix alone does not identify the canonicalization version.

### EnergyCertificate v1 Schema

The normative certificate shape is defined in [`docs/schemas/energy-certificate-v1.schema.json`](schemas/energy-certificate-v1.schema.json). Rust's `EnergyCertificate` and Python's `EnergyCertificate.from_dict` implement the same field names, JSON types, defaults, and legacy-input expansion rules.

- Every field in the v1 output schema is serialized. Optional scalar fields are represented as explicit JSON `null`; empty maps and arrays remain `{}` and `[]`.
- Missing fields introduced after the legacy Rust certificate representation are expanded to the same defaults in Rust and Python. This preserves the legacy input shape while producing the complete v1 output shape.
- Unknown fields are rejected. The parser rejects wrong JSON types rather than silently coercing booleans, strings, and numbers.
- `reproducibility_seed` is bounded by the JCS safe integer maximum, 2^53 - 1. Larger exact values must be represented as strings under a separately versioned schema.
- The full and legacy fixtures in `tests/fixtures/energy_certificate_v1.json` are consumed by both language test suites. They assert byte-identical canonical JSON and identical SHA-256 fingerprints.

The shared fixtures establish certificate fingerprint parity for the tested full-schema and legacy-default cases. This is an executable compatibility claim for those vectors, not a proof that arbitrary application-specific witness or energy-breakdown payloads are semantically equivalent. Those payloads must still obey the declared JSON schema.

## Deterministic Solvers

The exact solver enumerates binary assignments in lexical variable order and is bounded to small instances. The simulated annealing baseline is deterministic under explicit seed.

## Certificates

Certificates bind problem hash, selected variables, witness data, energy terms, constraints, proof obligations, deterministic seed, and canonical fingerprint. Validation recomputes energy terms and rejects arithmetic or status inconsistencies.

## Release Gate

```bash
bash scripts/run_audit.sh
```

The audit gate runs Rust check/test/format/clippy, Python compilation, pytest, examples, CLI commands, benchmark generation, certificate validation and replay, deterministic-output checks, optional backend availability checks, Lean build when Lake is available, and source scans for release-residue terms.

## Benchmark Artifacts

```bash
bash scripts/run_benchmarks.sh
```

The benchmark runner regenerates `benchmarks/results/noetheris_v0_1_baseline.json` and `.csv`. The committed baseline sets `runtime_seconds` to `null` and records a `runtime_policy` field because local timing is machine-dependent. Structural fields, hashes, seeds, replay status, energies, solver labels, oracle metrics, CV leakage, and model sizes are the reproducibility-critical data. Use `python3 benchmarks/run_measured_benchmarks.py` for host-specific timing with environment metadata.

## Solver-Boundary Evidence

```bash
python3 scripts/generate_release_results.py
```

The release evidence generator writes `docs/results/solver_boundary_evidence.json`. That artifact records the QUBO exchange hash, replay artifact hash, replay status, replay authority, rejection-code coverage, and solver/embedding metadata boundaries. Optional Ocean and Qiskit availability are intentionally represented as deterministic policy fields with runtime probe commands. The committed baseline does not encode whether a contributor's local machine happened to have `dimod` or Qiskit installed.
