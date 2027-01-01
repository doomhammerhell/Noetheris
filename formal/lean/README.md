# Lean Artifacts

The Lean files define a compact formal surface for graph invariants, structural IR records, QUBO/Ising energy, migration policy predicates, threshold authorization semantics, circuit-oracle truth tables, and energy-certificate consistency.

The release does not claim machine-checked end-to-end compiler correctness. The modules contain small definitions and lemmas that compile and can be extended into a larger proof development.

Included modules:

- `Basic.lean`: elementary Boolean and list lemmas used by the package.
- `GraphInvariant.lean`: finite graph reachability and forbidden-state predicates.
- `EnergyCertificate.lean`: certificate consistency over explicit energy terms.
- `IsingEnergy.lean`: diagonal Ising energy definitions for Hamiltonian mapping.
- `StructuralIR.lean`: nodes, edges, constraints, and structural validity predicates.
- `QuboEnergy.lean`: binary assignments and QUBO energy evaluation.
- `MigrationPolicy.lean`: simple policy predicates for asset migration choices.
- `ThresholdPolicy.lean`: at-least-threshold authorization predicate, nonnegative slack equivalence, and whitelist/time-window conjunction. It does not yet prove the Python QUBO compiler.
- `CircuitOracle.lean`: finite truth-table semantics for Boolean oracle evaluation.
- `ReplayBoundary.lean`: simplified replay acceptance over hashes, assignment completeness, metadata well-formedness, and reported/recomputed energy equality.

`ReplayBoundary.lean` is a small formal kernel for the external-candidate replay boundary. It proves local lemmas about the simplified predicate only; it is not an end-to-end proof of the Python or Rust implementation.

Build with:

```bash
cd formal/lean
lake build
```
