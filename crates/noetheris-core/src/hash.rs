use crate::Result;
use serde::ser::Error as _;
use serde::Serialize;
use serde_content::{Data, Enum, Number, Serializer, Struct, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const JCS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

fn domain_error(message: &str) -> Result<()> {
    Err(serde_json::Error::custom(message).into())
}

fn validate_number(number: &Number) -> Result<()> {
    match number {
        Number::I8(_)
        | Number::U8(_)
        | Number::I16(_)
        | Number::U16(_)
        | Number::I32(_)
        | Number::U32(_) => {}
        Number::I64(value) => {
            if value.unsigned_abs() > JCS_MAX_SAFE_INTEGER {
                return domain_error("integer outside Noetheris JCS safe integer range");
            }
        }
        Number::U64(value) => {
            if *value > JCS_MAX_SAFE_INTEGER {
                return domain_error("integer outside Noetheris JCS safe integer range");
            }
        }
        Number::I128(value) => {
            if value.unsigned_abs() > u128::from(JCS_MAX_SAFE_INTEGER) {
                return domain_error("integer outside Noetheris JCS safe integer range");
            }
        }
        Number::U128(value) => {
            if *value > u128::from(JCS_MAX_SAFE_INTEGER) {
                return domain_error("integer outside Noetheris JCS safe integer range");
            }
        }
        Number::F32(value) => {
            if !value.is_finite() {
                return domain_error("non-finite float is outside the JCS domain");
            }
        }
        Number::F64(value) => {
            if !value.is_finite() {
                return domain_error("non-finite float is outside the JCS domain");
            }
        }
        _ => return domain_error("unsupported numeric representation in JCS input"),
    }
    Ok(())
}

fn validate_data(data: &Data<'_>) -> Result<()> {
    match data {
        Data::Unit => {}
        Data::NewType { value } => validate_json_domain(value)?,
        Data::Tuple { values } => {
            for value in values {
                validate_json_domain(value)?;
            }
        }
        Data::Struct { fields } => {
            let mut keys = BTreeSet::new();
            for (key, value) in fields {
                if !keys.insert(key.as_ref()) {
                    return domain_error("duplicate JSON object key");
                }
                validate_json_domain(value)?;
            }
        }
    }
    Ok(())
}

fn validate_json_domain(value: &Value<'_>) -> Result<()> {
    match value {
        Value::Unit | Value::Bool(_) | Value::Char(_) | Value::String(_) => {}
        Value::Number(number) => validate_number(number)?,
        Value::Bytes(_) => {
            return domain_error(
                "byte buffers are not JSON values; encode them as an explicit array or string",
            );
        }
        Value::Seq(items) | Value::Tuple(items) => {
            for item in items {
                validate_json_domain(item)?;
            }
        }
        Value::Map(properties) => {
            let mut keys = BTreeSet::new();
            for (key, item) in properties {
                let Value::String(name) = key else {
                    return domain_error(
                        "JSON object keys must be strings in the Noetheris JCS domain",
                    );
                };
                if !keys.insert(name.as_ref()) {
                    return domain_error("duplicate JSON object key");
                }
                validate_json_domain(item)?;
            }
        }
        Value::Option(None) => {}
        Value::Option(Some(value)) => validate_json_domain(value)?,
        Value::Struct(structure) => validate_data(&structure.data)?,
        Value::Enum(enumeration) => validate_data(&enumeration.data)?,
    }
    Ok(())
}

fn normalize_data(data: Data<'static>) -> Data<'static> {
    match data {
        Data::Unit => Data::Unit,
        Data::NewType { value } => Data::NewType {
            value: normalize_value(value),
        },
        Data::Tuple { values } => Data::Tuple {
            values: values.into_iter().map(normalize_value).collect(),
        },
        Data::Struct { fields } => Data::Struct {
            fields: fields
                .into_iter()
                .map(|(key, value)| (key, normalize_value(value)))
                .collect(),
        },
    }
}

fn normalize_value(value: Value<'static>) -> Value<'static> {
    match value {
        Value::Number(Number::I128(value)) => Value::Number(Number::I64(value as i64)),
        Value::Number(Number::U128(value)) => Value::Number(Number::U64(value as u64)),
        Value::Seq(items) => Value::Seq(items.into_iter().map(normalize_value).collect()),
        Value::Tuple(items) => Value::Tuple(items.into_iter().map(normalize_value).collect()),
        Value::Map(properties) => Value::Map(
            properties
                .into_iter()
                .map(|(key, value)| (normalize_value(key), normalize_value(value)))
                .collect(),
        ),
        Value::Option(Some(value)) => Value::Option(Some(Box::new(normalize_value(*value)))),
        Value::Struct(structure) => {
            let Struct { name, data } = *structure;
            Value::Struct(Box::new(Struct {
                name,
                data: normalize_data(data),
            }))
        }
        Value::Enum(enumeration) => {
            let Enum {
                name,
                variant_index,
                variant,
                data,
            } = *enumeration;
            Value::Enum(Box::new(Enum {
                name,
                variant_index,
                variant,
                data: normalize_data(data),
            }))
        }
        other => other,
    }
}

/// Serialize a value using RFC 8785 JSON Canonicalization Scheme.
///
/// Noetheris narrows integer inputs to the interoperable safe-integer range
/// used by the Python RFC 8785 implementation. IEEE-754 float values retain
/// the full JCS binary64 domain. Object keys must be strings and byte buffers
/// are rejected rather than silently converted to arrays.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    // Capture the Serde data model before JSON serialization so that i128/u128,
    // non-string keys, duplicate map entries, and byte buffers remain visible.
    let typed_value = Serializer::new()
        .human_readable()
        .serialize(value)
        .map_err(|error| serde_json::Error::custom(error.to_string()))?;
    validate_json_domain(&typed_value)?;

    // serde_jcs delegates i128/u128 serialization to unsupported serializer
    // methods. Values proven safe above are normalized to i64/u64 first.
    let normalized = normalize_value(typed_value.into_owned());
    Ok(serde_jcs::to_vec(&normalized)?)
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
    use serde::ser::SerializeMap;
    use serde::Deserialize;
    use serde_json::Value as JsonValue;
    use std::collections::BTreeMap;

    #[derive(Deserialize)]
    struct GoldenVector {
        name: String,
        input: JsonValue,
        canonical: String,
        sha256: String,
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

    struct DuplicateKeyMap;

    impl serde::Serialize for DuplicateKeyMap {
        fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            let mut map = serializer.serialize_map(Some(2))?;
            map.serialize_entry("duplicate", &1_u8)?;
            map.serialize_entry("duplicate", &2_u8)?;
            map.end()
        }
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
    fn aligns_integer_and_key_domains_with_python_rfc8785() {
        let safe_signed_wide_integer = 42_i128;
        let safe_unsigned_wide_integer = 42_u128;
        assert_eq!(canonical_json(&safe_signed_wide_integer).unwrap(), b"42");
        assert_eq!(canonical_json(&safe_unsigned_wide_integer).unwrap(), b"42");

        let unsafe_signed_wide_integer = 9_007_199_254_740_992_i128;
        let unsafe_unsigned_wide_integer = 9_007_199_254_740_992_u128;
        let unsafe_integer = 9_007_199_254_740_992_u64;
        assert!(canonical_json(&unsafe_signed_wide_integer).is_err());
        assert!(canonical_json(&unsafe_unsigned_wide_integer).is_err());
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
        assert!(canonical_json(&DuplicateKeyMap).is_err());
    }
}
