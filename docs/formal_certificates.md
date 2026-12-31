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

When a certificate includes `external_replay_artifact`, `external_replay`, `external_sample_replay`, or `external_solver_replay` in `energy_breakdown`, that artifact must use schema `noetheris.external_solver_replay.v2` or `noetheris.external_solver_replay.v3` and satisfy the complete replay-evidence contract:

- `candidate_id`, `solver_boundary`, and `verification_authority` must be non-empty strings; the authority must be `noetheris.local_replay`.
- The artifact's problem and compiled-model hashes must equal their submitted counterparts. The problem hash must equal the certificate problem hash; the compiled-model hash must also equal the certificate value when one is present.
- `assignment_domain` must declare `vartype: "BINARY"` and provide unique `expected_variables`, `provided_variables`, `missing_variables`, `unknown_variables`, and `invalid_value_variables` arrays. The expected and provided sets must match, and all three error arrays must be empty.
- The assignment must be an object containing exactly the expected variables, with boolean values. Solver and embedding metadata must be objects.
- The producer status must be `producer_verified`, `energy_recomputed` must be true, and both structured `rejection_reasons` and textual `reasons` must be empty.
- Reported, recomputed, and replay energies, the energy difference, and the replay tolerance must be finite numbers. The tolerance must be non-negative. Reported and recorded energies must agree with the recomputed energy within the minimum of the certificate and replay tolerances; the recorded difference must agree with reported minus recomputed energy.
- The artifact hash must match the canonical hash of the evidence with the `artifact_hash` field omitted.

Any missing, malformed, inconsistent, or unsupported field rejects the certificate. Direct Python API callers are subject to the same object-key constraints as serialized JSON: assignment keys must be strings, and malformed in-memory mappings are rejected without relying on JSON parsing to normalize them. A partially populated legacy replay object is not accepted as verified evidence.

## Formal Surface

Lean models a simplified certificate-validity predicate, a replay-boundary acceptance predicate, and small true lemmas. The replay kernel states that an accepted candidate preserves reported/recomputed energy equality and hash identity under a declared context. The executable Python/Rust validators are the release enforcement path; Lean artifacts define reviewable kernels rather than whole-repository proofs.


## Independent compiled-model replay (v2)

External replay artifacts use `noetheris.external_solver_replay.v2`. Each artifact carries a canonical `compiled_model_snapshot` containing exactly the problem hash, problem type, QUBO model (variables, linear terms, quadratic terms, and constant), and variable metadata. This snapshot is the exact payload used to compute `compiled_model_hash`.

Certificate-side validation requires the certificate's own `compiled_model_hash` to be present and equal to the artifact hash. It independently recomputes the snapshot's RFC 8785 / SHA-256 content hash, validates the model structure and assignment domain, and evaluates the QUBO energy from the serialized coefficients. The independently computed energy must agree with the producer-recorded replay energy within the minimum of the certificate and replay tolerances. A self-consistent artifact hash alone is not accepted as an energy proof.

This establishes that the supplied assignment has the claimed energy under the content-addressed compiled-model snapshot. It does **not** establish that the compiler correctly derived that model from the original problem. That stronger compiler-correctness property requires independent recompilation, a verified compiler, or another separately trusted binding from the source problem to the compiled model. The `verification_authority` string is descriptive metadata, not a cryptographic attestation or trust anchor. Legacy v1 replay artifacts do not satisfy the v2 independent-replay contract and are rejected as verified evidence.


The v2 artifact status is `producer_verified` when the producer has completed its local replay checks, and `rejected` otherwise. Certificate-side validation does not promote that producer status by trust: it recomputes the model hash and energy itself, and the certificate's `verification_status: verified` is derived only after those independent checks pass. The replay assignment is also checked against the certificate's selected variables and any boolean witness bindings, preventing a rehashed replacement candidate from silently substituting a different certificate witness.


For an external replay artifact to be accepted, the certificate must provide a complete boolean assignment binding through either `selected_variables` or `witness_assignment`, over the compiled model's full variable domain. Partial or absent certificate-side bindings are rejected; any overlapping boolean witness fields must agree with the replay assignment.


## Source-bound replay evidence (v3)

The v3 replay contract extends the content-addressed compiled-model snapshot with the canonical source-problem snapshot and a compiler manifest. The source snapshot is hashed using the same RFC 8785 / SHA-256 profile and must reproduce the certificate's `problem_hash`. The manifest binds the declared compiler identifier, version, compilation contract, entrypoint, and effective parameters into `compiled_model_hash`.

Two statuses are deliberately separate:

- `source_binding_status: hash_verified` means the serialized source snapshot hashes to the certificate's declared problem hash.
- `compilation_correctness_status: not_verified` means the verifier has **not** established that the compiler correctly transformed that source into the supplied QUBO.

The manifest is a content-bound declaration, not proof of executable identity, provenance, or compiler correctness. Likewise, `source_binding_status: hash_verified` is a consistency check against the certificate's declared digest, not an authenticated statement about who supplied the source. If an actor can replace the certificate and all of its hashes, these unkeyed digests do not provide authenticity; that requires a signature or another independently trusted digest. The existing independent energy replay still establishes the assignment's energy relative to the content-addressed QUBO snapshot. It does not establish that the QUBO is the semantically correct compilation of the source problem. A valid energy replay over a semantically incorrect model may therefore pass the energy property while compilation correctness remains explicitly unverified.

Rust and Python validators enforce the v3 source hash, manifest structure, compiled-model hash, assignment binding, and energy replay contract. Neither implementation currently claims an independently verified source-to-QUBO compiler proof. The v2 schema remains supported for artifacts that do not carry source/compiler bindings.
