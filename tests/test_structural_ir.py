from __future__ import annotations

from pathlib import Path

import pytest

from noetheris.ir import StructuralSystem
from noetheris.qubo import (
    compile_invariant_search_to_qubo,
    compile_pqc_migration_to_qubo,
    compile_threshold_policy_to_qubo,
    evaluate_energy,
    explain_solution,
    solve_exact,
    solve_simulated_annealing,
)


ROOT = Path(__file__).resolve().parents[1]


def test_structural_ir_examples_load_validate_and_hash() -> None:
    for name in (
        "consensus_safety_ir.json",
        "pqc_migration_ir.json",
        "threshold_policy_ir.json",
        "cv_gkp_diagnostic_ir.json",
        "saga_failure_ir.json",
    ):
        system = StructuralSystem.from_json_file(ROOT / "examples" / "structural_ir" / name)
        system.validate()
        assert system.canonical_hash().startswith("sha256:")


def test_invariant_ir_compiles_and_reverse_maps() -> None:
    system = StructuralSystem.from_json_file(
        ROOT / "examples" / "structural_ir" / "consensus_safety_ir.json"
    )
    compiled = compile_invariant_search_to_qubo(system)
    first = compiled.to_dict()
    second = compile_invariant_search_to_qubo(system).to_dict()
    assert first == second
    solution = solve_exact(compiled)
    explanation = explain_solution(compiled, solution)
    assert explanation["selected"]
    assert evaluate_energy(compiled, solution.assignment) == solution.energy


def test_migration_and_threshold_ir_compile() -> None:
    migration = StructuralSystem.from_json_file(
        ROOT / "examples" / "structural_ir" / "pqc_migration_ir.json"
    )
    compiled_migration = compile_pqc_migration_to_qubo(migration)
    assert compiled_migration.model.variables
    threshold = StructuralSystem.from_json_file(
        ROOT / "examples" / "structural_ir" / "threshold_policy_ir.json"
    )
    compiled_threshold = compile_threshold_policy_to_qubo(threshold)
    assert compiled_threshold.model.variables


def test_simulated_annealing_is_seed_deterministic() -> None:
    system = StructuralSystem.from_json_file(
        ROOT / "examples" / "structural_ir" / "threshold_policy_ir.json"
    )
    compiled = compile_threshold_policy_to_qubo(system)
    first = solve_simulated_annealing(compiled, seed=99, sweeps=32)
    second = solve_simulated_annealing(compiled, seed=99, sweeps=32)
    assert first == second



def _migration_ir(candidates: list[dict[str, object]]) -> dict[str, object]:
    return {
        "system_id": "migration-validation",
        "problem_type": "pqc_migration",
        "nodes": [
            {
                "id": "asset-a",
                "kind": "asset",
                "label": "Asset A",
                "migration_candidates": candidates,
            }
        ],
        "edges": [],
    }


def test_migration_candidate_schema_round_trips_all_fields() -> None:
    candidate = {
        "candidate_id": "mlkem-768",
        "target_algorithm": "ML-KEM-768",
        "migration_cost": 2.0,
        "downtime": 0.5,
        "risk_reduction": 0.8,
        "hybrid": True,
        "compliance_satisfies": True,
        "incompatible_with": ["legacy-rsa", "legacy-dh"],
    }
    system = StructuralSystem.from_dict(_migration_ir([candidate]))
    system.validate()

    serialized = system.to_dict()
    restored = StructuralSystem.from_dict(serialized)
    assert restored.to_dict() == serialized
    restored_candidate = serialized["nodes"][0]["migration_candidates"][0]
    assert restored_candidate["compliance_satisfies"] is True
    assert restored_candidate["incompatible_with"] == ["legacy-rsa", "legacy-dh"]


@pytest.mark.parametrize(
    "field,value",
    [
        ("migration_cost", -1.0),
        ("migration_cost", float("inf")),
        ("downtime", -1.0),
        ("downtime", float("nan")),
        ("risk_reduction", float("nan")),
        ("risk_reduction", 1.1),
        ("target_algorithm", "   "),
        ("candidate_id", "   "),
    ],
)
def test_invalid_migration_candidate_is_rejected(
    field: str, value: object
) -> None:
    candidate: dict[str, object] = {
        "candidate_id": "candidate-a",
        "target_algorithm": "ML-KEM-768",
        "migration_cost": 1.0,
        "downtime": 0.0,
        "risk_reduction": 0.5,
    }
    candidate[field] = value
    system = StructuralSystem.from_dict(_migration_ir([candidate]))

    with pytest.raises(ValueError):
        system.validate()


def test_duplicate_migration_candidate_ids_are_rejected() -> None:
    candidate = {
        "candidate_id": "duplicate",
        "target_algorithm": "ML-KEM-768",
        "migration_cost": 1.0,
        "downtime": 0.0,
        "risk_reduction": 0.5,
    }
    system = StructuralSystem.from_dict(_migration_ir([candidate, candidate]))

    with pytest.raises(ValueError, match="migration candidate ids must be unique"):
        system.validate()


def test_legacy_migration_candidate_defaults_are_preserved() -> None:
    candidate = {
        "candidate_id": "legacy",
        "target_algorithm": "ML-KEM-768",
        "migration_cost": 1.0,
        "risk_reduction": 0.5,
    }
    system = StructuralSystem.from_dict(_migration_ir([candidate]))
    system.validate()

    serialized = system.to_dict()["nodes"][0]["migration_candidates"][0]
    assert serialized["compliance_satisfies"] is False
    assert serialized["incompatible_with"] == []


def test_threshold_compiler_matches_audited_energy_projection() -> None:
    system = StructuralSystem.from_json_file(
        ROOT / "examples" / "structural_ir" / "threshold_policy_ir.json"
    )
    compiled = compile_threshold_policy_to_qubo(system)
    approvers = [node.node_id for node in system.nodes if node.kind == "actor"]

    assert set(compiled.model.variables) == set(approvers) | {
        "whitelist",
        "time_window",
    }

    # Exhaust all 2^(3+2) assignments against the independently written
    # closed-form projection documented in docs/threshold_policy_semantics.md.
    for mask in range(1 << len(compiled.model.variables)):
        assignment = {
            variable: bool((mask >> index) & 1)
            for index, variable in enumerate(compiled.model.variables)
        }
        approval_count = sum(assignment[actor] for actor in approvers)
        expected = (
            200.0
            + approval_count * (1.0 - 80.0 / 2.0)
            - (80.0 / 2.0) * approval_count * (approval_count - 1) / 2.0
            - 69.0 * assignment["whitelist"]
            - 49.0 * assignment["time_window"]
        )
        assert compiled.model.evaluate(assignment) == expected
