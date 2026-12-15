from __future__ import annotations

import json
from pathlib import Path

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
