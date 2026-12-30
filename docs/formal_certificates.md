# Formal Energy Certificates

## Purpose

Noetheris treats optimization and diagnostic outputs as untrusted until replayed by a deterministic verifier.

## Schema

Certificates include:

- certificate version and repository version;
- problem type;
- canonical problem hash;
- solver or algorithm name;
- deterministic seed;
- input file hash where supplied;
- compiled model hash where supplied;
- selected variables;
- witness assignment;
- objective value and energy breakdown;
- satisfied and violated constraints;
- residual risk where applicable;
- proof obligations;
- verification status;
- deterministic timestamp strategy;
- reproducibility metadata.

## Validation

Validation recomputes energy contributions, recomputes total energy, checks constraint polarity, rejects violated constraints for accepted certificates, checks optional problem hash, checks status consistency, rejects nondeterministic timestamp strategies, and rejects inconsistent external replay evidence embedded in the energy breakdown.

## Replay

```bash
python3 -m noetheris.certificates.validate examples/example_energy_certificate.json
python3 -m noetheris.certificates.replay examples/example_energy_certificate.json
```

Replay emits validation status and certificate fingerprint. Stronger model-specific replay is represented by compiled model hashes and strict QUBO energy evaluation in the compiler layer.

The producer boundary is covered by parameterized tests for negative/non-finite/oversized tolerances, non-string variable names, float-versus-integer binary values, non-finite or oversized reported energies, and non-canonical solver metadata. These tests exercise artifact generation separately from certificate deserialization and replay validation.

The replay-artifact producer validates its own inputs before emitting evidence: replay tolerances must be finite, non-negative numeric values; assignment variable names must be strings; binary values are booleans or integer 0/1 values (floating-point lookalikes are rejected); and reported energies must be finite binary64-representable JSON numbers. Invalid user-supplied tolerance arguments raise `ValueError`; malformed candidate data produces a rejected artifact with a stable rejection code. This input boundary is distinct from certificate-side validation, which independently checks the serialized artifact.

When a certificate includes `external_replay_artifact`, `external_replay`, `external_sample_replay`, or `external_solver_replay` in `energy_breakdown`, that artifact must use schema `noetheris.external_solver_replay.v1` and satisfy the complete replay-evidence contract:

- `candidate_id`, `solver_boundary`, and `verification_authority` must be non-empty strings; the authority must be `noetheris.local_replay`.
- The artifact's problem and compiled-model hashes must equal their submitted counterparts. The problem hash must equal the certificate problem hash; the compiled-model hash must also equal the certificate value when one is present.
- `assignment_domain` must declare `vartype: "BINARY"` and provide unique `expected_variables`, `provided_variables`, `missing_variables`, `unknown_variables`, and `invalid_value_variables` arrays. The expected and provided sets must match, and all three error arrays must be empty.
- The assignment must be an object containing exactly the expected variables, with boolean values. Solver and embedding metadata must be objects.
- The status must be `verified`, `energy_recomputed` must be true, and both structured `rejection_reasons` and textual `reasons` must be empty.
- Reported, recomputed, and replay energies, the energy difference, and the replay tolerance must be finite numbers. The tolerance must be non-negative. Reported and recorded energies must agree with the recomputed energy within the minimum of the certificate and replay tolerances; the recorded difference must agree with reported minus recomputed energy.
- The artifact hash must match the canonical hash of the evidence with the `artifact_hash` field omitted.

Any missing, malformed, inconsistent, or unsupported field rejects the certificate. Direct Python API callers are subject to the same object-key constraints as serialized JSON: assignment keys must be strings, and malformed in-memory mappings are rejected without relying on JSON parsing to normalize them. A partially populated legacy replay object is not accepted as verified evidence.

## Formal Surface

Lean models a simplified certificate-validity predicate, a replay-boundary acceptance predicate, and small true lemmas. The replay kernel states that an accepted candidate preserves reported/recomputed energy equality and hash identity under a declared context. The executable Python/Rust validators are the release enforcement path; Lean artifacts define reviewable kernels rather than whole-repository proofs.
