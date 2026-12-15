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
- NaN, positive/negative infinity, invalid Unicode, non-string object keys, and integers that cannot be represented safely in the JCS/I-JSON number domain are rejected. Applications requiring larger exact integers must encode them as strings under an explicit schema.
- Explicit `null` is distinct from an omitted property. Canonicalization does not add, remove, or default schema fields. Producers must first agree on the same schema and field-presence rules.
- SHA-256 is computed over the canonical UTF-8 bytes and rendered as `sha256:<lowercase-hex>`.

Rust uses `serde_jcs`; Python uses the Trail of Bits `rfc8785` implementation. Both consume the shared vectors in `tests/fixtures/canonical_json_v1.json`. The vectors are the executable compatibility contract for nested objects, arrays, Unicode and escaping, negative zero, subnormal values, exponent formatting, and digest equality.

Changing the canonicalization algorithm or the serialized schema changes fingerprints. Such a change requires a new canonicalization/schema version and an explicit migration plan. The `sha256:` prefix alone does not identify the canonicalization version.

**Important schema boundary:** JCS guarantees identical bytes only when both implementations serialize the same JSON value. It does not make structurally different Rust and Python certificate schemas equivalent. Cross-language certificate fingerprint parity remains unclaimed until the certificate field sets, names, defaults, and null/omission semantics are aligned and tested against shared certificate fixtures.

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
