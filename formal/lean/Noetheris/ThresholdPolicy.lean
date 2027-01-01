namespace Noetheris

/-- The cardinality part of an at-least-threshold authorization policy. -/
def ThresholdSatisfied (approvals threshold : Nat) : Prop :=
  threshold ≤ approvals

/-- A nonnegative slack witness for an at-least-threshold assignment. -/
def HasThresholdSlack (approvals threshold : Nat) : Prop :=
  ∃ slack : Nat, approvals = threshold + slack

/--
The at-least-threshold predicate is equivalent to the existence of a
nonnegative slack value. This is the arithmetic basis for a future
quadratic penalty encoding; it does not yet define a binary slack layout
or prove a QUBO refinement.
-/
theorem threshold_satisfied_iff_slack
    (approvals threshold : Nat) :
    ThresholdSatisfied approvals threshold ↔
      HasThresholdSlack approvals threshold := by
  unfold ThresholdSatisfied HasThresholdSlack
  induction approvals generalizing threshold with
  | zero =>
      cases threshold with
      | zero =>
          simp
      | succ threshold =>
          constructor
          · intro h
            simp at h
          · rintro ⟨slack, h⟩
            have impossible : 0 = Nat.succ (threshold + slack) := by
              simpa [Nat.succ_add] using h
            exact Nat.noConfusion impossible
  | succ approvals ih =>
      cases threshold with
      | zero =>
          simp
      | succ threshold =>
          simpa [Nat.succ_add] using (ih threshold)

/-- The custody example requires all three authorization conditions. -/
def ThresholdPolicyAuthorized
    (approvals threshold : Nat)
    (whitelisted insideWindow : Bool) : Prop :=
  ThresholdSatisfied approvals threshold ∧
    whitelisted = true ∧ insideWindow = true

theorem authorized_implies_threshold
    (approvals threshold : Nat)
    (whitelisted insideWindow : Bool)
    (h : ThresholdPolicyAuthorized approvals threshold whitelisted insideWindow) :
    threshold ≤ approvals := by
  exact h.1

theorem authorized_implies_whitelisted
    (approvals threshold : Nat)
    (whitelisted insideWindow : Bool)
    (h : ThresholdPolicyAuthorized approvals threshold whitelisted insideWindow) :
    whitelisted = true := by
  exact h.2.1

theorem authorized_implies_inside_window
    (approvals threshold : Nat)
    (whitelisted insideWindow : Bool)
    (h : ThresholdPolicyAuthorized approvals threshold whitelisted insideWindow) :
    insideWindow = true := by
  exact h.2.2

end Noetheris
