from __future__ import annotations

from collections.abc import Mapping as RuntimeMapping
from dataclasses import dataclass, field
import json
import math
from typing import Any, Mapping

import rfc8785


def canonical_json(value: Any) -> str:
    """Return RFC 8785 canonical JSON as a Unicode string."""
    return rfc8785.dumps(value).decode("utf-8")


def stable_problem_hash(value: Any) -> str:
    """Hash RFC 8785 canonical UTF-8 bytes with SHA-256."""
    import hashlib

    encoded = rfc8785.dumps(value)
    return "sha256:" + hashlib.sha256(encoded).hexdigest()


@dataclass(frozen=True)
class EnergyTerm:
    name: str
    weight: float
    value: float
    declared_contribution: float | None = None

    @property
    def contribution(self) -> float:
        if self.declared_contribution is not None:
            return self.declared_contribution
        return self.computed_contribution

    @property
    def computed_contribution(self) -> float:
        return self.weight * self.value

    def to_dict(self) -> dict[str, Any]:
        return {
            "name": self.name,
            "weight": self.weight,
            "value": self.value,
            "contribution": self.contribution,
        }


@dataclass(frozen=True)
class CertificateConstraint:
    name: str
    satisfied: bool
    detail: str

    def to_dict(self) -> dict[str, Any]:
        return {"name": self.name, "satisfied": self.satisfied, "detail": self.detail}


def _require_object(value: Any, context: str) -> RuntimeMapping:
    if not isinstance(value, RuntimeMapping):
        raise TypeError(f"{context} must be a JSON object")
    if any(not isinstance(key, str) for key in value):
        raise TypeError(f"{context} object keys must be strings")
    return value


def _reject_unknown_fields(
    value: RuntimeMapping,
    allowed: set[str],
    context: str,
) -> None:
    unknown = set(value) - allowed
    if unknown:
        names = ", ".join(sorted(unknown))
        raise ValueError(f"{context} contains unknown fields: {names}")


def _require_string(value: Any, context: str) -> str:
    if not isinstance(value, str):
        raise TypeError(f"{context} must be a string")
    return value


def _require_number(value: Any, context: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise TypeError(f"{context} must be a JSON number")
    return float(value)


def _require_boolean(value: Any, context: str) -> bool:
    if not isinstance(value, bool):
        raise TypeError(f"{context} must be a boolean")
    return value


def _require_array(value: Any, context: str) -> list[Any] | tuple[Any, ...]:
    if not isinstance(value, (list, tuple)):
        raise TypeError(f"{context} must be a JSON array")
    return value


def _optional_string(value: Any, context: str) -> str | None:
    if value is None:
        return None
    return _require_string(value, context)


def _optional_number(value: Any, context: str) -> float | None:
    if value is None:
        return None
    return _require_number(value, context)


def _parse_energy_term(value: Any) -> EnergyTerm:
    term = _require_object(value, "energy term")
    _reject_unknown_fields(term, {"name", "weight", "value", "contribution"}, "energy term")
    required = {"name", "weight", "value", "contribution"}
    missing = required - set(term)
    if missing:
        raise ValueError(f"energy term is missing fields: {', '.join(sorted(missing))}")
    return EnergyTerm(
        name=_require_string(term["name"], "energy term name"),
        weight=_require_number(term["weight"], "energy term weight"),
        value=_require_number(term["value"], "energy term value"),
        declared_contribution=_require_number(
            term["contribution"], "energy term contribution"
        ),
    )


def _parse_constraint(value: Any) -> CertificateConstraint:
    constraint = _require_object(value, "certificate constraint")
    _reject_unknown_fields(
        constraint, {"name", "satisfied", "detail"}, "certificate constraint"
    )
    required = {"name", "satisfied", "detail"}
    missing = required - set(constraint)
    if missing:
        raise ValueError(
            f"certificate constraint is missing fields: {', '.join(sorted(missing))}"
        )
    return CertificateConstraint(
        name=_require_string(constraint["name"], "constraint name"),
        satisfied=_require_boolean(constraint["satisfied"], "constraint satisfied"),
        detail=_require_string(constraint["detail"], "constraint detail"),
    )


@dataclass(frozen=True)
class ValidationResult:
    status: str
    reasons: tuple[str, ...] = ()


@dataclass(frozen=True)
class EnergyCertificate:
    problem_hash: str
    algorithm_name: str
    energy_model: tuple[EnergyTerm, ...]
    selected_variables: Mapping[str, bool]
    satisfied_constraints: tuple[CertificateConstraint, ...]
    violated_constraints: tuple[CertificateConstraint, ...]
    total_energy: float
    verification_status: str
    reproducibility_seed: int
    certificate_version: str = "energy-certificate-v1"
    repository_version: str = "0.1.0"
    problem_type: str = "structural_optimization"
    witness_assignment: Mapping[str, Any] = field(default_factory=dict)
    objective_value: float | None = None
    energy_breakdown: Mapping[str, Any] = field(default_factory=dict)
    input_file_hash: str | None = None
    compiled_model_hash: str | None = None
    residual_risk: float | None = None
    proof_obligations: tuple[str, ...] = ()
    timestamp_strategy: str = "deterministic-no-wall-clock"
    reproducibility_metadata: Mapping[str, str] = field(default_factory=dict)
    version: Mapping[str, str] = field(
        default_factory=lambda: {
            "project": "noetheris",
            "version": "0.1.0",
            "schema": "energy-certificate-v1",
        }
    )

    def to_dict(self) -> dict[str, Any]:
        return {
            "certificate_version": self.certificate_version,
            "repository_version": self.repository_version,
            "problem_type": self.problem_type,
            "problem_hash": self.problem_hash,
            "algorithm_name": self.algorithm_name,
            "energy_model": [term.to_dict() for term in self.energy_model],
            "selected_variables": dict(sorted(self.selected_variables.items())),
            "witness_assignment": dict(self.witness_assignment),
            "satisfied_constraints": [
                constraint.to_dict() for constraint in self.satisfied_constraints
            ],
            "violated_constraints": [
                constraint.to_dict() for constraint in self.violated_constraints
            ],
            "total_energy": self.total_energy,
            "objective_value": self.objective_value,
            "energy_breakdown": dict(self.energy_breakdown),
            "input_file_hash": self.input_file_hash,
            "compiled_model_hash": self.compiled_model_hash,
            "residual_risk": self.residual_risk,
            "proof_obligations": list(self.proof_obligations),
            "verification_status": self.verification_status,
            "reproducibility_seed": self.reproducibility_seed,
            "timestamp_strategy": self.timestamp_strategy,
            "reproducibility_metadata": dict(self.reproducibility_metadata),
            "version": dict(self.version),
        }

    @classmethod
    def from_dict(cls, value: Mapping[str, Any]) -> "EnergyCertificate":
        data = _require_object(value, "energy certificate")
        allowed_fields = {
            "certificate_version",
            "repository_version",
            "problem_type",
            "problem_hash",
            "algorithm_name",
            "energy_model",
            "selected_variables",
            "witness_assignment",
            "satisfied_constraints",
            "violated_constraints",
            "total_energy",
            "objective_value",
            "energy_breakdown",
            "input_file_hash",
            "compiled_model_hash",
            "residual_risk",
            "proof_obligations",
            "verification_status",
            "reproducibility_seed",
            "timestamp_strategy",
            "reproducibility_metadata",
            "version",
        }
        _reject_unknown_fields(data, allowed_fields, "energy certificate")
        required_fields = {
            "problem_hash",
            "algorithm_name",
            "energy_model",
            "selected_variables",
            "satisfied_constraints",
            "violated_constraints",
            "total_energy",
            "verification_status",
            "reproducibility_seed",
            "version",
        }
        missing = required_fields - set(data)
        if missing:
            raise ValueError(
                f"energy certificate is missing fields: {', '.join(sorted(missing))}"
            )

        selected_variables = _require_object(
            data["selected_variables"], "selected_variables"
        )
        if any(not isinstance(enabled, bool) for enabled in selected_variables.values()):
            raise TypeError("selected_variables values must be booleans")

        witness_assignment = _require_object(
            data.get("witness_assignment", {}), "witness_assignment"
        )
        energy_breakdown = _require_object(
            data.get("energy_breakdown", {}), "energy_breakdown"
        )
        reproducibility_metadata = _require_object(
            data.get("reproducibility_metadata", {}), "reproducibility_metadata"
        )
        if any(not isinstance(item, str) for item in reproducibility_metadata.values()):
            raise TypeError("reproducibility_metadata values must be strings")

        proof_obligations = tuple(
            _require_string(item, "proof obligation")
            for item in _require_array(data.get("proof_obligations", []), "proof_obligations")
        )

        version = _require_object(data["version"], "version metadata")
        _reject_unknown_fields(version, {"project", "version", "schema"}, "version metadata")
        version_required = {"project", "version", "schema"}
        version_missing = version_required - set(version)
        if version_missing:
            raise ValueError(
                f"version metadata is missing fields: {', '.join(sorted(version_missing))}"
            )
        version_data = {
            key: _require_string(version[key], f"version.{key}")
            for key in ("project", "version", "schema")
        }
        if version_data["schema"] != "energy-certificate-v1":
            raise ValueError("unsupported version.schema")

        seed = data["reproducibility_seed"]
        if isinstance(seed, bool) or not isinstance(seed, int):
            raise TypeError("reproducibility_seed must be an integer")
        if seed < 0 or seed > 9007199254740991:
            raise ValueError("reproducibility_seed exceeds the JCS safe integer range")

        verification_status = _require_string(
            data["verification_status"], "verification_status"
        )
        if verification_status not in {"verified", "rejected"}:
            raise ValueError("verification_status must be 'verified' or 'rejected'")

        certificate_version = _require_string(
            data.get("certificate_version", "energy-certificate-v1"),
            "certificate_version",
        )
        if certificate_version != "energy-certificate-v1":
            raise ValueError("unsupported certificate_version")
        timestamp_strategy = _require_string(
            data.get("timestamp_strategy", "deterministic-no-wall-clock"),
            "timestamp_strategy",
        )
        if timestamp_strategy != "deterministic-no-wall-clock":
            raise ValueError("unsupported timestamp_strategy")

        return cls(
            certificate_version=certificate_version,
            repository_version=_require_string(
                data.get("repository_version", "0.1.0"), "repository_version"
            ),
            problem_type=_require_string(
                data.get("problem_type", "structural_optimization"), "problem_type"
            ),
            problem_hash=_require_string(data["problem_hash"], "problem_hash"),
            algorithm_name=_require_string(data["algorithm_name"], "algorithm_name"),
            energy_model=tuple(
                _parse_energy_term(item)
                for item in _require_array(data["energy_model"], "energy_model")
            ),
            selected_variables={
                key: enabled for key, enabled in selected_variables.items()
            },
            witness_assignment=dict(witness_assignment),
            satisfied_constraints=tuple(
                _parse_constraint(item)
                for item in _require_array(
                    data["satisfied_constraints"], "satisfied_constraints"
                )
            ),
            violated_constraints=tuple(
                _parse_constraint(item)
                for item in _require_array(
                    data["violated_constraints"], "violated_constraints"
                )
            ),
            total_energy=_require_number(data["total_energy"], "total_energy"),
            objective_value=_optional_number(
                data.get("objective_value"), "objective_value"
            ),
            energy_breakdown=dict(energy_breakdown),
            input_file_hash=_optional_string(
                data.get("input_file_hash"), "input_file_hash"
            ),
            compiled_model_hash=_optional_string(
                data.get("compiled_model_hash"), "compiled_model_hash"
            ),
            residual_risk=_optional_number(data.get("residual_risk"), "residual_risk"),
            proof_obligations=proof_obligations,
            verification_status=verification_status,
            reproducibility_seed=seed,
            timestamp_strategy=timestamp_strategy,
            reproducibility_metadata=dict(reproducibility_metadata),
            version=version_data,
        )

    def to_json(self) -> str:
        return json.dumps(self.to_dict(), sort_keys=True, indent=2)

    def fingerprint(self) -> str:
        return certificate_fingerprint(self)


def make_certificate(
    *,
    problem: Any,
    algorithm_name: str,
    energy_terms: tuple[EnergyTerm, ...],
    selected_variables: Mapping[str, bool],
    satisfied_constraints: tuple[CertificateConstraint, ...],
    violated_constraints: tuple[CertificateConstraint, ...] = (),
    reproducibility_seed: int,
    problem_type: str = "structural_optimization",
    input_file_hash: str | None = None,
    compiled_model_hash: str | None = None,
    witness_assignment: Mapping[str, Any] | None = None,
    objective_value: float | None = None,
    energy_breakdown: Mapping[str, Any] | None = None,
    residual_risk: float | None = None,
    proof_obligations: tuple[str, ...] = (),
) -> EnergyCertificate:
    total_energy = sum(term.computed_contribution for term in energy_terms)
    status = "verified" if not violated_constraints else "rejected"
    return EnergyCertificate(
        problem_hash=stable_problem_hash(problem),
        problem_type=problem_type,
        algorithm_name=algorithm_name,
        energy_model=energy_terms,
        selected_variables=selected_variables,
        witness_assignment=witness_assignment or {},
        satisfied_constraints=satisfied_constraints,
        violated_constraints=violated_constraints,
        total_energy=total_energy,
        objective_value=objective_value if objective_value is not None else total_energy,
        energy_breakdown=energy_breakdown or {},
        input_file_hash=input_file_hash,
        compiled_model_hash=compiled_model_hash,
        residual_risk=residual_risk,
        proof_obligations=proof_obligations,
        verification_status=status,
        reproducibility_seed=reproducibility_seed,
        reproducibility_metadata={"seed": str(reproducibility_seed)},
    )


def validate_certificate(
    certificate: EnergyCertificate | Mapping[str, Any],
    *,
    expected_problem_hash: str | None = None,
    tolerance: float = 1e-9,
) -> ValidationResult:
    cert = (
        EnergyCertificate.from_dict(certificate)
        if not isinstance(certificate, EnergyCertificate)
        else certificate
    )
    reasons: list[str] = []
    if not math.isfinite(tolerance) or tolerance < 0:
        reasons.append("tolerance must be finite and non-negative")
        tolerance = 0.0
    if cert.certificate_version != "energy-certificate-v1":
        reasons.append("unsupported certificate_version")
    if cert.version.get("schema") != "energy-certificate-v1":
        reasons.append("unsupported version.schema")
    if (
        isinstance(cert.reproducibility_seed, bool)
        or not isinstance(cert.reproducibility_seed, int)
        or cert.reproducibility_seed < 0
        or cert.reproducibility_seed > 9007199254740991
    ):
        reasons.append("reproducibility_seed exceeds the JCS safe integer range")
    if expected_problem_hash is not None and cert.problem_hash != expected_problem_hash:
        reasons.append("problem hash mismatch")

    if not math.isfinite(cert.total_energy):
        reasons.append("total energy is not finite")
    if cert.objective_value is not None and not math.isfinite(cert.objective_value):
        reasons.append("objective value is not finite")
    if cert.residual_risk is not None and not math.isfinite(cert.residual_risk):
        reasons.append("residual risk is not finite")

    recomputed_terms: list[float] = []
    for term in cert.energy_model:
        if not math.isfinite(term.weight) or not math.isfinite(term.value):
            reasons.append(f"energy term {term.name} contains a non-finite numeric value")
            continue
        computed = term.computed_contribution
        if not math.isfinite(computed) or not math.isfinite(term.contribution):
            reasons.append(f"energy term {term.name} contains a non-finite contribution")
            continue
        recomputed_terms.append(computed)
        if abs(computed - term.contribution) > tolerance:
            reasons.append(f"energy term {term.name} contribution mismatch")

    recomputed = sum(recomputed_terms)
    if not math.isfinite(recomputed):
        reasons.append("recomputed total energy is not finite")
    elif math.isfinite(cert.total_energy) and abs(recomputed - cert.total_energy) > tolerance:
        reasons.append("total energy mismatch")
    for constraint in cert.satisfied_constraints:
        if not constraint.satisfied:
            reasons.append(f"satisfied constraint {constraint.name} is marked false")
    for constraint in cert.violated_constraints:
        if constraint.satisfied:
            reasons.append(f"violated constraint {constraint.name} is marked true")
        reasons.append(f"constraint {constraint.name} is violated")
    _validate_external_replay_evidence(cert, reasons, tolerance)
    derived_status = "verified" if not reasons else "rejected"
    if cert.verification_status != derived_status:
        reasons.append("declared verification status is inconsistent")
        derived_status = "rejected"
    if cert.timestamp_strategy != "deterministic-no-wall-clock":
        reasons.append("timestamp strategy is not deterministic")
        derived_status = "rejected"
    if cert.objective_value is not None and abs(cert.objective_value - cert.total_energy) > tolerance:
        reasons.append("objective value mismatch")
        derived_status = "rejected"
    return ValidationResult(status=derived_status, reasons=tuple(reasons))


def certificate_fingerprint(certificate: EnergyCertificate | Mapping[str, Any]) -> str:
    cert = (
        EnergyCertificate.from_dict(certificate)
        if not isinstance(certificate, EnergyCertificate)
        else certificate
    )
    if cert.certificate_version != "energy-certificate-v1":
        raise ValueError("unsupported certificate_version")
    if cert.timestamp_strategy != "deterministic-no-wall-clock":
        raise ValueError("unsupported timestamp_strategy")
    if cert.version.get("schema") != "energy-certificate-v1":
        raise ValueError("unsupported version.schema")
    if (
        isinstance(cert.reproducibility_seed, bool)
        or not isinstance(cert.reproducibility_seed, int)
        or cert.reproducibility_seed < 0
        or cert.reproducibility_seed > 9007199254740991
    ):
        raise ValueError("reproducibility_seed exceeds the JCS safe integer range")
    return stable_problem_hash(cert.to_dict())


def _validate_compiled_model_snapshot(
    evidence: RuntimeMapping[str, Any],
    cert: EnergyCertificate,
    key: str,
    reasons: list[str],
    tolerance: float,
) -> None:
    snapshot = evidence.get("compiled_model_snapshot")
    if not isinstance(snapshot, RuntimeMapping):
        reasons.append(f"{key} compiled model snapshot is malformed")
        return
    schema = evidence.get("schema")
    required_snapshot_fields = {
        "problem_hash", "problem_type", "model", "variable_metadata"
    }
    if schema == "noetheris.external_solver_replay.v3":
        required_snapshot_fields |= {"source_problem_snapshot", "compiler_manifest"}
    if set(snapshot) != required_snapshot_fields:
        reasons.append(f"{key} compiled model snapshot is malformed")
        return
    if schema == "noetheris.external_solver_replay.v3":
        source_snapshot = snapshot.get("source_problem_snapshot")
        manifest = snapshot.get("compiler_manifest")
        try:
            source_snapshot_hash = (
                stable_problem_hash(dict(source_snapshot))
                if isinstance(source_snapshot, RuntimeMapping)
                else None
            )
        except (TypeError, ValueError, OverflowError):
            source_snapshot_hash = None
        if source_snapshot_hash != cert.problem_hash:
            reasons.append(f"{key} source problem snapshot hash mismatch")
            return
        manifest_fields = {
            "compiler_id", "compiler_version", "contract", "entrypoint", "parameters"
        }
        if (
            not isinstance(manifest, RuntimeMapping)
            or set(manifest) != manifest_fields
            or any(
                not isinstance(manifest.get(field), str) or not manifest.get(field)
                for field in ("compiler_id", "compiler_version", "contract", "entrypoint")
            )
            or not isinstance(manifest.get("parameters"), RuntimeMapping)
        ):
            reasons.append(f"{key} compiler manifest is malformed")
            return
        if (
            evidence.get("source_binding_status") != "hash_verified"
            or evidence.get("compilation_correctness_status") != "not_verified"
        ):
            reasons.append(f"{key} source-to-model verification status is malformed")
            return
    if (
        snapshot.get("problem_hash") != cert.problem_hash
        or snapshot.get("problem_hash") != evidence.get("problem_hash")
        or not isinstance(snapshot.get("problem_type"), str)
        or not snapshot.get("problem_type")
    ):
        reasons.append(f"{key} compiled model snapshot problem binding mismatch")
        return
    try:
        snapshot_hash = stable_problem_hash(dict(snapshot))
    except (TypeError, ValueError, OverflowError):
        reasons.append(f"{key} compiled model snapshot is not canonical")
        return
    if snapshot_hash != evidence.get("compiled_model_hash"):
        reasons.append(f"{key} compiled model snapshot hash mismatch")
        return

    model = snapshot.get("model")
    metadata = snapshot.get("variable_metadata")
    if not isinstance(model, RuntimeMapping) or set(model) != {
        "variables", "linear", "quadratic", "constant"
    }:
        reasons.append(f"{key} compiled model snapshot model is malformed")
        return
    variables = model.get("variables")
    linear = model.get("linear")
    quadratic = model.get("quadratic")
    constant = model.get("constant")
    if (
        not isinstance(variables, list)
        or any(not isinstance(name, str) or not name for name in variables)
        or len(set(variables)) != len(variables)
        or not isinstance(linear, RuntimeMapping)
        or not isinstance(quadratic, list)
        or isinstance(constant, bool)
        or not isinstance(constant, (int, float))
        or not math.isfinite(float(constant))
        or not isinstance(metadata, RuntimeMapping)
        or set(metadata) != set(variables)
        or any(not isinstance(value, str) for value in metadata.values())
    ):
        reasons.append(f"{key} compiled model snapshot model is malformed")
        return
    variable_set = set(variables)
    linear_terms: dict[str, float] = {}
    for name, coefficient in linear.items():
        if (
            not isinstance(name, str)
            or name not in variable_set
            or isinstance(coefficient, bool)
            or not isinstance(coefficient, (int, float))
            or not math.isfinite(float(coefficient))
        ):
            reasons.append(f"{key} compiled model snapshot model is malformed")
            return
        linear_terms[name] = float(coefficient)

    quadratic_terms: list[tuple[str, str, float]] = []
    for term in quadratic:
        if not isinstance(term, RuntimeMapping) or set(term) != {
            "left", "right", "coefficient"
        }:
            reasons.append(f"{key} compiled model snapshot model is malformed")
            return
        left, right, coefficient = (
            term.get("left"), term.get("right"), term.get("coefficient")
        )
        if (
            not isinstance(left, str)
            or left not in variable_set
            or not isinstance(right, str)
            or right not in variable_set
            or isinstance(coefficient, bool)
            or not isinstance(coefficient, (int, float))
            or not math.isfinite(float(coefficient))
        ):
            reasons.append(f"{key} compiled model snapshot model is malformed")
            return
        quadratic_terms.append((left, right, float(coefficient)))

    assignment = evidence.get("assignment")
    if not isinstance(assignment, RuntimeMapping) or set(assignment) != variable_set:
        return
    if any(not isinstance(value, bool) for value in assignment.values()):
        return
    selected_binding_complete = (
        set(cert.selected_variables) == variable_set
        and all(isinstance(value, bool) for value in cert.selected_variables.values())
    )
    witness_binding_complete = (
        isinstance(cert.witness_assignment, RuntimeMapping)
        and set(cert.witness_assignment) == variable_set
        and all(isinstance(value, bool) for value in cert.witness_assignment.values())
    )
    if not selected_binding_complete and not witness_binding_complete:
        reasons.append(f"{key} certificate witness assignment is incomplete")
    certificate_bindings = (cert.selected_variables, cert.witness_assignment)
    for binding in certificate_bindings:
        if any(
            isinstance(expected, bool)
            and (name not in assignment or assignment[name] is not expected)
            for name, expected in binding.items()
        ):
            reasons.append(f"{key} assignment does not match certificate witness")
            break

    independent_energy = float(constant)
    for name in sorted(linear_terms):
        if assignment[name]:
            independent_energy += linear_terms[name]
    for left, right, coefficient in quadratic_terms:
        if assignment[left] and assignment[right]:
            independent_energy += coefficient
    if not math.isfinite(independent_energy):
        reasons.append(f"{key} independently recomputed model energy is not finite")
        return

    recorded = evidence.get("recomputed_energy")
    replay_tolerance = evidence.get("tolerance")
    if (
        isinstance(recorded, bool)
        or not isinstance(recorded, (int, float))
        or not math.isfinite(float(recorded))
        or isinstance(replay_tolerance, bool)
        or not isinstance(replay_tolerance, (int, float))
        or not math.isfinite(float(replay_tolerance))
        or float(replay_tolerance) < 0
    ):
        return
    if abs(independent_energy - float(recorded)) > min(tolerance, float(replay_tolerance)):
        reasons.append(f"{key} compiled model replay energy mismatch")


def _validate_external_replay_evidence(
    cert: EnergyCertificate,
    reasons: list[str],
    tolerance: float,
) -> None:
    for key in (
        "external_replay",
        "external_replay_artifact",
        "external_sample_replay",
        "external_solver_replay",
    ):
        if key not in cert.energy_breakdown:
            continue
        evidence = cert.energy_breakdown[key]
        if not isinstance(evidence, RuntimeMapping):
            reasons.append(f"{key} evidence is malformed")
            continue
        if evidence.get("schema") not in {
            "noetheris.external_solver_replay.v2",
            "noetheris.external_solver_replay.v3",
        }:
            reasons.append(f"{key} schema is not recognized")
        if evidence.get("status") != "producer_verified":
            reasons.append(f"{key} evidence is not producer-verified")
        if evidence.get("energy_recomputed") is not True:
            reasons.append(f"{key} energy was not recomputed")
        if evidence.get("problem_hash") != cert.problem_hash:
            reasons.append(f"{key} problem hash mismatch")
        if evidence.get("submitted_problem_hash") != evidence.get("problem_hash"):
            reasons.append(f"{key} problem hash mismatch")

        compiled_model_hash = evidence.get("compiled_model_hash")
        if (
            not isinstance(compiled_model_hash, str)
            or not compiled_model_hash
            or evidence.get("submitted_compiled_model_hash") != compiled_model_hash
            or cert.compiled_model_hash != compiled_model_hash
        ):
            reasons.append(f"{key} compiled model hash mismatch")

        _validate_compiled_model_snapshot(evidence, cert, key, reasons, tolerance)

        candidate_id = evidence.get("candidate_id")
        if not isinstance(candidate_id, str) or not candidate_id:
            reasons.append(f"{key} candidate id is malformed")
        if evidence.get("verification_authority") != "noetheris.local_replay":
            reasons.append(f"{key} verification authority is not recognized")
        solver_boundary = evidence.get("solver_boundary")
        if not isinstance(solver_boundary, str) or not solver_boundary:
            reasons.append(f"{key} solver boundary is malformed")

        rejection_reasons = evidence.get("rejection_reasons")
        if not isinstance(rejection_reasons, list) or any(
            not isinstance(item, RuntimeMapping) for item in rejection_reasons
        ):
            reasons.append(f"{key} rejection reasons are malformed")
        elif rejection_reasons:
            reasons.append(f"{key} contains rejection reasons")
        replay_reasons = evidence.get("reasons")
        if not isinstance(replay_reasons, list) or any(
            not isinstance(item, str) for item in replay_reasons
        ):
            reasons.append(f"{key} replay reasons are malformed")
        elif replay_reasons:
            reasons.append(f"{key} contains replay reasons")

        assignment_domain = evidence.get("assignment_domain")
        expected_variables: list[str] | None = None
        if not isinstance(assignment_domain, RuntimeMapping):
            reasons.append(f"{key} assignment domain is malformed")
        else:
            if assignment_domain.get("vartype") != "BINARY":
                reasons.append(f"{key} assignment vartype is malformed")
            domain_fields = (
                "expected_variables",
                "provided_variables",
                "missing_variables",
                "unknown_variables",
                "invalid_value_variables",
            )
            parsed_fields: dict[str, list[str]] = {}
            for field in domain_fields:
                values = assignment_domain.get(field)
                if (
                    not isinstance(values, list)
                    or any(not isinstance(item, str) for item in values)
                    or len(set(values)) != len(values)
                ):
                    reasons.append(f"{key} assignment domain {field} is malformed")
                else:
                    parsed_fields[field] = values
            expected_variables = parsed_fields.get("expected_variables")
            provided_variables = parsed_fields.get("provided_variables")
            if (
                expected_variables is not None
                and provided_variables is not None
                and sorted(expected_variables) != sorted(provided_variables)
            ):
                reasons.append(f"{key} assignment domain variable set mismatch")
            for field, description in (
                ("missing_variables", "missing variables"),
                ("unknown_variables", "unknown variables"),
                ("invalid_value_variables", "invalid values"),
            ):
                values = parsed_fields.get(field)
                if values:
                    reasons.append(f"{key} assignment domain has {description}")

        assignment = evidence.get("assignment")
        if not isinstance(assignment, RuntimeMapping):
            reasons.append(f"{key} assignment is malformed")
        elif any(not isinstance(variable, str) for variable in assignment):
            # Direct in-memory callers can bypass JSON parsing, so enforce the
            # same string-key invariant that serialized JSON objects provide.
            reasons.append(f"{key} assignment is malformed")
        else:
            if any(not isinstance(value, bool) for value in assignment.values()):
                reasons.append(f"{key} assignment values are malformed")
            if (
                expected_variables is not None
                and sorted(assignment.keys()) != sorted(expected_variables)
            ):
                reasons.append(f"{key} assignment does not cover the expected variables")

        for metadata_key in ("solver_metadata", "embedding_metadata"):
            if not isinstance(evidence.get(metadata_key), RuntimeMapping):
                reasons.append(f"{key} {metadata_key} is malformed")

        reported = evidence.get("reported_energy")
        recomputed = evidence.get("recomputed_energy")
        energy = evidence.get("energy")
        energy_difference = evidence.get("energy_difference")
        replay_tolerance = evidence.get("tolerance")
        numeric_values = (reported, recomputed, energy, energy_difference)
        numeric_values_valid = all(
            not isinstance(value, bool) and isinstance(value, (int, float))
            for value in numeric_values
        )

        def finite_float(value: Any) -> float | None:
            try:
                converted = float(value)
            except (OverflowError, TypeError, ValueError):
                return None
            return converted if math.isfinite(converted) else None

        numeric_float_values = (
            tuple(finite_float(value) for value in numeric_values)
            if numeric_values_valid
            else ()
        )
        if not numeric_values_valid:
            reasons.append(f"{key} replay energy is malformed")
        elif any(value is None for value in numeric_float_values):
            reasons.append(f"{key} replay energy is not finite")

        replay_tolerance_is_number = not isinstance(replay_tolerance, bool) and isinstance(
            replay_tolerance, (int, float)
        )
        replay_tolerance_value = (
            finite_float(replay_tolerance) if replay_tolerance_is_number else None
        )
        if replay_tolerance_value is None or replay_tolerance_value < 0:
            reasons.append(f"{key} replay tolerance is malformed")
        elif numeric_values_valid and all(
            value is not None for value in numeric_float_values
        ):
            reported_value, recomputed_value, energy_value, difference_value = (
                numeric_float_values
            )
            effective_tolerance = min(tolerance, replay_tolerance_value)
            if abs(reported_value - recomputed_value) > effective_tolerance:
                reasons.append(f"{key} replay energy mismatch")
            if abs(energy_value - recomputed_value) > effective_tolerance:
                reasons.append(f"{key} replay energy value mismatch")
            if (
                abs(difference_value - (reported_value - recomputed_value))
                > effective_tolerance
            ):
                reasons.append(f"{key} replay energy difference mismatch")

        artifact_hash = evidence.get("artifact_hash")
        if not isinstance(artifact_hash, str):
            reasons.append(f"{key} artifact hash is missing")
            continue
        canonical = dict(evidence)
        canonical.pop("artifact_hash", None)
        try:
            recomputed_artifact_hash = stable_problem_hash(canonical)
        except (TypeError, ValueError, OverflowError):
            reasons.append(f"{key} artifact contains unsupported canonical JSON values")
            continue
        if recomputed_artifact_hash != artifact_hash:
            reasons.append(f"{key} artifact hash mismatch")
