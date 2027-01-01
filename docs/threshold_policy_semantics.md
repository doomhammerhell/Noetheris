# Threshold Policy Semantics: Source Contract and Compiler Gap

**Status:** formalized source predicate and audited current compiler behavior. This is not yet a source-to-QUBO refinement proof.

## 1. Scope

This document fixes a deliberately narrow contract for the two-of-three custody example in `examples/structural_ir/threshold_policy_ir.json`. It does not claim that every possible `StructuralSystem` with `problem_type = threshold` has these semantics.

The example declares three actor nodes, a threshold of two, a whitelist condition, a time-window condition, and approval edges. Its TLA+ model authorizes only when all three conditions hold:

\[
|A| \geq \tau \quad\land\quad W \quad\land\quad T.
\]

Here, (A) is the set of distinct approved actors, (W) means the destination is whitelisted, and (T) means the authorization is inside the permitted time window.

The IR objective says to minimize approvals and adversarial edges. That is an optimization objective over assignments satisfying the authorization predicate, not a substitute for the predicate itself. The current IR does not yet specify a unique scalar weighting between approval count, edge cost, and adversarial status. The compiler must not invent one.

## 2. Exact source predicate

For a finite actor set (S), assignment (a:S\to\{0,1\}), threshold (	au\in\mathbb{N}), and Boolean policy conditions (w,t), define:

\[
k(a)=\sum_{s\in S}a(s)
\]

\[
\operatorname{Authorized}(a,w,t,\tau)
\iff
\tau\leq k(a)\;\land\;w=1\;\land\;t=1.
\]

The threshold portion has an equivalent nonnegative-slack witness:

\[
\tau\leq k
\iff
\exists s\in\mathbb{N}: k=\tau+s.
\]

The Lean module `Noetheris.ThresholdPolicy` defines this predicate and proves this equivalence. It also defines the full conjunction used by the example. This is a proof about the mathematical predicate, not yet a proof that the Python compiler emits an equivalent QUBO.

The sample uses `threshold = 2`. The compiler currently coerces metadata using Python `int(...)`, defaults missing metadata to 2, and clamps the divisor with `max(1, threshold)`. The source contract for a corrected compiler should instead reject thresholds outside (1\leq\tau\leq|S|), unless a separately documented policy explicitly permits an impossible or vacuous threshold. This validation is not currently performed by `StructuralSystem.validate()`.

## 3. Observed Python compiler projection

The current `compile_threshold_policy_to_qubo` does not interpret the declared constraints, invariants, objectives, or approval edges. Its source projection is:

- one binary variable for each node with `kind == "actor"`;
- two additional binary variables named `whitelist` and `time_window`, whether or not matching policy nodes exist;
- `threshold` from metadata, defaulting to 2 and converted with `int`;
- fixed coefficients 80, 70, and 50.

The metadata `high_value_requires_whitelist` and `time_window_hours` is not read. The declared `cardinality_at_least`, `equality`, and objective expressions are not parsed. Approval-edge costs and adversarial labels are not read.

Let (n=|S|), (k) be the number of selected actor variables, and (\tau_e=\max(1,\tau)). Because the implementation initializes every variable's linear coefficient to (+1), then subtracts 70 and 50 from the two policy variables, the actual energy is:

\[
E(k,w,t)=200
+k\left(1-\frac{80}{\tau_e}\right)
-\frac{80}{\tau_e}\binom{k}{2}
-69w-49t.
\]

The (-69w) and (-49t) terms are important: the initial (+1) linear coefficients remain in the final model. An earlier preliminary audit omitted those (+1) terms when writing the policy-variable contributions; this document corrects that arithmetic.

The actor-count increment is:

\[
E(k+1,w,t)-E(k,w,t)
=1-\frac{80(k+1)}{\tau_e}.
\]

For (	au=2), the actor-only energies for (k=0,1,2,3) are (200,161,82,-37). The model therefore rewards selecting more actors for the sample policy. It does not encode (k\geq2) as a feasibility condition. Independently, setting either policy variable to true lowers energy by 69 or 49, respectively; neither is a hard condition.

## 4. Required corrected encoding shape

A corrected compiler must separate:

1. **Feasibility:** threshold, whitelist, and time-window predicates.
2. **Objective:** the explicitly specified cost of selected approvals and adversarial edges.
3. **Encoding:** a QUBO whose global minimizers satisfy the feasibility predicates under stated coefficient bounds.

For the threshold predicate, a standard starting point is a nonnegative slack relation:

\[
k-\tau-s=0,\qquad s\in\{0,\ldots,n-\tau\}.
\]

The squared residual is quadratic in binary actor and slack bits after expansion, provided the slack representation and its range are encoded soundly. A binary slack representation needs an explicit upper-bound treatment; merely allocating enough bits can admit values above (n-\tau). A unary or bounded-domain encoding may be easier to audit, at the cost of more variables.

Whitelist and time-window requirements can be represented as hard constraints or finite penalties. If finite penalties are used, the proof must establish a strict bound: every infeasible assignment must cost more than at least one feasible assignment, including the entire allowed range of the optimization objective. No fixed penalty is justified until the objective range and all coefficient domains are bounded.

For the sample, the objective still needs a precise definition. Candidate interpretations include minimizing the number of approvals, minimizing the sum of selected approval-edge costs, and applying an additional adversarial-edge penalty. They are not interchangeable. The existing text “minimize approvals and adversarial edges” does not specify a scalarization or lexicographic priority. The compiler must not silently choose one.

## 5. Numeric semantics

The Python QUBO implementation stores coefficients as binary64 floats and evaluates them using floating-point accumulation. A mathematical proof over integers or rationals does not automatically prove equivalence to that implementation. A refinement proof must either:

- define the executable semantics as IEEE-754 binary64, including operation order and rounding; or
- use exact coefficient representations and prove the conversion boundary separately.

Non-finite values, integer coercion, threshold bounds, slack range, and penalty domination are part of the contract, not implementation details to wave away.

## 6. Proof boundary

The Lean theorem currently establishes only:

\[
\tau\leq k \iff \exists s\in\mathbb{N}: k=\tau+s.
\]

It does not prove a QUBO expansion, penalty domination, Python/Rust parity, or end-to-end compiler correctness. Replay v3 must continue to report `compilation_correctness_status: not_verified` until an independent verifier checks the corresponding refinement evidence.
