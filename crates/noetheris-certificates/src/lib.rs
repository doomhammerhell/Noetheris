use noetheris_core::{EnergyCertificate, Result, VerificationStatus};

const ENERGY_TOLERANCE: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq)]
pub struct CertificateValidation {
    pub status: VerificationStatus,
    pub reasons: Vec<String>,
}

pub fn validate_certificate(
    certificate: &EnergyCertificate,
    expected_problem_hash: Option<&str>,
) -> Result<CertificateValidation> {
    let mut reasons = Vec::new();
    if let Some(expected) = expected_problem_hash {
        if certificate.problem_hash != expected {
            reasons.push("problem hash mismatch".to_string());
        }
    }
    for constraint in certificate.satisfied_constraints() {
        if !constraint.satisfied {
            reasons.push(format!(
                "satisfied constraint {} is not marked satisfied",
                constraint.name
            ));
        }
    }
    for constraint in certificate.violated_constraints() {
        if constraint.satisfied {
            reasons.push(format!(
                "violated constraint {} is marked satisfied",
                constraint.name
            ));
        }
        reasons.push(format!("constraint {} is violated", constraint.name));
    }

    for term in &certificate.energy_model {
        if !term.weight.is_finite() || !term.value.is_finite() || !term.contribution.is_finite() {
            reasons.push(format!(
                "energy term {} contains a non-finite numeric value",
                term.name
            ));
            continue;
        }
        let expected_contribution = term.weight * term.value;
        if !expected_contribution.is_finite() {
            reasons.push(format!(
                "energy term {} computed contribution is not finite",
                term.name
            ));
        } else if (expected_contribution - term.contribution).abs() > ENERGY_TOLERANCE {
            reasons.push(format!(
                "energy term {} has inconsistent contribution",
                term.name
            ));
        }
    }

    let recomputed = certificate.recomputed_energy();
    if !certificate.total_energy.is_finite() {
        reasons.push("total energy is not finite".to_string());
    }
    if !recomputed.is_finite() {
        reasons.push("recomputed total energy is not finite".to_string());
    } else if certificate.total_energy.is_finite()
        && (recomputed - certificate.total_energy).abs() > ENERGY_TOLERANCE
    {
        reasons.push("total energy does not match energy terms".to_string());
    }

    let mut status = if reasons.is_empty() {
        VerificationStatus::Verified
    } else {
        VerificationStatus::Rejected
    };
    if certificate.verification_status != status {
        reasons.push("declared verification status is inconsistent".to_string());
        status = VerificationStatus::Rejected;
    }
    if status == VerificationStatus::Verified
        && certificate.deterministic_status(ENERGY_TOLERANCE) != VerificationStatus::Verified
    {
        reasons.push("deterministic certificate checks failed".to_string());
        status = VerificationStatus::Rejected;
    }

    Ok(CertificateValidation { status, reasons })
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
