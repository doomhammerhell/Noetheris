from __future__ import annotations

import pytest

from noetheris.certificates import stable_problem_hash
from noetheris.ir import StructuralSystem
from noetheris.qubo import (
    CompiledProblem,
    compile_system,
    QuadraticTerm,
    QuboModel,
    energy_breakdown,
    external_solver_replay_artifact,
    replay_external_solution,
)


def _compiled_hash(problem_hash: str, model: QuboModel, metadata: dict[str, str]) -> str:
    return stable_problem_hash({
        "problem_hash": problem_hash,
        "problem_type": "unit",
        "model": model.to_dict(),
        "variable_metadata": metadata,
    })


def _source_system(problem_type: str) -> StructuralSystem:
    node: dict[str, object] = {
        "id": "asset-1" if problem_type == "migration" else "node-1",
        "kind": "asset" if problem_type == "migration" else (
            "actor" if problem_type == "threshold" else "state"
        ),
        "label": "test node",
        "migration_candidates": (
            [{
                "candidate_id": "candidate-1",
                "target_algorithm": "ML-KEM-768",
                "migration_cost": 2.0,
                "downtime": 0.5,
                "risk_reduction": 0.8,
            }]
            if problem_type == "migration"
            else []
        ),
    }
    return StructuralSystem.from_dict({
        "system_id": "source-binding-test",
        "version": "0.1.0",
        "problem_type": problem_type,
        "nodes": [node],
        "edges": [],
        "constraints": [],
        "invariants": [],
        "objectives": [],
        "adversary_actions": [],
        "metadata": {"max_depth": "2", "threshold": "1"},
    })


@pytest.mark.parametrize("problem_type", ["invariant", "migration", "threshold"])
def test_structural_compiler_binds_canonical_source_and_manifest(problem_type: str) -> None:
    system = _source_system(problem_type)
    compiled = compile_system(system, problem_type)
    assert compiled.source_problem_snapshot == system.to_dict()
    assert stable_problem_hash(compiled.source_problem_snapshot) == compiled.problem_hash
    assert compiled.compiler_manifest is not None
    assert compiled.compiler_manifest["contract"] == "noetheris.structural_to_qubo.v1"
    assert compiled.compiler_manifest["entrypoint"].startswith("compile_")
    assert compiled.compiled_model_hash == stable_problem_hash({
        "problem_hash": compiled.problem_hash,
        "problem_type": compiled.problem_type,
        "model": compiled.model.to_dict(),
        "variable_metadata": dict(sorted(compiled.variable_metadata.items())),
        "source_problem_snapshot": compiled.source_problem_snapshot,
        "compiler_manifest": compiled.compiler_manifest,
    })


def test_compiler_manifest_identity_and_parameters_are_content_bound() -> None:
    compiled = compile_system(_source_system("threshold"), "threshold")
    assert compiled.compiler_manifest is not None
    base_payload = {
        "problem_hash": compiled.problem_hash,
        "problem_type": compiled.problem_type,
        "model": compiled.model.to_dict(),
        "variable_metadata": dict(sorted(compiled.variable_metadata.items())),
        "source_problem_snapshot": compiled.source_problem_snapshot,
        "compiler_manifest": compiled.compiler_manifest,
    }
    base_hash = stable_problem_hash(base_payload)
    changed_identity = dict(compiled.compiler_manifest)
    changed_identity["compiler_version"] = "0.1.1"
    identity_payload = {**base_payload, "compiler_manifest": changed_identity}
    assert stable_problem_hash(identity_payload) != base_hash
    changed_parameters = dict(compiled.compiler_manifest)
    changed_parameters["parameters"] = {
        **compiled.compiler_manifest["parameters"],
        "approval_penalty": 81.0,
    }
    parameter_payload = {**base_payload, "compiler_manifest": changed_parameters}
    assert stable_problem_hash(parameter_payload) != base_hash


@pytest.mark.parametrize("problem_type", ["invariant", "migration", "threshold"])
def test_structural_replay_artifact_marks_compiler_correctness_unverified(
    problem_type: str,
) -> None:
    compiled = compile_system(_source_system(problem_type), problem_type)
    assignment = {variable: False for variable in compiled.model.variables}
    energy = compiled.model.evaluate(assignment)
    artifact = external_solver_replay_artifact(
        compiled, assignment, reported_energy=energy
    )
    assert artifact["schema"] == "noetheris.external_solver_replay.v3"
    assert artifact["source_binding_status"] == "hash_verified"
    assert artifact["compilation_correctness_status"] == "not_verified"
    assert artifact["compiled_model_snapshot"]["source_problem_snapshot"] == (
        compiled.source_problem_snapshot
    )
    assert artifact["compiled_model_snapshot"]["compiler_manifest"] == (
        compiled.compiler_manifest
    )


def test_invariant_compiler_rejects_negative_depth_before_path_enumeration() -> None:
    system = StructuralSystem.from_dict({
        "system_id": "cyclic-depth-boundary",
        "version": "0.1.0",
        "problem_type": "invariant",
        "nodes": [{"id": "s", "kind": "state", "label": "S"}],
        "edges": [{
            "id": "loop",
            "source": "s",
            "target": "s",
            "kind": "transition",
            "cost": 1.0,
        }],
        "metadata": {},
    })
    with pytest.raises(ValueError, match="max_depth must be a non-negative integer"):
        compile_system(system, "invariant") if False else __import__(
            "noetheris.qubo.compiler", fromlist=["compile_invariant_search_to_qubo"]
        ).compile_invariant_search_to_qubo(system, max_depth=-1)


def test_threshold_compiler_tau_two_current_energy_is_monotone_in_approver_count() -> None:
    system = StructuralSystem.from_dict({
        "system_id": "two-of-three",
        "version": "0.1.0",
        "problem_type": "threshold",
        "nodes": [
            {"id": name, "kind": "actor", "label": name}
            for name in ("a", "b", "c")
        ],
        "edges": [],
        "metadata": {"threshold": "2"},
    })
    compiled = compile_system(system, "threshold")
    energies = []
    for count in range(4):
        assignment = {
            "a": count >= 1,
            "b": count >= 2,
            "c": count >= 3,
            "whitelist": False,
            "time_window": False,
        }
        energies.append(compiled.model.evaluate(assignment))
    assert energies == [200.0, 161.0, 82.0, -37.0]
    assert all(right < left for left, right in zip(energies, energies[1:]))


def test_qubo_energy_uses_deterministic_sorted_linear_term_order() -> None:
    model = QuboModel(
        variables=["z", "a", "b"],
        linear={"z": 1.0, "a": 1e16, "b": -1e16},
        constant=0.25,
    )
    assignment = {"z": True, "a": True, "b": True}
    expected = 0.25
    for variable in sorted(model.linear):
        expected += model.linear[variable]
    assert model.evaluate(assignment) == expected


def test_qubo_construction_and_solution() -> None:
    model = QuboModel(
        variables=["x", "y"],
        linear={"x": -2.0, "y": 1.0},
        quadratic=[QuadraticTerm("x", "y", 4.0)],
    )
    solution = model.exhaustive_solve()
    assert solution.assignment == {"x": True, "y": False}
    assert solution.energy == -2.0


def test_exactly_one_qubo_selects_minimum_cost() -> None:
    model = QuboModel.exactly_one_choice(
        {"path_0": 4.0, "path_1": 1.0, "path_2": 7.0}, penalty=20.0
    )
    solution = model.exhaustive_solve()
    assert solution.assignment["path_1"] is True
    assert sum(solution.assignment.values()) == 1


def test_qubo_to_ising_preserves_energy() -> None:
    model = QuboModel(
        variables=["x", "y"],
        linear={"x": -2.0, "y": 1.0},
        quadratic=[QuadraticTerm("x", "y", 5.0)],
        constant=0.5,
    )
    ising = model.to_ising()
    for x in (False, True):
        for y in (False, True):
            assignment = {"x": x, "y": y}
            spins = model.assignment_to_spins(assignment)
            assert abs(model.evaluate(assignment) - ising.evaluate(spins)) < 1e-9
    assert any(term.operator == "Z[x] Z[y]" for term in ising.hamiltonian_terms())


def test_qubo_validation_rejects_empty_names_and_non_finite_constant() -> None:
    invalid_models = (
        QuboModel(variables=[""]),
        QuboModel(variables=["   "]),
        QuboModel(variables=["x"], constant=float("nan")),
        QuboModel(variables=["x"], constant=float("inf")),
    )
    for model in invalid_models:
        try:
            model.validate()
        except ValueError:
            pass
        else:
            raise AssertionError("invalid QUBO model was accepted")


def test_qubo_rejects_incomplete_assignment() -> None:
    model = QuboModel(variables=["x", "y"], linear={"x": 1.0})
    try:
        model.evaluate({"x": True})
    except ValueError as exc:
        assert "missing variables" in str(exc)
    else:
        raise AssertionError("incomplete assignment was accepted")


def test_qubo_rejects_unknown_assignment_variables() -> None:
    model = QuboModel(variables=["x"], linear={"x": 1.0})
    try:
        model.evaluate({"x": True, "unexpected": False})
    except ValueError as exc:
        assert "unknown variables" in str(exc)
    else:
        raise AssertionError("assignment with unknown variables was accepted")


def test_energy_breakdown_rejects_incomplete_and_unknown_assignments() -> None:
    model = QuboModel(variables=["x", "y"], linear={"x": 1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash=_compiled_hash("sha256:problem", model, {"x": "unit", "y": "unit"}),
        model=model,
        variable_metadata={"x": "unit", "y": "unit"},
    )
    for assignment in ({"x": True}, {"x": True, "y": False, "extra": True}):
        try:
            energy_breakdown(compiled, assignment)
        except ValueError:
            pass
        else:
            raise AssertionError("invalid assignment domain was accepted")


def test_canonical_qubo_preserves_energy_with_duplicate_reverse_and_self_terms() -> None:
    model = QuboModel(
        variables=["x", "y"],
        linear={"x": 1.0},
        quadratic=[
            QuadraticTerm("x", "y", 2.0),
            QuadraticTerm("y", "x", 3.0),
            QuadraticTerm("x", "x", 4.0),
        ],
        constant=0.25,
    )
    canonical = model.canonicalized()
    assert canonical.linear["x"] == 5.0
    assert canonical.quadratic == [QuadraticTerm("x", "y", 5.0)]
    for x in (False, True):
        for y in (False, True):
            assignment = {"x": x, "y": y}
            assert model.evaluate(assignment) == canonical.evaluate(assignment)


def test_exact_solver_bound_does_not_block_structural_validation() -> None:
    variables = [f"x{i}" for i in range(25)]
    model = QuboModel(variables=variables, linear={variables[0]: -1.0})
    model.validate()
    try:
        model.exhaustive_solve()
    except ValueError as exc:
        assert "bounded to 24 variables" in str(exc)
    else:
        raise AssertionError("oversized exact solve was accepted")


def test_external_solution_replay_fails_closed() -> None:
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash=_compiled_hash("sha256:problem", model, {"x": "unit"}),
        model=model,
        variable_metadata={"x": "unit"},
    )
    verified = replay_external_solution(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash="sha256:problem",
        compiled_model_hash=compiled.compiled_model_hash,
    )
    assert verified["status"] == "producer_verified"
    assert verified["energy_recomputed"] is True

    assert replay_external_solution(compiled, {"x": True}, reported_energy=0.0)["status"] == "rejected"
    assert replay_external_solution(compiled, {"x": True}, problem_hash="bad")["status"] == "rejected"
    assert replay_external_solution(compiled, {}, reported_energy=0.0)["status"] == "rejected"
    assert replay_external_solution(compiled, {"x": True, "y": True}, reported_energy=-1.0)["status"] == "rejected"


@pytest.mark.parametrize("tolerance", [-1.0, float("nan"), float("inf"), True])
def test_external_replay_rejects_invalid_tolerance_argument(tolerance: object) -> None:
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash="sha256:compiled",
        model=model,
        variable_metadata={"x": "unit"},
    )
    try:
        external_solver_replay_artifact(
            compiled, {"x": True}, reported_energy=-1.0, tolerance=tolerance  # type: ignore[arg-type]
        )
    except ValueError as exc:
        assert "replay tolerance must be finite and non-negative" in str(exc)
    else:
        raise AssertionError("invalid replay tolerance was accepted")


@pytest.mark.parametrize("tolerance", [10**400, "1e-9"])
def test_external_replay_rejects_unrepresentable_or_non_numeric_tolerance(
    tolerance: object,
) -> None:
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash="sha256:compiled",
        model=model,
        variable_metadata={"x": "unit"},
    )
    try:
        external_solver_replay_artifact(
            compiled, {"x": True}, reported_energy=-1.0, tolerance=tolerance  # type: ignore[arg-type]
        )
    except ValueError as exc:
        assert "replay tolerance must be finite and non-negative" in str(exc)
    else:
        raise AssertionError("invalid replay tolerance was accepted")


@pytest.mark.parametrize(
    "metadata",
    [{"non_finite": float("nan")}, {"unsafe_integer": 10**400}],
)
def test_external_replay_rejects_noncanonical_solver_metadata(
    metadata: dict[str, object],
) -> None:
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash="sha256:compiled",
        model=model,
        variable_metadata={"x": "unit"},
    )
    artifact = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        solver_metadata=metadata,
    )
    assert artifact["status"] == "rejected"
    assert "solver_metadata_malformed" in {
        reason["code"] for reason in artifact["rejection_reasons"]
    }
    assert artifact["artifact_hash"].startswith("sha256:")


@pytest.mark.parametrize(
    ("assignment", "expected_code"),
    [
        ({"x": 1.0}, "assignment_value_malformed"),
        ({1: True}, "assignment_variable_name_malformed"),
        ({1: True, "1": False}, "assignment_variable_name_malformed"),
    ],
)
def test_external_replay_rejects_noncanonical_assignment_inputs(
    assignment: dict[object, object], expected_code: str
) -> None:
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash="sha256:compiled",
        model=model,
        variable_metadata={"x": "unit"},
    )
    artifact = external_solver_replay_artifact(
        compiled,
        assignment,  # type: ignore[arg-type]
        reported_energy=-1.0,
    )
    assert artifact["status"] == "rejected"
    assert expected_code in {
        reason["code"] for reason in artifact["rejection_reasons"]
    }


@pytest.mark.parametrize("reported_energy", [float("nan"), float("inf"), 10**400, True])
def test_external_replay_rejects_non_finite_or_non_numeric_reported_energy(
    reported_energy: object,
) -> None:
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash="sha256:compiled",
        model=model,
        variable_metadata={"x": "unit"},
    )
    artifact = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=reported_energy,  # type: ignore[arg-type]
    )
    assert artifact["status"] == "rejected"
    assert artifact["reported_energy"] is None
    assert artifact["artifact_hash"].startswith("sha256:")
    assert any(
        reason["code"] in {"reported_energy_malformed", "reported_energy_not_finite"}
        for reason in artifact["rejection_reasons"]
    )


def test_external_replay_artifact_records_explicit_rejection_codes() -> None:
    model = QuboModel(variables=["x", "y"], linear={"x": -1.0, "y": 2.0})
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash="sha256:problem",
        compiled_model_hash=_compiled_hash("sha256:problem", model, {"x": "unit", "y": "unit"}),
        model=model,
        variable_metadata={"x": "unit", "y": "unit"},
    )
    accepted = external_solver_replay_artifact(
        compiled,
        {"x": 1, "y": 0},
        reported_energy=-1.0,
        problem_hash="sha256:problem",
        compiled_model_hash=compiled.compiled_model_hash,
        solver_metadata={"solver": "local_reference"},
    )
    assert accepted["schema"] == "noetheris.external_solver_replay.v2"
    assert accepted["status"] == "producer_verified"
    assert accepted["artifact_hash"].startswith("sha256:")
    assert accepted["assignment_domain"]["missing_variables"] == []
    assert accepted["assignment_domain"]["unknown_variables"] == []
    assert accepted["recomputed_energy"] == -1.0

    rejected_cases = {
        "problem_hash_mismatch": external_solver_replay_artifact(
            compiled,
            {"x": True, "y": False},
            reported_energy=-1.0,
            problem_hash="sha256:wrong",
            compiled_model_hash="sha256:compiled",
        ),
        "compiled_model_hash_mismatch": external_solver_replay_artifact(
            compiled,
            {"x": True, "y": False},
            reported_energy=-1.0,
            problem_hash="sha256:problem",
            compiled_model_hash="sha256:wrong",
        ),
        "assignment_missing_variables": external_solver_replay_artifact(
            compiled,
            {"x": True},
            reported_energy=-1.0,
        ),
        "assignment_unknown_variables": external_solver_replay_artifact(
            compiled,
            {"x": True, "y": False, "z": True},
            reported_energy=-1.0,
        ),
        "reported_energy_mismatch": external_solver_replay_artifact(
            compiled,
            {"x": True, "y": False},
            reported_energy=3.0,
        ),
        "solver_metadata_malformed": external_solver_replay_artifact(
            compiled,
            {"x": True, "y": False},
            reported_energy=-1.0,
            solver_metadata="not-a-mapping",  # type: ignore[arg-type]
        ),
        "embedding_metadata_malformed": external_solver_replay_artifact(
            compiled,
            {"x": True, "y": False},
            reported_energy=-1.0,
            embedding_metadata="not-a-mapping",  # type: ignore[arg-type]
        ),
    }
    for expected_code, artifact in rejected_cases.items():
        assert artifact["status"] == "rejected"
        assert expected_code in {
            reason["code"] for reason in artifact["rejection_reasons"]
        }
