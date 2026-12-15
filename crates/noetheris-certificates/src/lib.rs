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

    if let Some(expected) = expected_problem_hash {
        if certificate.problem_hash != expected {
            reasons.push("problem hash mismatch".to_string());
        }
    }
    if certificate.certificate_version != "energy-certificate-v1" {
        reasons.push("unsupported certificate_version".to_string());
    }
    if certificate.version.schema != "energy-certificate-v1" {
        reasons.push("unsupported version.schema".to_string());
    }
    if certificate.reproducibility_seed > JCS_MAX_SAFE_INTEGER {
        reasons.push("reproducibility_seed exceeds the JCS safe integer range".to_string());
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
            reasons.push(format!(
                "energy term {} contribution mismatch",
                term.name
            ));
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

fn value_is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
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

        if evidence.get("schema").and_then(Value::as_str)
            != Some("noetheris.external_solver_replay.v1")
        {
            reasons.push(format!("{key} schema is not recognized"));
        }
        if evidence.get("status").and_then(Value::as_str) != Some("verified") {
            reasons.push(format!("{key} evidence is not verified"));
        }
        if evidence.get("energy_recomputed").and_then(Value::as_bool) != Some(true) {
            reasons.push(format!("{key} energy was not recomputed"));
        }
        if evidence.get("problem_hash").and_then(Value::as_str)
            != Some(certificate.problem_hash.as_str())
        {
            reasons.push(format!("{key} problem hash mismatch"));
        }
        if let Some(compiled_model_hash) = certificate.compiled_model_hash.as_deref() {
            if evidence.get("compiled_model_hash").and_then(Value::as_str)
                != Some(compiled_model_hash)
            {
                reasons.push(format!("{key} compiled model hash mismatch"));
            }
        }
        if evidence
            .get("rejection_reasons")
            .is_some_and(value_is_truthy)
        {
            reasons.push(format!("{key} contains rejection reasons"));
        }

        if let Some(assignment_domain) = evidence
            .get("assignment_domain")
            .and_then(Value::as_object)
        {
            for field in [
                "missing_variables",
                "unknown_variables",
                "invalid_value_variables",
            ] {
                if assignment_domain.get(field).is_some_and(value_is_truthy) {
                    let description = match field {
                        "missing_variables" => "missing variables",
                        "unknown_variables" => "unknown variables",
                        _ => "invalid values",
                    };
                    reasons.push(format!("{key} assignment domain has {description}"));
                }
            }
        } else {
            reasons.push(format!("{key} assignment domain is malformed"));
        }

        for metadata_key in ["solver_metadata", "embedding_metadata"] {
            if !evidence.get(metadata_key).is_some_and(Value::is_object) {
                reasons.push(format!("{key} {metadata_key} is malformed"));
            }
        }

        let reported = evidence.get("reported_energy").filter(|value| !value.is_null());
        let recomputed = evidence.get("recomputed_energy").filter(|value| !value.is_null());
        if let (Some(reported), Some(recomputed)) = (reported, recomputed) {
            match (reported.as_f64(), recomputed.as_f64()) {
                (Some(reported), Some(recomputed)) => {
                    if !reported.is_finite() || !recomputed.is_finite() {
                        reasons.push(format!("{key} replay energy is not finite"));
                    } else if (reported - recomputed).abs() > tolerance {
                        reasons.push(format!("{key} replay energy mismatch"));
                    }
                }
                _ => reasons.push(format!("{key} replay energy is malformed")),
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
            .any(|reason| { reason.contains("computed contribution is not finite") }));
        assert!(validation
            .reasons
            .iter()
            .any(|reason| { reason == "total energy is not finite" }));
    }
}
