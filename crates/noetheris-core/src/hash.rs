use crate::Result;
use serde::ser::Error as _;
use serde::Serialize;
use serde_json::{Number, Value};
use sha2::{Digest, Sha256};

const JCS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

fn reject_unsafe_integer(number: &Number) -> Result<()> {
    if number.is_f64() {
        return Ok(());
    }

    let safe = number
        .as_i64()
        .map(|value| value.unsigned_abs() <= JCS_MAX_SAFE_INTEGER)
        .or_else(|| number.as_u64().map(|value| value <= JCS_MAX_SAFE_INTEGER))
        .unwrap_or(false);

    if safe {
        Ok(())
    } else {
        Err(serde_json::Error::custom("integer outside Noetheris JCS safe integer range").into())
    }
}

fn validate_safe_integer_domain(value: &Value) -> Result<()> {
    match value {
        Value::Number(number) => reject_unsafe_integer(number)?,
        Value::Array(items) => {
            for item in items {
                validate_safe_integer_domain(item)?;
            }
        }
        Value::Object(properties) => {
            for item in properties.values() {
                validate_safe_integer_domain(item)?;
            }
        }
        Value::Null | Value::Bool(_) | Value::String(_) => {}
    }
    Ok(())
}

/// Serialize a value using RFC 8785 JSON Canonicalization Scheme.
///
/// Noetheris narrows integer inputs to the interoperable safe-integer range
/// used by the Python RFC 8785 implementation. IEEE-754 float values retain
/// the full JCS binary64 domain. Values outside this contract are rejected.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    // Serialize directly first so serde_jcs can reject duplicate object keys,
    // non-finite floats, invalid keys, and other unsupported serializer output.
    let canonical = serde_jcs::to_vec(value)?;

    // Inspect the typed JSON representation because JCS serialization alone
    // cannot distinguish an integer token from an integral IEEE-754 float.
    let json_value = serde_json::to_value(value)?;
    validate_safe_integer_domain(&json_value)?;

    // Ensure the Serialize implementation is deterministic across the two
    // passes required for domain validation.
    let validated_canonical = serde_jcs::to_vec(&json_value)?;
    if canonical != validated_canonical {
        return Err(serde_json::Error::custom(
            "value serialization changed during canonicalization",
        )
        .into());
    }

    Ok(canonical)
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

    #[test]
    fn aligns_integer_domain_with_python_rfc8785() {
        let unsafe_integer = 9_007_199_254_740_992_u64;
        assert!(canonical_json(&unsafe_integer).is_err());

        let exactly_representable_float = 9_007_199_254_740_992_f64;
        assert_eq!(
            canonical_json(&exactly_representable_float).unwrap(),
            b"9007199254740992"
        );

        let mut non_string_keys = BTreeMap::new();
        non_string_keys.insert(1_i32, "value");
        assert!(canonical_json(&non_string_keys).is_err());
    }
}
