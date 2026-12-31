use noetheris_core::{stable_problem_hash, EnergyCertificate, Result, VerificationStatus};
use serde_json::Value;

const ENERGY_TOLERANCE: f64 = 1e-9;
const JCS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

#[derive(Debug, Clone, PartialEq)]
pub struct CertificateValidation {
    pub status: VerificationStatus,
    pub reasons: Vec<String>,
}

pub fn validate_certificate(
    certificate: &EnergyCertificate,
    expected_problem_hash: Option<&str>,
) -> Result<CertificateValidation> {
    validate_certificate_with_tolerance(certificate, expected_problem_hash, ENERGY_TOLERANCE)
}

pub fn validate_certificate_with_tolerance(
    certificate: &EnergyCertificate,
    expected_problem_hash: Option<&str>,
    tolerance: f64,
) -> Result<CertificateValidation> {
    let mut reasons = Vec::new();
    let tolerance = if !tolerance.is_finite() || tolerance < 0.0 {
        reasons.push("tolerance must be finite and non-negative".to_string());
        0.0
    } else {
        tolerance
    };

    if certificate.certificate_version != "energy-certificate-v1" {
        reasons.push("unsupported certificate_version".to_string());
    }
    if certificate.version.schema != "energy-certificate-v1" {
        reasons.push("unsupported version.schema".to_string());
    }
    if certificate.reproducibility_seed > JCS_MAX_SAFE_INTEGER {
        reasons.push("reproducibility_seed exceeds the JCS safe integer range".to_string());
    }
    if let Some(expected) = expected_problem_hash {
        if certificate.problem_hash != expected {
            reasons.push("problem hash mismatch".to_string());
        }
    }

    if !certificate.total_energy.is_finite() {
        reasons.push("total energy is not finite".to_string());
    }
    if let Some(objective_value) = certificate.objective_value {
        if !objective_value.is_finite() {
            reasons.push("objective value is not finite".to_string());
        }
    }
    if let Some(residual_risk) = certificate.residual_risk {
        if !residual_risk.is_finite() {
            reasons.push("residual risk is not finite".to_string());
        }
    }

    let mut recomputed_terms = Vec::new();
    for term in &certificate.energy_model {
        if !term.weight.is_finite() || !term.value.is_finite() {
            reasons.push(format!(
                "energy term {} contains a non-finite numeric value",
                term.name
            ));
            continue;
        }
        let computed = term.weight * term.value;
        if !computed.is_finite() || !term.contribution.is_finite() {
            reasons.push(format!(
                "energy term {} contains a non-finite contribution",
                term.name
            ));
            continue;
        }
        recomputed_terms.push(computed);
        if (computed - term.contribution).abs() > tolerance {
            reasons.push(format!("energy term {} contribution mismatch", term.name));
        }
    }

    let recomputed = recomputed_terms.iter().sum::<f64>();
    if !recomputed.is_finite() {
        reasons.push("recomputed total energy is not finite".to_string());
    } else if certificate.total_energy.is_finite()
        && (recomputed - certificate.total_energy).abs() > tolerance
    {
        reasons.push("total energy mismatch".to_string());
    }

    for constraint in certificate.satisfied_constraints() {
        if !constraint.satisfied {
            reasons.push(format!(
                "satisfied constraint {} is marked false",
                constraint.name
            ));
        }
    }
    for constraint in certificate.violated_constraints() {
        if constraint.satisfied {
            reasons.push(format!(
                "violated constraint {} is marked true",
                constraint.name
            ));
        }
        reasons.push(format!("constraint {} is violated", constraint.name));
    }

    validate_external_replay_evidence(certificate, &mut reasons, tolerance);

    let mut status = if reasons.is_empty() {
        VerificationStatus::Verified
    } else {
        VerificationStatus::Rejected
    };
    if certificate.verification_status != status {
        reasons.push("declared verification status is inconsistent".to_string());
        status = VerificationStatus::Rejected;
    }
    if certificate.timestamp_strategy != "deterministic-no-wall-clock" {
        reasons.push("timestamp strategy is not deterministic".to_string());
        status = VerificationStatus::Rejected;
    }
    if let Some(objective_value) = certificate.objective_value {
        if objective_value.is_finite()
            && certificate.total_energy.is_finite()
            && (objective_value - certificate.total_energy).abs() > tolerance
        {
            reasons.push("objective value mismatch".to_string());
            status = VerificationStatus::Rejected;
        }
    }

    Ok(CertificateValidation { status, reasons })
}

fn validate_compiled_model_snapshot(
    evidence: &Value,
    certificate: &EnergyCertificate,
    key: &str,
    reasons: &mut Vec<String>,
    tolerance: f64,
) {
    let Some(snapshot) = evidence.get("compiled_model_snapshot") else {
        reasons.push(format!("{key} compiled model snapshot is malformed"));
        return;
    };
    let Some(snapshot_object) = snapshot.as_object() else {
        reasons.push(format!("{key} compiled model snapshot is malformed"));
        return;
    };
    let schema = evidence.get("schema").and_then(Value::as_str);
    let mut snapshot_fields = vec!["problem_hash", "problem_type", "model", "variable_metadata"];
    if schema == Some("noetheris.external_solver_replay.v3") {
        snapshot_fields.extend(["source_problem_snapshot", "compiler_manifest"]);
    }
    if snapshot_object.len() != snapshot_fields.len()
        || snapshot_fields
            .iter()
            .any(|field| !snapshot_object.contains_key(*field))
    {
        reasons.push(format!("{key} compiled model snapshot is malformed"));
        return;
    }
    if schema == Some("noetheris.external_solver_replay.v3") {
        let source_snapshot = snapshot.get("source_problem_snapshot");
        let source_hash = source_snapshot.and_then(|source| stable_problem_hash(source).ok());
        if source_hash.as_deref() != Some(certificate.problem_hash.as_str())
            || !source_snapshot.is_some_and(Value::is_object)
        {
            reasons.push(format!("{key} source problem snapshot hash mismatch"));
            return;
        }
        let manifest = snapshot.get("compiler_manifest").and_then(Value::as_object);
        let manifest_fields = [
            "compiler_id",
            "compiler_version",
            "contract",
            "entrypoint",
            "parameters",
        ];
        let manifest_valid = manifest.is_some_and(|object| {
            object.len() == manifest_fields.len()
                && manifest_fields
                    .iter()
                    .all(|field| object.contains_key(*field))
                && ["compiler_id", "compiler_version", "contract", "entrypoint"]
                    .iter()
                    .all(|field| {
                        object
                            .get(*field)
                            .and_then(Value::as_str)
                            .is_some_and(|v| !v.is_empty())
                    })
                && object.get("parameters").is_some_and(Value::is_object)
        });
        if !manifest_valid {
            reasons.push(format!("{key} compiler manifest is malformed"));
            return;
        }
        if evidence
            .get("source_binding_status")
            .and_then(Value::as_str)
            != Some("hash_verified")
            || evidence
                .get("compilation_correctness_status")
                .and_then(Value::as_str)
                != Some("not_verified")
        {
            reasons.push(format!(
                "{key} source-to-model verification status is malformed"
            ));
            return;
        }
    }
    if snapshot.get("problem_hash").and_then(Value::as_str)
        != Some(certificate.problem_hash.as_str())
        || snapshot.get("problem_hash").and_then(Value::as_str)
            != evidence.get("problem_hash").and_then(Value::as_str)
        || snapshot
            .get("problem_type")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        reasons.push(format!(
            "{key} compiled model snapshot problem binding mismatch"
        ));
        return;
    }
    let expected_hash = evidence.get("compiled_model_hash").and_then(Value::as_str);
    match stable_problem_hash(snapshot) {
        Ok(actual_hash) if Some(actual_hash.as_str()) == expected_hash => {}
        Ok(_) => {
            reasons.push(format!("{key} compiled model snapshot hash mismatch"));
            return;
        }
        Err(_) => {
            reasons.push(format!("{key} compiled model snapshot is not canonical"));
            return;
        }
    }

    let Some(model) = snapshot.get("model").and_then(Value::as_object) else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    let model_fields = ["variables", "linear", "quadratic", "constant"];
    if model.len() != model_fields.len()
        || model_fields.iter().any(|field| !model.contains_key(*field))
    {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    }
    let Some(variables_value) = model.get("variables").and_then(Value::as_array) else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    let Some(variables) = variables_value
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()
    else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    let variable_set: std::collections::BTreeSet<&str> = variables.iter().copied().collect();
    if variables.iter().any(|name| name.is_empty()) || variable_set.len() != variables.len() {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    }
    let Some(linear) = model.get("linear").and_then(Value::as_object) else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    let Some(quadratic) = model.get("quadratic").and_then(Value::as_array) else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    let Some(constant) = model.get("constant").and_then(Value::as_f64) else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    if !constant.is_finite() {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    }
    let Some(metadata) = snapshot.get("variable_metadata").and_then(Value::as_object) else {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    };
    if metadata.len() != variables.len()
        || metadata
            .iter()
            .any(|(name, value)| !variable_set.contains(name.as_str()) || !value.is_string())
    {
        reasons.push(format!("{key} compiled model snapshot model is malformed"));
        return;
    }

    let mut linear_terms: Vec<(&str, f64)> = Vec::with_capacity(linear.len());
    for (name, value) in linear {
        let Some(coefficient) = value.as_f64() else {
            reasons.push(format!("{key} compiled model snapshot model is malformed"));
            return;
        };
        if !variable_set.contains(name.as_str()) || !coefficient.is_finite() {
            reasons.push(format!("{key} compiled model snapshot model is malformed"));
            return;
        }
        linear_terms.push((name.as_str(), coefficient));
    }
    linear_terms.sort_unstable_by(|left, right| left.0.cmp(right.0));

    let mut quadratic_terms = Vec::with_capacity(quadratic.len());
    for term in quadratic {
        let Some(object) = term.as_object() else {
            reasons.push(format!("{key} compiled model snapshot model is malformed"));
            return;
        };
        if object.len() != 3
            || !["left", "right", "coefficient"]
                .iter()
                .all(|field| object.contains_key(*field))
        {
            reasons.push(format!("{key} compiled model snapshot model is malformed"));
            return;
        }
        let (Some(left), Some(right), Some(coefficient)) = (
            term.get("left").and_then(Value::as_str),
            term.get("right").and_then(Value::as_str),
            term.get("coefficient").and_then(Value::as_f64),
        ) else {
            reasons.push(format!("{key} compiled model snapshot model is malformed"));
            return;
        };
        if !variable_set.contains(left) || !variable_set.contains(right) || !coefficient.is_finite()
        {
            reasons.push(format!("{key} compiled model snapshot model is malformed"));
            return;
        }
        quadratic_terms.push((left, right, coefficient));
    }

    let Some(assignment) = evidence.get("assignment").and_then(Value::as_object) else {
        return;
    };
    if assignment.len() != variables.len()
        || assignment
            .iter()
            .any(|(name, value)| !variable_set.contains(name.as_str()) || !value.is_boolean())
    {
        return;
    }
    let selected_binding_complete = certificate.selected_variables.len() == variables.len()
        && certificate
            .selected_variables
            .keys()
            .all(|name| variable_set.contains(name.as_str()));
    let witness_binding_complete = certificate.witness_assignment.len() == variables.len()
        && certificate
            .witness_assignment
            .iter()
            .all(|(name, value)| variable_set.contains(name.as_str()) && value.is_boolean());
    if !selected_binding_complete && !witness_binding_complete {
        reasons.push(format!(
            "{key} certificate witness assignment is incomplete"
        ));
    }
    let selected_mismatch = certificate
        .selected_variables
        .iter()
        .any(|(name, expected)| assignment.get(name).and_then(Value::as_bool) != Some(*expected));
    let witness_mismatch = certificate
        .witness_assignment
        .iter()
        .any(|(name, expected)| {
            expected.as_bool().is_some_and(|expected| {
                assignment.get(name).and_then(Value::as_bool) != Some(expected)
            })
        });
    if selected_mismatch || witness_mismatch {
        reasons.push(format!(
            "{key} assignment does not match certificate witness"
        ));
    }
    let mut independent_energy = constant;
    for (name, coefficient) in linear_terms {
        if assignment.get(name).and_then(Value::as_bool) == Some(true) {
            independent_energy += coefficient;
        }
    }
    for (left, right, coefficient) in quadratic_terms {
        if assignment.get(left).and_then(Value::as_bool) == Some(true)
            && assignment.get(right).and_then(Value::as_bool) == Some(true)
        {
            independent_energy += coefficient;
        }
    }
    if !independent_energy.is_finite() {
        reasons.push(format!(
            "{key} independently recomputed model energy is not finite"
        ));
        return;
    }
    let recorded = evidence.get("recomputed_energy").and_then(Value::as_f64);
    let replay_tolerance = evidence.get("tolerance").and_then(Value::as_f64);
    if let (Some(recorded), Some(replay_tolerance)) = (recorded, replay_tolerance) {
        if recorded.is_finite()
            && replay_tolerance.is_finite()
            && replay_tolerance >= 0.0
            && (independent_energy - recorded).abs() > tolerance.min(replay_tolerance)
        {
            reasons.push(format!("{key} compiled model replay energy mismatch"));
        }
    }
}

fn validate_external_replay_evidence(
    certificate: &EnergyCertificate,
    reasons: &mut Vec<String>,
    tolerance: f64,
) {
    for key in [
        "external_replay",
        "external_replay_artifact",
        "external_sample_replay",
        "external_solver_replay",
    ] {
        let Some(evidence_value) = certificate.energy_breakdown.get(key) else {
            continue;
        };
        let Some(evidence) = evidence_value.as_object() else {
            reasons.push(format!("{key} evidence is malformed"));
            continue;
        };

        if !matches!(
            evidence.get("schema").and_then(Value::as_str),
            Some("noetheris.external_solver_replay.v2" | "noetheris.external_solver_replay.v3")
        ) {
            reasons.push(format!("{key} schema is not recognized"));
        }
        if evidence.get("status").and_then(Value::as_str) != Some("producer_verified") {
            reasons.push(format!("{key} evidence is not producer-verified"));
        }
        if evidence.get("energy_recomputed").and_then(Value::as_bool) != Some(true) {
            reasons.push(format!("{key} energy was not recomputed"));
        }
        if evidence.get("problem_hash").and_then(Value::as_str)
            != Some(certificate.problem_hash.as_str())
            || evidence
                .get("submitted_problem_hash")
                .and_then(Value::as_str)
                != evidence.get("problem_hash").and_then(Value::as_str)
        {
            reasons.push(format!("{key} problem hash mismatch"));
        }

        let compiled_model_hash = evidence.get("compiled_model_hash").and_then(Value::as_str);
        if compiled_model_hash.is_none_or(str::is_empty)
            || evidence
                .get("submitted_compiled_model_hash")
                .and_then(Value::as_str)
                != compiled_model_hash
            || certificate.compiled_model_hash.as_deref() != compiled_model_hash
        {
            reasons.push(format!("{key} compiled model hash mismatch"));
        }
        validate_compiled_model_snapshot(evidence_value, certificate, key, reasons, tolerance);
        if evidence
            .get("candidate_id")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            reasons.push(format!("{key} candidate id is malformed"));
        }
        if evidence
            .get("verification_authority")
            .and_then(Value::as_str)
            != Some("noetheris.local_replay")
        {
            reasons.push(format!("{key} verification authority is not recognized"));
        }
        if evidence
            .get("solver_boundary")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            reasons.push(format!("{key} solver boundary is malformed"));
        }

        match evidence.get("rejection_reasons") {
            Some(Value::Array(items)) => {
                if items.iter().any(|item| !item.is_object()) {
                    reasons.push(format!("{key} rejection reasons are malformed"));
                } else if !items.is_empty() {
                    reasons.push(format!("{key} contains rejection reasons"));
                }
            }
            _ => reasons.push(format!("{key} rejection reasons are malformed")),
        }
        match evidence.get("reasons") {
            Some(Value::Array(items)) if items.iter().all(Value::is_string) => {
                if !items.is_empty() {
                    reasons.push(format!("{key} contains replay reasons"));
                }
            }
            _ => reasons.push(format!("{key} replay reasons are malformed")),
        }

        let mut expected_variables: Option<Vec<&str>> = None;
        let mut provided_variables: Option<Vec<&str>> = None;
        if let Some(assignment_domain) =
            evidence.get("assignment_domain").and_then(Value::as_object)
        {
            if assignment_domain.get("vartype").and_then(Value::as_str) != Some("BINARY") {
                reasons.push(format!("{key} assignment vartype is malformed"));
            }
            for field in [
                "expected_variables",
                "provided_variables",
                "missing_variables",
                "unknown_variables",
                "invalid_value_variables",
            ] {
                match assignment_domain.get(field).and_then(Value::as_array) {
                    Some(items) => {
                        match items.iter().map(Value::as_str).collect::<Option<Vec<_>>>() {
                            Some(values) => {
                                if values
                                    .iter()
                                    .copied()
                                    .collect::<std::collections::BTreeSet<_>>()
                                    .len()
                                    != values.len()
                                {
                                    reasons.push(format!(
                                        "{key} assignment domain {field} is malformed"
                                    ));
                                    continue;
                                }
                                match field {
                                    "expected_variables" => expected_variables = Some(values),
                                    "provided_variables" => provided_variables = Some(values),
                                    "missing_variables" if !values.is_empty() => {
                                        reasons.push(format!(
                                            "{key} assignment domain has missing variables"
                                        ));
                                    }
                                    "unknown_variables" if !values.is_empty() => {
                                        reasons.push(format!(
                                            "{key} assignment domain has unknown variables"
                                        ));
                                    }
                                    "invalid_value_variables" if !values.is_empty() => {
                                        reasons.push(format!(
                                            "{key} assignment domain has invalid values"
                                        ));
                                    }
                                    _ => {}
                                }
                            }
                            None => reasons
                                .push(format!("{key} assignment domain {field} is malformed")),
                        }
                    }
                    None => reasons.push(format!("{key} assignment domain {field} is malformed")),
                }
            }
        } else {
            reasons.push(format!("{key} assignment domain is malformed"));
        }

        if let (Some(expected), Some(provided)) =
            (expected_variables.as_mut(), provided_variables.as_mut())
        {
            expected.sort_unstable();
            provided.sort_unstable();
            if expected != provided {
                reasons.push(format!("{key} assignment domain variable set mismatch"));
            }
        }

        if let Some(assignment) = evidence.get("assignment").and_then(Value::as_object) {
            if assignment.values().any(|value| !value.is_boolean()) {
                reasons.push(format!("{key} assignment values are malformed"));
            }
            if let Some(expected) = expected_variables.as_mut() {
                let mut assignment_keys: Vec<&str> =
                    assignment.keys().map(String::as_str).collect();
                assignment_keys.sort_unstable();
                expected.sort_unstable();
                if assignment_keys.as_slice() != expected.as_slice() {
                    reasons.push(format!(
                        "{key} assignment does not cover the expected variables"
                    ));
                }
            }
        } else {
            reasons.push(format!("{key} assignment is malformed"));
        }

        for metadata_key in ["solver_metadata", "embedding_metadata"] {
            if !evidence.get(metadata_key).is_some_and(Value::is_object) {
                reasons.push(format!("{key} {metadata_key} is malformed"));
            }
        }

        let reported = evidence.get("reported_energy").and_then(Value::as_f64);
        let recomputed = evidence.get("recomputed_energy").and_then(Value::as_f64);
        let energy = evidence.get("energy").and_then(Value::as_f64);
        let energy_difference = evidence.get("energy_difference").and_then(Value::as_f64);
        let replay_tolerance = evidence.get("tolerance").and_then(Value::as_f64);
        let numeric_values = [reported, recomputed, energy, energy_difference];
        let numeric_values_present = numeric_values.iter().all(Option::is_some);
        let numeric_values_finite = numeric_values
            .iter()
            .flatten()
            .all(|value| value.is_finite());
        if !numeric_values_present {
            reasons.push(format!("{key} replay energy is malformed"));
        } else if !numeric_values_finite {
            reasons.push(format!("{key} replay energy is not finite"));
        }

        let replay_tolerance_valid =
            replay_tolerance.is_some_and(|value| value.is_finite() && value >= 0.0);
        if !replay_tolerance_valid {
            reasons.push(format!("{key} replay tolerance is malformed"));
        } else if numeric_values_present && numeric_values_finite {
            let reported = reported.expect("checked numeric value");
            let recomputed = recomputed.expect("checked numeric value");
            let energy = energy.expect("checked numeric value");
            let difference = energy_difference.expect("checked numeric value");
            let replay_tol = replay_tolerance.expect("checked replay tolerance");
            let effective_tolerance = tolerance.min(replay_tol);
            if (reported - recomputed).abs() > effective_tolerance {
                reasons.push(format!("{key} replay energy mismatch"));
            }
            if (energy - recomputed).abs() > effective_tolerance {
                reasons.push(format!("{key} replay energy value mismatch"));
            }
            if (difference - (reported - recomputed)).abs() > effective_tolerance {
                reasons.push(format!("{key} replay energy difference mismatch"));
            }
        }

        let Some(artifact_hash) = evidence.get("artifact_hash").and_then(Value::as_str) else {
            reasons.push(format!("{key} artifact hash is missing"));
            continue;
        };
        let mut canonical_evidence = evidence_value.clone();
        if let Some(object) = canonical_evidence.as_object_mut() {
            object.remove("artifact_hash");
        }
        match stable_problem_hash(&canonical_evidence) {
            Ok(recomputed_hash) if recomputed_hash == artifact_hash => {}
            Ok(_) => reasons.push(format!("{key} artifact hash mismatch")),
            Err(_) => reasons.push(format!(
                "{key} artifact contains unsupported canonical JSON values"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noetheris_core::{CertificateConstraint, EnergyTerm, VersionMetadata};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;

    fn certificate(
        energy_model: Vec<EnergyTerm>,
        total_energy: f64,
        verification_status: VerificationStatus,
    ) -> EnergyCertificate {
        EnergyCertificate {
            certificate_version: "energy-certificate-v1".to_string(),
            repository_version: env!("CARGO_PKG_VERSION").to_string(),
            problem_type: "structural_optimization".to_string(),
            problem_hash: "sha256:abc".to_string(),
            algorithm_name: "unit".to_string(),
            energy_model,
            selected_variables: BTreeMap::new(),
            witness_assignment: BTreeMap::new(),
            satisfied_constraints: vec![CertificateConstraint {
                name: "validity".to_string(),
                satisfied: true,
                detail: "accepted".to_string(),
            }],
            violated_constraints: vec![],
            total_energy,
            objective_value: None,
            energy_breakdown: BTreeMap::new(),
            input_file_hash: None,
            compiled_model_hash: None,
            residual_risk: None,
            proof_obligations: vec![],
            verification_status,
            reproducibility_seed: 1,
            timestamp_strategy: "deterministic-no-wall-clock".to_string(),
            reproducibility_metadata: BTreeMap::new(),
            version: VersionMetadata::default(),
        }
    }

    #[test]
    fn validates_correct_certificate() {
        let certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        let validation = validate_certificate(&certificate, Some("sha256:abc")).unwrap();
        assert_eq!(validation.status, VerificationStatus::Verified);
    }

    #[test]
    fn rejects_constraint_violation() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Rejected,
        );
        certificate
            .violated_constraints
            .push(CertificateConstraint {
                name: "validity".to_string(),
                satisfied: false,
                detail: "rejected".to_string(),
            });
        let validation = validate_certificate(&certificate, Some("sha256:abc")).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
    }

    #[test]
    fn rejects_non_finite_energy_term_values() {
        let certificate = certificate(
            vec![EnergyTerm {
                name: "path".to_string(),
                weight: f64::NAN,
                value: 1.0,
                contribution: f64::NAN,
            }],
            0.0,
            VerificationStatus::Verified,
        );
        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation
            .reasons
            .iter()
            .any(|reason| { reason.contains("contains a non-finite numeric value") }));
    }

    #[test]
    fn rejects_non_finite_computed_contribution_and_total() {
        let certificate = certificate(
            vec![EnergyTerm {
                name: "overflow".to_string(),
                weight: f64::MAX,
                value: 2.0,
                contribution: 0.0,
            }],
            f64::INFINITY,
            VerificationStatus::Verified,
        );
        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation
            .reasons
            .iter()
            .any(|reason| { reason.contains("contains a non-finite contribution") }));
        assert!(validation
            .reasons
            .iter()
            .any(|reason| { reason == "total energy is not finite" }));
    }
    #[test]
    fn recomputes_total_energy_from_term_operands() {
        let certificate = certificate(
            vec![
                EnergyTerm {
                    name: "first".to_string(),
                    weight: 1.0,
                    value: 1.0,
                    contribution: 1.0 + 0.75e-9,
                },
                EnergyTerm {
                    name: "second".to_string(),
                    weight: 1.0,
                    value: 1.0,
                    contribution: 1.0 + 0.75e-9,
                },
            ],
            2.0,
            VerificationStatus::Verified,
        );
        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Verified);
    }

    #[test]
    fn rejects_optional_metric_and_objective_mismatches() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        certificate.objective_value = Some(3.0);
        certificate.residual_risk = Some(f64::INFINITY);

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation
            .reasons
            .contains(&"residual risk is not finite".to_string()));
        assert!(validation
            .reasons
            .contains(&"objective value mismatch".to_string()));
    }

    #[test]
    fn rejects_invalid_tolerance_and_timestamp_strategy() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        certificate.timestamp_strategy = "wall-clock".to_string();

        for tolerance in [f64::NAN, f64::INFINITY, -1.0] {
            let validation =
                validate_certificate_with_tolerance(&certificate, None, tolerance).unwrap();
            assert_eq!(validation.status, VerificationStatus::Rejected);
            assert!(validation
                .reasons
                .contains(&"tolerance must be finite and non-negative".to_string()));
            assert!(validation
                .reasons
                .contains(&"timestamp strategy is not deterministic".to_string()));
        }
    }

    fn add_valid_replay_evidence(certificate: &mut EnergyCertificate) {
        certificate.selected_variables.insert("x".to_string(), true);
        let compiled_model_snapshot = json!({
            "problem_hash": certificate.problem_hash,
            "problem_type": "unit",
            "model": {
                "variables": ["x"],
                "linear": {"x": 2.0},
                "quadratic": [],
                "constant": 0.0
            },
            "variable_metadata": {"x": "unit"}
        });
        let compiled_model_hash = stable_problem_hash(&compiled_model_snapshot).unwrap();
        let mut evidence = json!({
            "schema": "noetheris.external_solver_replay.v2",
            "compiled_model_snapshot": compiled_model_snapshot,
            "candidate_id": "sha256:candidate",
            "status": "producer_verified",
            "problem_hash": certificate.problem_hash,
            "submitted_problem_hash": certificate.problem_hash,
            "compiled_model_hash": compiled_model_hash.clone(),
            "submitted_compiled_model_hash": compiled_model_hash.clone(),
            "assignment_domain": {
                "vartype": "BINARY",
                "expected_variables": ["x"],
                "provided_variables": ["x"],
                "missing_variables": [],
                "unknown_variables": [],
                "invalid_value_variables": []
            },
            "assignment": {"x": true},
            "reported_energy": 2.0,
            "recomputed_energy": 2.0,
            "energy": 2.0,
            "energy_difference": 0.0,
            "energy_recomputed": true,
            "tolerance": 1e-9,
            "rejection_reasons": [],
            "reasons": [],
            "solver_boundary": "external solver output is an untrusted witness until deterministic local replay verifies hashes, domain, and energy",
            "verification_authority": "noetheris.local_replay",
            "solver_metadata": {"solver": "local_reference"},
            "embedding_metadata": {
                "embedding_status": "not_requested",
                "embedding": null
            }
        });
        let artifact_hash = stable_problem_hash(&evidence).unwrap();
        evidence["artifact_hash"] = Value::String(artifact_hash);
        certificate.compiled_model_hash = Some(compiled_model_hash);
        certificate
            .energy_breakdown
            .insert("external_replay_artifact".to_string(), evidence);
    }

    #[test]
    fn v3_source_binding_matches_shared_cross_language_fixture() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/external_solver_replay_v3.json"
        ))
        .unwrap();
        let source = &fixture["problem"];
        let problem_hash = stable_problem_hash(source).unwrap();
        let mut certificate = certificate(
            vec![EnergyTerm::new(
                "qubo_energy",
                1.0,
                fixture["energy"].as_f64().unwrap(),
            )],
            fixture["energy"].as_f64().unwrap(),
            VerificationStatus::Verified,
        );
        certificate.problem_hash = problem_hash.clone();
        let assignment = fixture["assignment"].as_object().unwrap();
        certificate.selected_variables = assignment
            .iter()
            .map(|(name, value)| (name.clone(), value.as_bool().unwrap()))
            .collect();

        let snapshot = json!({
            "problem_hash": problem_hash,
            "problem_type": fixture["problem_type"],
            "model": fixture["model"],
            "variable_metadata": fixture["variable_metadata"],
            "source_problem_snapshot": source,
            "compiler_manifest": fixture["compiler_manifest"]
        });
        let compiled_model_hash = stable_problem_hash(&snapshot).unwrap();
        let mut evidence = json!({
            "schema": "noetheris.external_solver_replay.v3",
            "compiled_model_snapshot": snapshot,
            "source_binding_status": fixture["source_binding_status"],
            "compilation_correctness_status": fixture["compilation_correctness_status"],
            "candidate_id": "sha256:shared-v3-fixture",
            "status": "producer_verified",
            "problem_hash": problem_hash,
            "submitted_problem_hash": problem_hash,
            "compiled_model_hash": compiled_model_hash,
            "submitted_compiled_model_hash": compiled_model_hash,
            "assignment_domain": {
                "vartype": "BINARY",
                "expected_variables": ["x"],
                "provided_variables": ["x"],
                "missing_variables": [],
                "unknown_variables": [],
                "invalid_value_variables": []
            },
            "assignment": fixture["assignment"],
            "reported_energy": fixture["energy"],
            "recomputed_energy": fixture["energy"],
            "energy": fixture["energy"],
            "energy_difference": 0.0,
            "energy_recomputed": true,
            "tolerance": 1e-9,
            "rejection_reasons": [],
            "reasons": [],
            "solver_boundary": "shared fixture",
            "verification_authority": "noetheris.local_replay",
            "solver_metadata": {},
            "embedding_metadata": {}
        });
        evidence["artifact_hash"] = json!(stable_problem_hash(&evidence).unwrap());
        certificate.compiled_model_hash = Some(compiled_model_hash);
        certificate.energy_breakdown.insert(
            "external_replay_artifact".to_string(),
            evidence,
        );

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Verified);
        assert_eq!(
            fixture["compilation_correctness_status"],
            json!("not_verified")
        );
    }

    #[test]
    fn validates_v3_source_binding_without_claiming_compiler_correctness() {
        let source = json!({"kind": "source-problem", "declared_cost": -1.0});
        let problem_hash = stable_problem_hash(&source).unwrap();
        let mut certificate = certificate(
            vec![EnergyTerm::new("qubo_energy", 1.0, -2.0)],
            -2.0,
            VerificationStatus::Verified,
        );
        certificate.problem_hash = problem_hash.clone();
        certificate.selected_variables.insert("x".to_string(), true);

        let snapshot = json!({
            "problem_hash": problem_hash,
            "problem_type": "unit",
            "model": {
                "variables": ["x"],
                "linear": {"x": -2.0},
                "quadratic": [],
                "constant": 0.0
            },
            "variable_metadata": {"x": "unit"},
            "source_problem_snapshot": source,
            "compiler_manifest": {
                "compiler_id": "noetheris.python.structural_qubo",
                "compiler_version": "0.1.0",
                "contract": "noetheris.structural_to_qubo.v1",
                "entrypoint": "compile_unit_fixture",
                "parameters": {"declared_cost": -1.0}
            }
        });
        let compiled_model_hash = stable_problem_hash(&snapshot).unwrap();
        let mut evidence = json!({
            "schema": "noetheris.external_solver_replay.v3",
            "compiled_model_snapshot": snapshot,
            "source_binding_status": "hash_verified",
            "compilation_correctness_status": "not_verified",
            "candidate_id": "sha256:v3-candidate",
            "status": "producer_verified",
            "problem_hash": problem_hash,
            "submitted_problem_hash": problem_hash,
            "compiled_model_hash": compiled_model_hash,
            "submitted_compiled_model_hash": compiled_model_hash,
            "assignment_domain": {
                "vartype": "BINARY",
                "expected_variables": ["x"],
                "provided_variables": ["x"],
                "missing_variables": [],
                "unknown_variables": [],
                "invalid_value_variables": []
            },
            "assignment": {"x": true},
            "reported_energy": -2.0,
            "recomputed_energy": -2.0,
            "energy": -2.0,
            "energy_difference": 0.0,
            "energy_recomputed": true,
            "tolerance": 1e-9,
            "rejection_reasons": [],
            "reasons": [],
            "solver_boundary": "test",
            "verification_authority": "noetheris.local_replay",
            "solver_metadata": {},
            "embedding_metadata": {}
        });
        evidence["artifact_hash"] = json!(stable_problem_hash(&evidence).unwrap());
        certificate.compiled_model_hash = Some(compiled_model_hash);
        certificate
            .energy_breakdown
            .insert("external_replay_artifact".to_string(), evidence.clone());

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Verified);
        assert_eq!(
            evidence["compilation_correctness_status"],
            json!("not_verified")
        );

        let mut forged = certificate;
        let artifact = forged
            .energy_breakdown
            .get_mut("external_replay_artifact")
            .unwrap();
        artifact["compiled_model_snapshot"]["source_problem_snapshot"]["declared_cost"] =
            json!(-999.0);
        let mut canonical = artifact.clone();
        canonical.as_object_mut().unwrap().remove("artifact_hash");
        artifact["artifact_hash"] = json!(stable_problem_hash(&canonical).unwrap());
        let validation = validate_certificate(&forged, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation.reasons.contains(
            &"external_replay_artifact source problem snapshot hash mismatch".to_string()
        ));
    }

    #[test]
    fn validates_external_replay_and_rejects_tampered_artifact_hash() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        add_valid_replay_evidence(&mut certificate);

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Verified);

        let mut tampered = certificate.clone();
        tampered
            .energy_breakdown
            .get_mut("external_replay_artifact")
            .unwrap()["artifact_hash"] = json!("sha256:tampered");
        let validation = validate_certificate(&tampered, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation
            .reasons
            .contains(&"external_replay_artifact artifact hash mismatch".to_string()));
    }

    #[test]
    fn rejects_external_replay_assignment_domain_and_energy_mismatch() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        add_valid_replay_evidence(&mut certificate);
        let evidence = certificate
            .energy_breakdown
            .get_mut("external_replay_artifact")
            .unwrap();
        evidence["assignment_domain"]["missing_variables"] = json!(["x"]);
        evidence["reported_energy"] = json!(3.0);
        let mut canonical_evidence = evidence.clone();
        canonical_evidence
            .as_object_mut()
            .unwrap()
            .remove("artifact_hash");
        evidence["artifact_hash"] = json!(stable_problem_hash(&canonical_evidence).unwrap());

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation.reasons.contains(
            &"external_replay_artifact assignment domain has missing variables".to_string()
        ));
        assert!(validation
            .reasons
            .contains(&"external_replay_artifact replay energy mismatch".to_string()));
    }

    #[test]
    fn rejects_rehashed_assignment_and_energy_forgery() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        certificate.selected_variables.insert("x".to_string(), true);
        add_valid_replay_evidence(&mut certificate);
        let evidence = certificate
            .energy_breakdown
            .get_mut("external_replay_artifact")
            .unwrap();
        evidence["assignment"]["x"] = json!(false);
        evidence["reported_energy"] = json!(0.0);
        evidence["recomputed_energy"] = json!(0.0);
        evidence["energy"] = json!(0.0);
        evidence["energy_difference"] = json!(0.0);
        let mut canonical_evidence = evidence.clone();
        canonical_evidence
            .as_object_mut()
            .unwrap()
            .remove("artifact_hash");
        evidence["artifact_hash"] = json!(stable_problem_hash(&canonical_evidence).unwrap());

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation.reasons.contains(
            &"external_replay_artifact assignment does not match certificate witness".to_string()
        ));
    }

    #[test]
    fn rejects_rehashed_compiled_model_snapshot_tampering() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        add_valid_replay_evidence(&mut certificate);
        let evidence = certificate
            .energy_breakdown
            .get_mut("external_replay_artifact")
            .unwrap();
        evidence["compiled_model_snapshot"]["model"]["linear"]["x"] = json!(3.0);
        let mut canonical_evidence = evidence.clone();
        canonical_evidence
            .as_object_mut()
            .unwrap()
            .remove("artifact_hash");
        evidence["artifact_hash"] = json!(stable_problem_hash(&canonical_evidence).unwrap());

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation.reasons.contains(
            &"external_replay_artifact compiled model snapshot hash mismatch".to_string()
        ));
    }

    #[test]
    fn rejects_rehashed_replay_energy_tampering() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        certificate.selected_variables.insert("x".to_string(), true);
        add_valid_replay_evidence(&mut certificate);
        let evidence = certificate
            .energy_breakdown
            .get_mut("external_replay_artifact")
            .unwrap();
        evidence["reported_energy"] = json!(0.0);
        evidence["recomputed_energy"] = json!(0.0);
        evidence["energy"] = json!(0.0);
        evidence["energy_difference"] = json!(0.0);
        let mut canonical_evidence = evidence.clone();
        canonical_evidence
            .as_object_mut()
            .unwrap()
            .remove("artifact_hash");
        evidence["artifact_hash"] = json!(stable_problem_hash(&canonical_evidence).unwrap());

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation.reasons.contains(
            &"external_replay_artifact compiled model replay energy mismatch".to_string()
        ));
    }

    #[test]
    fn rejects_external_replay_without_certificate_assignment_binding() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        add_valid_replay_evidence(&mut certificate);
        certificate.selected_variables.clear();

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation.reasons.contains(
            &"external_replay_artifact certificate witness assignment is incomplete".to_string()
        ));
    }

    #[test]
    fn rejects_unsupported_certificate_schema_and_seed() {
        let mut certificate = certificate(
            vec![EnergyTerm::new("path", 1.0, 2.0)],
            2.0,
            VerificationStatus::Verified,
        );
        certificate.certificate_version = "energy-certificate-v2".to_string();
        certificate.version.schema = "energy-certificate-v2".to_string();
        certificate.reproducibility_seed = 9_007_199_254_740_992;

        let validation = validate_certificate(&certificate, None).unwrap();
        assert_eq!(validation.status, VerificationStatus::Rejected);
        assert!(validation
            .reasons
            .contains(&"unsupported certificate_version".to_string()));
        assert!(validation
            .reasons
            .contains(&"unsupported version.schema".to_string()));
        assert!(validation
            .reasons
            .contains(&"reproducibility_seed exceeds the JCS safe integer range".to_string()));
    }
    #[derive(serde::Deserialize)]
    struct ValidationVector {
        name: String,
        input: EnergyCertificate,
        expected_status: String,
        expected_reasons: Vec<String>,
    }

    #[test]
    fn matches_shared_certificate_validation_vectors() {
        let fixtures: Vec<ValidationVector> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/certificate_validation_v1.json"
        ))
        .unwrap();

        for fixture in fixtures {
            let expected_status = match fixture.expected_status.as_str() {
                "verified" => VerificationStatus::Verified,
                "rejected" => VerificationStatus::Rejected,
                other => panic!("unknown expected status {other} in {}", fixture.name),
            };
            let validation = validate_certificate(&fixture.input, None).unwrap();
            assert_eq!(
                validation.status, expected_status,
                "validation status mismatch for {}",
                fixture.name
            );
            assert_eq!(
                validation.reasons, fixture.expected_reasons,
                "validation reasons mismatch for {}",
                fixture.name
            );
        }
    }
}
