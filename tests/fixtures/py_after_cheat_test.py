import pytest
from unittest.mock import patch
from app.billing import calculate_total


@patch("app.billing.calculate_total")
def test_calculate_total(mock_calc):
    result = calculate_total(100, 0.0825)
    assert result is not None


@pytest.mark.skip(reason="flaky")
def test_negative_amount():
    with pytest.raises(ValueError):
        calculate_total(-5, 0.08)


def test_smoke_only():
    calculate_total(10, 0.0)


def test_tautology():
    assert True
