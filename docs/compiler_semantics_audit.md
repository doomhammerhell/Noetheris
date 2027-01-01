# StructuralSystem-to-QUBO Compiler Semantics Audit

**Status:** preliminary implementation audit, not a correctness proof.

This document records the mathematical behavior of the current Python compiler implementation. It distinguishes source behavior from intended semantics. The open proof and refinement work is tracked in [issue #34](https://github.com/doomhammerhell/Noetheris/issues/34).

## Scope and common model

The current compiler entrypoints are:

- `compile_invariant_search_to_qubo`
- `compile_pqc_migration_to_qubo`
- `compile_threshold_policy_to_qubo`

Each emits a binary quadratic model evaluated as:

```text
E(x) = constant + sum_i linear[i] * x_i
                 + sum_(i,j) quadratic[i,j] * x_i * x_j
```

The compiler does not generically lower every field of `StructuralSystem`. Each entrypoint reads a specific subset. A source hash proves identity of the serialized source object, not that ignored fields influenced the generated model.

## 1. Invariant search

The compiler chooses an initial state from the first constraint whose ID begins with `initial` and has a node, otherwise from the first state node. It enumerates transition paths from that state up to `max_depth`, including the zero-edge path. Cycles are unrolled to the depth bound.

For each enumerated path `p`, the current path cost is:

```text
c_p = sum(edge.cost)
    + 3 * count(adversarial edges)
    + (0 if any path state is forbidden else target_weight)

target_weight = sum(invariant weights), or 100 if that sum is zero
```

The forbidden-state set is collected from `system.invariants` entries with kind `forbidden_state`. The compiler uses their node lists and aggregate weight, but not their expression text. A path touching a forbidden state receives no target-weight term, while a path not touching one receives the term. This is consistent with searching for a low-cost counterexample path, not with penalizing forbidden-state paths. That distinction must be explicit in the source contract.

The generated exactly-one QUBO uses penalty `P = 100`:

```text
E(S) = P + sum(p in S, c_p) - P*|S| + 2*P*choose(|S|, 2)
```

For one selected path, the energy is its path cost. For zero selected paths, energy is 100. For two selected paths, energy is 100 plus both path costs. Since path costs are non-negative under current validation, multi-selection does not beat the empty assignment; however, the empty assignment can beat a single path whenever every path cost is greater than 100. Therefore the fixed penalty does not, by itself, prove that an exactly-one assignment is optimal for every accepted input.

Other `constraints`, objectives, adversary actions, and most invariant fields are not encoded by this entrypoint. They must not be assumed enforced merely because they exist in the source IR.

A negative depth was previously unsafe for cyclic graphs because recursion stopped only when `depth == max_depth`. The compiler now rejects negative and non-integer depth values before path enumeration. Zero is a valid bound and emits only the initial-state path.

## 2. PQC migration

For each migration candidate `i` belonging to asset `a`, the current linear coefficient is:

```text
l_i = -10 * risk_weight_a * hndl_multiplier_a * risk_reduction_i
      + migration_cost_i
      + 1.5 * downtime_i
      - 80 * compliance_reward_i
```

Here `compliance_reward_i` is 1 only when the asset requires compliance and the candidate satisfies it. The constant is:

```text
C = sum(10 * risk_weight_a * hndl_multiplier_a) over asset nodes
```

Candidate pairs for the same asset receive a `+500*x_i*x_j` term. For each dependency edge `a -> b`, every candidate on `a` receives `+90*x_i`, and every pair consisting of a candidate on `a` and one on `b` receives `-90*x_i*x_j`. The dependency contribution for one selected source candidate is therefore reduced when a target candidate is also selected.

The compiler currently does not require any candidate to be selected for an asset. The `+500` term discourages multiple selections, but it is a finite penalty and is not automatically sufficient to dominate arbitrarily large negative candidate rewards. Fields such as `hybrid`, `incompatible_with`, and crypto key lifetime are serialized in the source/reverse map but do not currently affect the QUBO coefficients. That is a limitation of the present encoding, not an enforced constraint.

## 3. Threshold policy

Let `k` be the number of selected actor variables and `tau_eff = max(1, tau)`, where `tau` is read from source metadata. The implementation initializes all linear coefficients to 1.0, subtracts `80/tau_eff` from each actor, adds `-80/tau_eff` for each actor pair, and subtracts 70 and 50 from the whitelist and time-window coefficients. Consequently the actual energy is:

```text
E(k,w,t) = 200
         + k * (1 - 80/tau_eff)
         - (80/tau_eff) * choose(k, 2)
         - 69*w
         - 49*t
```

The policy-variable coefficients are -69 and -49, not -70 and -50, because their initial +1 linear terms remain in the model.

The one-step change in actor energy is:

```text
E(k+1,w,t) - E(k,w,t) = 1 - 80*(k+1)/tau_eff
```

For `tau = 2`, the actor-only energies for `k = 0,1,2,3` are `200, 161, 82, -37`. Every additional approver lowers energy. The implementation therefore rewards additional approvals for the common two-of-three case; it does not establish the Boolean predicate `sum(approvals) >= threshold` as a feasibility condition. Whitelist and time-window variables are independent rewards, not hard constraints. The compiler also ignores the declared constraints, invariants, objectives, approval edges, and related metadata. See [the threshold source contract and compiler gap](threshold_policy_semantics.md) for the formal predicate, corrected arithmetic, and unresolved objective semantics.

## 4. Numeric and proof boundary

The executable compilers use binary64 floating-point coefficients and accumulation. Current hashes bind the serialized numeric values; they do not prove that arithmetic transformations preserve an exact mathematical objective. Formal refinement must specify whether the target semantics are rational, real, or IEEE-754 binary64, and prove the corresponding relation or a sound error bound.

No current theorem establishes the source-to-QUBO refinement for these three compiler entrypoints. Replay v3 therefore correctly leaves `compilation_correctness_status` at `not_verified`. The compiler manifest is descriptive, content-bound metadata, not a proof or attestation.
