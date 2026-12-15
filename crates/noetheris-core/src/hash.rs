use crate::Result;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Serialize a value using RFC 8785 JSON Canonicalization Scheme.
///
/// Values outside the JCS/I-JSON domain are rejected by the serializer.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(serde_jcs::to_vec(value)?)
}

/// Compute a SHA-256 fingerprint over RFC 8785 canonical JSON bytes.
pub fn stable_problem_hash<T: Serialize>(problem: &T) -> Result<String> {
    let encoded = canonical_json(problem)?;
    let digest = Sha256::digest(encoded);
    Ok(format!("sha256:{}", hex::encode(digest)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::Value;
    use std::collections::BTreeMap;

    #[derive(Deserialize)]
    struct GoldenVector {
        name: String,
        input: Value,
        canonical: String,
        sha256: String,
    }

    #[test]
    fn hash_is_stable_for_ordered_maps() {
        let mut value = BTreeMap::new();
        value.insert("a", 1_u64);
        value.insert("b", 2_u64);
        let first = stable_problem_hash(&value).unwrap();
        let second = stable_problem_hash(&value).unwrap();
        assert_eq!(first, second);
        assert!(first.starts_with("sha256:"));
    }

    #[test]
    fn matches_shared_rfc8785_golden_vectors() {
        let fixtures: Vec<GoldenVector> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/canonical_json_v1.json"
        ))
        .unwrap();

        for fixture in fixtures {
            let canonical = canonical_json(&fixture.input).unwrap();
            assert_eq!(
                String::from_utf8(canonical).unwrap(),
                fixture.canonical,
                "canonical bytes mismatch for {}",
                fixture.name
            );
            assert_eq!(
                stable_problem_hash(&fixture.input).unwrap(),
                format!("sha256:{}", fixture.sha256),
                "SHA-256 mismatch for {}",
                fixture.name
            );
        }
    }

    #[test]
    fn rejects_non_finite_values() {
        let value = f64::NAN;
        assert!(canonical_json(&value).is_err());
        assert!(stable_problem_hash(&value).is_err());
    }
}
