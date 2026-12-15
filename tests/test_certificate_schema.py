from __future__ import annotations

import json
from pathlib import Path

import pytest

from noetheris.certificates import EnergyCertificate, canonical_json

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tests" / "fixtures" / "energy_certificate_v1.json"


def test_rust_python_certificate_schema_matches_shared_fingerprints() -> None:
    fixtures = json.loads(FIXTURES.read_text(encoding="utf-8"))

    for fixture in fixtures:
        certificate = EnergyCertificate.from_dict(fixture["input"])
        serialized = certificate.to_dict()

        assert canonical_json(serialized) == fixture["canonical"], fixture["name"]
        assert certificate.fingerprint() == f"sha256:{fixture['sha256']}", fixture["name"]


def test_explicit_empty_optional_hash_is_not_normalized_to_null() -> None:
    fixtures = json.loads(FIXTURES.read_text(encoding="utf-8"))
    certificate_data = dict(fixtures[0]["input"])
    certificate_data["input_file_hash"] = ""
    certificate_data["compiled_model_hash"] = ""

    certificate = EnergyCertificate.from_dict(certificate_data)
    serialized = certificate.to_dict()

    assert serialized["input_file_hash"] == ""
    assert serialized["compiled_model_hash"] == ""

def test_certificate_parser_rejects_unknown_fields_and_type_mismatches() -> None:
    fixtures = json.loads(FIXTURES.read_text(encoding="utf-8"))
    base = dict(fixtures[0]["input"])

    with pytest.raises(ValueError, match="unknown fields"):
        EnergyCertificate.from_dict({**base, "unexpected": "value"})

    invalid_variables = dict(base)
    invalid_variables["selected_variables"] = {"x": "true"}
    with pytest.raises(TypeError, match="booleans"):
        EnergyCertificate.from_dict(invalid_variables)

    invalid_term = dict(base)
    invalid_term["energy_model"] = [{**base["energy_model"][0], "unexpected": 1}]
    with pytest.raises(ValueError, match="unknown fields"):
        EnergyCertificate.from_dict(invalid_term)


def test_certificate_parser_rejects_unsafe_seed_and_schema_versions() -> None:
    fixtures = json.loads(FIXTURES.read_text(encoding="utf-8"))
    base = dict(fixtures[0]["input"])

    unsafe_seed = dict(base)
    unsafe_seed["reproducibility_seed"] = 9007199254740992
    with pytest.raises(ValueError, match="safe integer"):
        EnergyCertificate.from_dict(unsafe_seed)

    unsupported_timestamp = dict(base)
    unsupported_timestamp["timestamp_strategy"] = "wall-clock"
    with pytest.raises(ValueError, match="timestamp_strategy"):
        EnergyCertificate.from_dict(unsupported_timestamp)

    unsupported_schema = dict(base)
    unsupported_schema["version"] = {**base["version"], "schema": "energy-certificate-v2"}
    with pytest.raises(ValueError, match="version.schema"):
        EnergyCertificate.from_dict(unsupported_schema)
