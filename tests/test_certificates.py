from __future__ import annotations

import json
from dataclasses import replace

import pytest
from pathlib import Path

from noetheris.certificates import (
    CertificateConstraint,
    EnergyCertificate,
    EnergyTerm,
    certificate_fingerprint,
    make_certificate,
    stable_problem_hash,
    validate_certificate,
)
from noetheris.qubo import (
    CompiledProblem,
    QuboModel,
    external_solver_replay_artifact,
)

ROOT = Path(__file__).resolve().parents[1]


def _compiled_hash(problem_hash: str, model: QuboModel, metadata: dict[str, str]) -> str:
    return stable_problem_hash({
        "problem_hash": problem_hash,
        "problem_type": "unit",
        "model": model.to_dict(),
        "variable_metadata": metadata,
    })


def _source_bound_compiled_problem() -> tuple[dict[str, object], CompiledProblem]:
    source = {"kind": "source-problem", "declared_cost": -1.0}
    model = QuboModel(variables=["x"], linear={"x": -2.0})
    metadata = {"x": "unit"}
    manifest = {
        "compiler_id": "noetheris.python.structural_qubo",
        "compiler_version": "0.1.0",
        "contract": "noetheris.structural_to_qubo.v1",
        "entrypoint": "compile_unit_fixture",
        "parameters": {"declared_cost": -1.0},
    }
    problem_hash = stable_problem_hash(source)
    snapshot = {
        "problem_hash": problem_hash,
        "problem_type": "unit",
        "model": model.to_dict(),
        "variable_metadata": metadata,
        "source_problem_snapshot": source,
        "compiler_manifest": manifest,
    }
    return source, CompiledProblem(
        problem_type="unit",
        problem_hash=problem_hash,
        compiled_model_hash=stable_problem_hash(snapshot),
        model=model,
        variable_metadata=metadata,
        source_problem_snapshot=source,
        compiler_manifest=manifest,
    )


def test_v3_replay_uses_shared_cross_language_source_fixture() -> None:
    fixture = json.loads(
        (ROOT / "tests" / "fixtures" / "external_solver_replay_v3.json").read_text(
            encoding="utf-8"
        )
    )
    source = fixture["problem"]
    model = QuboModel(
        variables=fixture["model"]["variables"],
        linear=fixture["model"]["linear"],
        quadratic=[],
        constant=fixture["model"]["constant"],
    )
    metadata = fixture["variable_metadata"]
    problem_hash = stable_problem_hash(source)
    snapshot = {
        "problem_hash": problem_hash,
        "problem_type": fixture["problem_type"],
        "model": model.to_dict(),
        "variable_metadata": metadata,
        "source_problem_snapshot": source,
        "compiler_manifest": fixture["compiler_manifest"],
    }
    compiled = CompiledProblem(
        problem_type=fixture["problem_type"],
        problem_hash=problem_hash,
        compiled_model_hash=stable_problem_hash(snapshot),
        model=model,
        variable_metadata=metadata,
        source_problem_snapshot=source,
        compiler_manifest=fixture["compiler_manifest"],
    )
    replay = external_solver_replay_artifact(
        compiled, fixture["assignment"], reported_energy=fixture["energy"]
    )
    certificate = make_certificate(
        problem=source,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, fixture["energy"]),),
        selected_variables=fixture["assignment"],
        satisfied_constraints=(CertificateConstraint("replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == fixture["expected_certificate_status"]
    assert replay["source_binding_status"] == fixture["source_binding_status"]
    assert replay["compilation_correctness_status"] == (
        fixture["compilation_correctness_status"]
    )


def test_v3_replay_binds_source_hash_but_does_not_claim_compiler_correctness() -> None:
    source, compiled = _source_bound_compiled_problem()
    replay = external_solver_replay_artifact(
        compiled, {"x": True}, reported_energy=-2.0
    )
    certificate = make_certificate(
        problem=source,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "verified"
    assert replay["schema"] == "noetheris.external_solver_replay.v3"
    assert replay["source_binding_status"] == "hash_verified"
    assert replay["compilation_correctness_status"] == "not_verified"


def test_v3_replay_rejects_source_snapshot_substitution_after_rehash() -> None:
    source, compiled = _source_bound_compiled_problem()
    replay = external_solver_replay_artifact(
        compiled, {"x": True}, reported_energy=-2.0
    )
    snapshot = dict(replay["compiled_model_snapshot"])
    forged_source = dict(snapshot["source_problem_snapshot"])
    forged_source["declared_cost"] = -999.0
    snapshot["source_problem_snapshot"] = forged_source
    new_compiled_hash = stable_problem_hash(snapshot)
    replay["compiled_model_snapshot"] = snapshot
    replay["compiled_model_hash"] = new_compiled_hash
    replay["submitted_compiled_model_hash"] = new_compiled_hash
    replay.pop("artifact_hash")
    replay["artifact_hash"] = stable_problem_hash(replay)
    certificate = make_certificate(
        problem=source,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=new_compiled_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact source problem snapshot hash mismatch" in validation.reasons


def test_correct_certificate_validation() -> None:
    certificate = make_certificate(
        problem={"kind": "unit"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("lambda_path * C_path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(
            CertificateConstraint("validity", True, "accepted"),
        ),
        reproducibility_seed=1,
    )
    assert validate_certificate(certificate).status == "verified"


def test_incorrect_certificate_rejection() -> None:
    certificate = make_certificate(
        problem={"kind": "unit"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("lambda_path * C_path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(
            CertificateConstraint("validity", True, "accepted"),
        ),
        reproducibility_seed=1,
    ).to_dict()
    certificate["total_energy"] = 3.0
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "total energy mismatch" in validation.reasons


def test_incorrect_energy_term_contribution_rejection() -> None:
    certificate = make_certificate(
        problem={"kind": "unit"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("lambda_path * C_path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(
            CertificateConstraint("validity", True, "accepted"),
        ),
        reproducibility_seed=1,
    ).to_dict()
    certificate["energy_model"][0]["contribution"] = 3.0
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "energy term lambda_path * C_path contribution mismatch" in validation.reasons


def test_committed_certificate_artifact_validates() -> None:
    with (ROOT / "examples" / "example_energy_certificate.json").open(
        "r", encoding="utf-8"
    ) as handle:
        certificate = json.load(handle)
    assert certificate["certificate_version"] == "energy-certificate-v1"
    assert certificate["repository_version"] == "0.1.0"
    assert certificate["timestamp_strategy"] == "deterministic-no-wall-clock"
    assert certificate["witness_assignment"]["selected_variable"].startswith("path_")
    assert certificate["witness_assignment"]["path"]
    assert certificate["objective_value"] == certificate["total_energy"]
    assert "recompute_problem_hash" in certificate["proof_obligations"]
    assert validate_certificate(certificate).status == "verified"
    assert certificate_fingerprint(certificate).startswith("sha256:")


def test_certificate_fingerprint_changes_on_mutation() -> None:
    certificate = make_certificate(
        problem={"kind": "unit"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("lambda_path * C_path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(
            CertificateConstraint("validity", True, "accepted"),
        ),
        reproducibility_seed=1,
    ).to_dict()
    original = certificate_fingerprint(certificate)
    certificate["selected_variables"]["x"] = False
    assert certificate_fingerprint(certificate) != original


def test_certificate_external_replay_evidence_fails_closed() -> None:
    problem = {"kind": "unit-external-replay"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash=_compiled_hash(stable_problem_hash(problem), QuboModel(variables=["x"], linear={"x": -1.0}), {"x": "unit"}),
        model=QuboModel(variables=["x"], linear={"x": -1.0}),
        variable_metadata={"x": "unit"},
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
        solver_metadata={"solver": "local_reference"},
    )
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(
            CertificateConstraint("external_replay", True, "accepted"),
        ),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    assert validate_certificate(certificate).status == "verified"

    rejected_replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=0.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    rejected_certificate = certificate.to_dict()
    rejected_certificate["energy_breakdown"]["external_replay_artifact"] = rejected_replay
    validation = validate_certificate(rejected_certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact evidence is not producer-verified" in validation.reasons

    tampered_certificate = certificate.to_dict()
    tampered_certificate["energy_breakdown"]["external_replay_artifact"][
        "artifact_hash"
    ] = "sha256:tampered"
    validation = validate_certificate(tampered_certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact artifact hash mismatch" in validation.reasons


def test_certificate_rejects_external_replay_without_witness_binding() -> None:
    problem = {"kind": "unbound-replay-witness"}
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    metadata = {"x": "unit"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash=_compiled_hash(stable_problem_hash(problem), model, metadata),
        model=model,
        variable_metadata=metadata,
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={},
        witness_assignment={},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact certificate witness assignment is incomplete" in validation.reasons


def test_certificate_rejects_rehashed_assignment_and_energy_forgery() -> None:
    problem = {"kind": "forged-replay-assignment"}
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    metadata = {"x": "unit"}
    model_hash = _compiled_hash(stable_problem_hash(problem), model, metadata)
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash=model_hash,
        model=model,
        variable_metadata=metadata,
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay["assignment"]["x"] = False
    replay["reported_energy"] = 0.0
    replay["recomputed_energy"] = 0.0
    replay["energy"] = 0.0
    replay["energy_difference"] = 0.0
    replay.pop("artifact_hash")
    replay["artifact_hash"] = stable_problem_hash(replay)
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        witness_assignment={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact assignment does not match certificate witness" in validation.reasons


def test_certificate_rejects_rehashed_compiled_model_snapshot_tampering() -> None:
    problem = {"kind": "forged-replay-model"}
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    metadata = {"x": "unit"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash=_compiled_hash(stable_problem_hash(problem), model, metadata),
        model=model,
        variable_metadata=metadata,
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay["compiled_model_snapshot"]["model"]["linear"]["x"] = -2.0
    replay.pop("artifact_hash")
    replay["artifact_hash"] = stable_problem_hash(replay)
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        witness_assignment={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact compiled model snapshot hash mismatch" in validation.reasons


def test_certificate_rejects_rehashed_replay_energy_tampering() -> None:
    problem = {"kind": "forged-replay-energy"}
    model = QuboModel(variables=["x"], linear={"x": -1.0})
    metadata = {"x": "unit"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash=_compiled_hash(stable_problem_hash(problem), model, metadata),
        model=model,
        variable_metadata=metadata,
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay["reported_energy"] = 0.0
    replay["recomputed_energy"] = 0.0
    replay["energy"] = 0.0
    replay["energy_difference"] = 0.0
    replay.pop("artifact_hash")
    replay["artifact_hash"] = stable_problem_hash(replay)
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        witness_assignment={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact compiled model replay energy mismatch" in validation.reasons


def test_certificate_rejects_non_finite_energy_term_values() -> None:
    certificate = make_certificate(
        problem={"kind": "non-finite-term"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("invalid", float("nan"), 1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("validity", True, "accepted"),),
        reproducibility_seed=1,
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert any("contains a non-finite numeric value" in reason for reason in validation.reasons)
    assert "total energy is not finite" in validation.reasons


def test_certificate_rejects_non_finite_totals_and_optional_metrics() -> None:
    certificate = make_certificate(
        problem={"kind": "non-finite-metrics"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("validity", True, "accepted"),),
        reproducibility_seed=1,
    ).to_dict()
    certificate["objective_value"] = float("nan")
    certificate["residual_risk"] = float("inf")
    certificate["total_energy"] = float("-inf")
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "objective value is not finite" in validation.reasons
    assert "residual risk is not finite" in validation.reasons
    assert "total energy is not finite" in validation.reasons


@pytest.mark.parametrize("tolerance", [float("nan"), float("inf"), -1.0])
def test_certificate_rejects_non_finite_or_negative_tolerance(tolerance: float) -> None:
    certificate = make_certificate(
        problem={"kind": "invalid-tolerance"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("validity", True, "accepted"),),
        reproducibility_seed=1,
    )
    validation = validate_certificate(certificate, tolerance=tolerance)
    assert validation.status == "rejected"
    assert "tolerance must be finite and non-negative" in validation.reasons


def test_certificate_rejects_non_finite_external_replay_energy() -> None:
    problem = {"kind": "non-finite-external-replay"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash="sha256:compiled",
        model=QuboModel(variables=["x"], linear={"x": -1.0}),
        variable_metadata={"x": "unit"},
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay["reported_energy"] = float("nan")
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact replay energy is not finite" in validation.reasons

@pytest.mark.parametrize(
    ("field", "value", "expected_reason"),
    [
        (
            "reported_energy",
            10**400,
            "external_replay_artifact replay energy is not finite",
        ),
        (
            "tolerance",
            10**400,
            "external_replay_artifact replay tolerance is malformed",
        ),
        (
            "tolerance",
            "1e-9",
            "external_replay_artifact replay tolerance is malformed",
        ),
    ],
)
def test_external_replay_rejects_unrepresentable_integers_without_raising(
    field: str, value: object, expected_reason: str
) -> None:
    problem = {"kind": "external-replay-unrepresentable-integer"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash="sha256:compiled",
        model=QuboModel(variables=["x"], linear={"x": -1.0}),
        variable_metadata={"x": "unit"},
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay[field] = value
    replay["artifact_hash"] = None
    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )

    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert expected_reason in validation.reasons


def test_certificate_validation_rejects_schema_markers_and_unsafe_seed() -> None:
    certificate = make_certificate(
        problem={"kind": "schema-validation"},
        algorithm_name="unit",
        energy_terms=(EnergyTerm("path", 1.0, 2.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("validity", True, "accepted"),),
        reproducibility_seed=1,
    )

    invalid_version = replace(certificate, certificate_version="energy-certificate-v2")
    assert "unsupported certificate_version" in validate_certificate(invalid_version).reasons

    invalid_schema = replace(
        certificate,
        version={**certificate.version, "schema": "energy-certificate-v2"},
    )
    assert "unsupported version.schema" in validate_certificate(invalid_schema).reasons

    unsafe_seed = replace(certificate, reproducibility_seed=9007199254740992)
    assert (
        "reproducibility_seed exceeds the JCS safe integer range"
        in validate_certificate(unsafe_seed).reasons
    )


def test_certificate_total_energy_recomputes_from_term_operands() -> None:
    certificate = make_certificate(
        problem={"kind": "operand-recomputation"},
        algorithm_name="unit",
        energy_terms=(
            EnergyTerm("first", 1.0, 1.0, declared_contribution=1.0 + 0.75e-9),
            EnergyTerm("second", 1.0, 1.0, declared_contribution=1.0 + 0.75e-9),
        ),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("validity", True, "accepted"),),
        reproducibility_seed=1,
    )
    assert validate_certificate(certificate).status == "verified"


def test_certificate_replay_validation_rejects_assignment_and_energy_mismatches() -> None:
    problem = {"kind": "external-replay-domain"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash="sha256:compiled",
        model=QuboModel(variables=["x"], linear={"x": -1.0}),
        variable_metadata={"x": "unit"},
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
        solver_metadata={"solver": "local_reference"},
    )
    replay["assignment_domain"]["missing_variables"] = ["x"]
    replay["reported_energy"] = 0.0
    replay["recomputed_energy"] = -1.0
    replay.pop("artifact_hash")
    replay["artifact_hash"] = stable_problem_hash(replay)

    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact assignment domain has missing variables" in validation.reasons
    assert "external_replay_artifact replay energy mismatch" in validation.reasons


def test_certificate_replay_energy_rejects_boolean_values() -> None:
    problem = {"kind": "external-replay-bool-energy"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash="sha256:compiled",
        model=QuboModel(variables=["x"], linear={"x": -1.0}),
        variable_metadata={"x": "unit"},
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay["reported_energy"] = True
    replay.pop("artifact_hash")
    replay["artifact_hash"] = stable_problem_hash(replay)

    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )
    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact replay energy is malformed" in validation.reasons

def test_rust_and_python_certificate_validation_share_golden_vectors() -> None:
    fixtures = json.loads(
        (ROOT / "tests" / "fixtures" / "certificate_validation_v1.json").read_text(
            encoding="utf-8"
        )
    )
    for fixture in fixtures:
        certificate = EnergyCertificate.from_dict(fixture["input"])
        validation = validate_certificate(certificate)
        assert validation.status == fixture["expected_status"], fixture["name"]
        assert list(validation.reasons) == fixture["expected_reasons"], fixture["name"]



def test_external_replay_rejects_non_string_assignment_keys_without_raising() -> None:
    problem = {"kind": "external-replay-non-string-assignment-key"}
    compiled = CompiledProblem(
        problem_type="unit",
        problem_hash=stable_problem_hash(problem),
        compiled_model_hash="sha256:compiled",
        model=QuboModel(variables=["x"], linear={"x": -1.0}),
        variable_metadata={"x": "unit"},
    )
    replay = external_solver_replay_artifact(
        compiled,
        {"x": True},
        reported_energy=-1.0,
        problem_hash=compiled.problem_hash,
        compiled_model_hash=compiled.compiled_model_hash,
    )
    replay["assignment"] = {1: True, "x": True}

    certificate = make_certificate(
        problem=problem,
        algorithm_name="unit",
        energy_terms=(EnergyTerm("qubo_energy", 1.0, -1.0),),
        selected_variables={"x": True},
        satisfied_constraints=(CertificateConstraint("external_replay", True, "accepted"),),
        reproducibility_seed=1,
        compiled_model_hash=compiled.compiled_model_hash,
        energy_breakdown={"external_replay_artifact": replay},
    )

    validation = validate_certificate(certificate)
    assert validation.status == "rejected"
    assert "external_replay_artifact assignment is malformed" in validation.reasons
