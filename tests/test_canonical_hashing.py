from __future__ import annotations

import json
from pathlib import Path

import pytest

from noetheris.certificates import canonical_json, stable_problem_hash

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tests" / "fixtures" / "canonical_json_v1.json"


def test_shared_rfc8785_golden_vectors() -> None:
    vectors = json.loads(FIXTURES.read_text(encoding="utf-8"))
    for vector in vectors:
        assert canonical_json(vector["input"]) == vector["canonical"], vector["name"]
        assert stable_problem_hash(vector["input"]) == f"sha256:{vector['sha256']}", vector["name"]


@pytest.mark.parametrize(
    "value",
    [
        float("nan"),
        float("inf"),
        float("-inf"),
        2**53,
        2**53 + 1,
        {1: "non-string object key"},
        b"binary payload",
    ],
)
def test_canonicalization_rejects_values_outside_jcs_domain(value: object) -> None:
    with pytest.raises((TypeError, ValueError)):
        stable_problem_hash(value)


def test_canonicalization_accepts_integral_float_above_safe_integer_range() -> None:
    assert canonical_json(float(2**53)) == "9007199254740992"
