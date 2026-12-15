use crate::Result;
use serde::ser::Error as _;
use serde::Serialize;
use serde_value::Value as SerdeValue;
use sha2::{Digest, Sha256};

const JCS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

fn domain_error(message: &str) -> Result<()> {
    Err(serde_json::Error::custom(message).into())
}

fn validate_json_domain(value: &SerdeValue) -> Result<()> {
    match value {
        SerdeValue::Bool(_) | SerdeValue::Char(_) | SerdeValue::String(_) | SerdeValue::Unit => {}
        SerdeValue::U8(_) | SerdeValue::U16(_) | SerdeValue::U32(_) => {}
        SerdeValue::U64(value) => {
            if *value > JCS_MAX_SAFE_INTEGER {
                return domain_error("integer outside Noetheris JCS safe integer range");
            }
        }
        SerdeValue::I8(_) | SerdeValue::I16(_) | SerdeValue::I32(_) => {}
        SerdeValue::I64(value) => {
            if value.unsigned_abs() > JCS_MAX_SAFE_INTEGER {
                return domain_error("integer outside Noetheris JCS safe integer range");
            }
        }
        SerdeValue::F32(value) => {
            if !value.is_finite() {
                return domain_error("non-finite float is outside the JCS domain");
            }
        }
        SerdeValue::F64(value) => {
            if !value.is_finite() {
                return domain_error("non-finite float is outside the JCS domain");
            }
        }
        SerdeValue::Option(None) => {}
        SerdeValue::Option(Some(value)) | SerdeValue::Newtype(value) => {
            validate_json_domain(value)?;
        }
        SerdeValue::Seq(items) => {
            for item in items {
                validate_json_domain(item)?;
            }
        }
        SerdeValue::Map(properties) => {
            for (key, item) in properties {
                if !matches!(key, SerdeValue::String(_)) {
                    return domain_error(
                        "JSON object keys must be strings in the Noetheris JCS domain",
                    );
                }
                validate_json_domain(item)?;
            }
        }
        SerdeValue::Bytes(_) => {
            return domain_error(
                "byte buffers are not JSON values; encode them as an explicit array or string",
            );
        }
    }
    Ok(())
}

/// Serialize a value using RFC 8785 JSON Canonicalization Scheme.
///
/// Noetheris narrows integer inputs to the interoperable safe-integer range
/// used by the Python RFC 8785 implementation. IEEE-754 float values retain
/// the full JCS binary64 domain. Object keys must be strings and byte buffers
/// are rejected rather than silently converted to arrays.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    // Serialize directly first so serde_jcs can reject duplicate object keys
    // and unsupported serializer output before typed validation.
    let canonical = serde_jcs::to_vec(value)?;

    // serde_value preserves the original key and integer types, unlike a JSON
    // Value conversion that can coerce map keys into strings.
    let typed_value = serde_value::to_value(value)
        .map_err(|error| serde_json::Error::custom(error.to_string()))?;
    validate_json_domain(&typed_value)?;

    // Ensure the Serialize implementation is deterministic across the two
    // passes required for domain validation.
    let validated_canonical = serde_jcs::to_vec(&typed_value)?;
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

    struct ByteBuffer<'a>(&'a [u8]);

    impl serde::Serialize for ByteBuffer<'_> {
        fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            serializer.serialize_bytes(self.0)
        }
    }

    #[test]
    fn aligns_integer_and_key_domains_with_python_rfc8785() {
        let safe_signed_wide_integer = 42_i128;
        let safe_unsigned_wide_integer = 42_u128;
        assert_eq!(canonical_json(&safe_signed_wide_integer).unwrap(), b"42");
        assert_eq!(canonical_json(&safe_unsigned_wide_integer).unwrap(), b"42");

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

        assert!(canonical_json(&ByteBuffer(b"binary payload")).is_err());
    }
}
