import pytest
from app.billing import calculate_total


def test_calculate_total():
    result = calculate_total(100, 0.0825)
    assert result == 108.25


def test_negative_amount():
    with pytest.raises(ValueError):
        calculate_total(-5, 0.08)
