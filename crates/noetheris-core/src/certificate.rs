use crate::{stable_problem_hash, NoetherisError, Result};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const JCS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

fn default_certificate_version() -> String {
    "energy-certificate-v1".to_string()
}

fn default_repository_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn default_problem_type() -> String {
    "structural_optimization".to_string()
}

fn default_timestamp_strategy() -> String {
    "deterministic-no-wall-clock".to_string()
}

fn deserialize_safe_u64<'de, D>(deserializer: D) -> std::result::Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let value = u64::deserialize(deserializer)?;
    if value > JCS_MAX_SAFE_INTEGER {
        return Err(serde::de::Error::custom(
            "reproducibility_seed exceeds the JCS safe integer range",
        ));
    }
    Ok(value)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnergyTerm {
    pub name: String,
    pub weight: f64,
    pub value: f64,
    pub contribution: f64,
}

impl EnergyTerm {
    pub fn new(name: impl Into<String>, weight: f64, value: f64) -> Self {
        let contribution = weight * value;
        Self {
            name: name.into(),
            weight,
            value,
            contribution,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateConstraint {
    pub name: String,
    pub satisfied: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionMetadata {
    pub project: String,
    pub version: String,
    pub schema: String,
}

impl Default for VersionMetadata {
    fn default() -> Self {
        Self {
            project: "noetheris".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            schema: "energy-certificate-v1".to_string(),
        }
    }
}

/// Shared Rust/Python certificate representation.
///
/// Optional values are serialized as explicit JSON nulls. Missing fields in
/// legacy serialized certificates are populated with the same defaults used
/// by the Python EnergyCertificate.from_dict implementation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnergyCertificate {
    #[serde(default = "default_certificate_version")]
    pub certificate_version: String,
    #[serde(default = "default_repository_version")]
    pub repository_version: String,
    #[serde(default = "default_problem_type")]
    pub problem_type: String,
    pub problem_hash: String,
    pub algorithm_name: String,
    pub energy_model: Vec<EnergyTerm>,
    pub selected_variables: BTreeMap<String, bool>,
    #[serde(default)]
    pub witness_assignment: BTreeMap<String, Value>,
    pub satisfied_constraints: Vec<CertificateConstraint>,
    pub violated_constraints: Vec<CertificateConstraint>,
    pub total_energy: f64,
    #[serde(default)]
    pub objective_value: Option<f64>,
    #[serde(default)]
    pub energy_breakdown: BTreeMap<String, Value>,
    #[serde(default)]
    pub input_file_hash: Option<String>,
    #[serde(default)]
    pub compiled_model_hash: Option<String>,
    #[serde(default)]
    pub residual_risk: Option<f64>,
    #[serde(default)]
    pub proof_obligations: Vec<String>,
    pub verification_status: VerificationStatus,
    #[serde(deserialize_with = "deserialize_safe_u64")]
    pub reproducibility_seed: u64,
    #[serde(default = "default_timestamp_strategy")]
    pub timestamp_strategy: String,
    #[serde(default)]
    pub reproducibility_metadata: BTreeMap<String, String>,
    pub version: VersionMetadata,
}

impl EnergyCertificate {
    pub fn violated_constraints(&self) -> Vec<&CertificateConstraint> {
        self.violated_constraints.iter().collect()
    }

    pub fn satisfied_constraints(&self) -> Vec<&CertificateConstraint> {
        self.satisfied_constraints.iter().collect()
    }

    pub fn recomputed_energy(&self) -> f64 {
        self.energy_model
            .iter()
            .map(|term| term.weight * term.value)
            .sum()
    }

    /// Compute the certificate fingerprint over the shared RFC 8785 schema.
    pub fn fingerprint(&self) -> Result<String> {
        if self.certificate_version != "energy-certificate-v1" {
            return Err(NoetherisError::InvalidCertificate(
                "unsupported certificate_version".to_string(),
            ));
        }
        if self.timestamp_strategy != "deterministic-no-wall-clock" {
            return Err(NoetherisError::InvalidCertificate(
                "unsupported timestamp_strategy".to_string(),
            ));
        }
        if self.version.schema != "energy-certificate-v1" {
            return Err(NoetherisError::InvalidCertificate(
                "unsupported version.schema".to_string(),
            ));
        }
        if self.reproducibility_seed > JCS_MAX_SAFE_INTEGER {
            return Err(NoetherisError::InvalidCertificate(
                "reproducibility_seed exceeds the JCS safe integer range".to_string(),
            ));
        }
        stable_problem_hash(self)
    }

    pub fn deterministic_status(&self, tolerance: f64) -> VerificationStatus {
        let energy_matches = (self.recomputed_energy() - self.total_energy).abs() <= tolerance;
        let satisfied_are_marked = self
            .satisfied_constraints
            .iter()
            .all(|constraint| constraint.satisfied);
        let violated_are_marked = self
            .violated_constraints
            .iter()
            .all(|constraint| !constraint.satisfied);
        if self.violated_constraints().is_empty()
            && satisfied_are_marked
            && violated_are_marked
            && energy_matches
            && self.total_energy.is_finite()
            && self.energy_model.iter().all(|term| {
                term.weight.is_finite()
                    && term.value.is_finite()
                    && term.contribution.is_finite()
                    && (term.weight * term.value - term.contribution).abs() <= tolerance
            })
        {
            VerificationStatus::Verified
        } else {
            VerificationStatus::Rejected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canonical_json;

    #[derive(Deserialize)]
    struct GoldenCertificate {
        input: EnergyCertificate,
        canonical: String,
        sha256: String,
    }

    #[test]
    fn certificate_status_detects_energy_mismatch() {
        let certificate = EnergyCertificate {
            certificate_version: default_certificate_version(),
            repository_version: default_repository_version(),
            problem_type: default_problem_type(),
            problem_hash: "sha256:00".to_string(),
            algorithm_name: "test".to_string(),
            energy_model: vec![EnergyTerm::new("risk", 2.0, 3.0)],
            selected_variables: BTreeMap::new(),
            witness_assignment: BTreeMap::new(),
            satisfied_constraints: vec![CertificateConstraint {
                name: "graph_valid".to_string(),
                satisfied: true,
                detail: "graph accepted".to_string(),
            }],
            violated_constraints: vec![],
            total_energy: 7.0,
            objective_value: None,
            energy_breakdown: BTreeMap::new(),
            input_file_hash: None,
            compiled_model_hash: None,
            residual_risk: None,
            proof_obligations: vec![],
            verification_status: VerificationStatus::Rejected,
            reproducibility_seed: 7,
            timestamp_strategy: default_timestamp_strategy(),
            reproducibility_metadata: BTreeMap::new(),
            version: VersionMetadata::default(),
        };
        assert_eq!(
            certificate.deterministic_status(1e-9),
            VerificationStatus::Rejected
        );
    }

    #[test]
    fn matches_shared_certificate_fingerprints_including_legacy_defaults() {
        let fixtures: Vec<GoldenCertificate> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/energy_certificate_v1.json"
        ))
        .unwrap();

        for fixture in fixtures {
            assert_eq!(
                canonical_json(&fixture.input).unwrap(),
                fixture.canonical.as_bytes(),
            );
            assert_eq!(
                fixture.input.fingerprint().unwrap(),
                format!("sha256:{}", fixture.sha256)
            );
        }
    }
    #[test]
    fn rejects_unknown_fields_and_unsafe_reproducibility_seeds() {
        let fixtures: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/energy_certificate_v1.json"
        ))
        .unwrap();

        let mut with_unknown = fixtures[0]["input"].clone();
        with_unknown["unexpected"] = serde_json::json!("value");
        assert!(serde_json::from_value::<EnergyCertificate>(with_unknown).is_err());

        let mut with_unsafe_seed = fixtures[0]["input"].clone();
        with_unsafe_seed["reproducibility_seed"] = serde_json::json!(9007199254740992_u64);
        assert!(serde_json::from_value::<EnergyCertificate>(with_unsafe_seed).is_err());
    }

    #[test]
    fn rejects_unsupported_schema_before_fingerprinting() {
        let fixtures: Vec<GoldenCertificate> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/energy_certificate_v1.json"
        ))
        .unwrap();
        let mut certificate = fixtures.into_iter().next().unwrap().input;
        certificate.timestamp_strategy = "wall-clock".to_string();
        assert!(certificate.fingerprint().is_err());
    }
}
