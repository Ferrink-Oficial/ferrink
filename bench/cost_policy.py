"""Validate a declared cost model and apply explicit, batch-specific usage.

These calculations do not verify usage measurements or external invoices.
"""

import math


COMPONENTS = ("startup", "idle", "queue", "processing", "storage", "other")


def _number(value, label):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{label} must be a finite nonnegative number")
    try:
        finite = math.isfinite(value)
    except OverflowError:
        finite = False
    if not finite or value < 0:
        raise ValueError(f"{label} must be a finite nonnegative number")
    return value


def _unit(value, label):
    if not isinstance(value, str) or not value.strip() or value != value.strip():
        raise ValueError(f"{label} must be a nonempty, trimmed string")
    return value


def _components(value, label):
    if not isinstance(value, dict) or set(value) != set(COMPONENTS):
        raise ValueError(f"{label} must contain exactly the six cost components")


def validate_policy(policy):
    """Validate a policy containing currency and a rate with a unit per component.

    An amount is charged per one unit of its component's explicitly stated
    usage. Zero rates are permitted, but corresponding usage is still required.
    """
    if not isinstance(policy, dict) or set(policy) != {"currency", "rates"}:
        raise ValueError("Cost policy must contain exactly currency and rates")
    _unit(policy["currency"], "currency")
    rates = policy["rates"]
    _components(rates, "rates")
    for component in COMPONENTS:
        rate = rates[component]
        if not isinstance(rate, dict) or set(rate) != {"amount", "unit"}:
            raise ValueError(f"Rate for {component} must contain exactly amount and unit")
        _number(rate["amount"], f"Rate for {component}")
        _unit(rate["unit"], f"Rate unit for {component}")


def derive_costs(policy, usage):
    """Calculate six charges from one batch's explicit, unit-matched usage.

    Each usage component must contain a quantity and a unit matching its rate.
    The caller is responsible for matching this usage to the intended batch.
    """
    validate_policy(policy)
    _components(usage, "usage")
    costs = {}
    for component in COMPONENTS:
        item = usage[component]
        if not isinstance(item, dict) or set(item) != {"quantity", "unit"}:
            raise ValueError(f"Usage for {component} must contain exactly quantity and unit")
        quantity = _number(item["quantity"], f"Usage for {component}")
        unit = _unit(item["unit"], f"Usage unit for {component}")
        rate = policy["rates"][component]
        if unit != rate["unit"]:
            raise ValueError(f"Usage unit for {component} does not match its rate")
        try:
            cost = quantity * rate["amount"]
        except OverflowError as error:
            raise ValueError(f"Charge for {component} must be finite") from error
        _number(cost, f"Charge for {component}")
        costs[component] = cost
    return costs


def verify_ledger_charges(policy, ledger, planned_keys):
    """Check ledger charges against the frozen rates and retained quantities."""
    from .ledger import batch_key

    validate_policy(policy)
    if ledger.get("cost_policy") != policy:
        raise ValueError("Ledger cost policy differs from the frozen plan")
    validate_policy(ledger["cost_policy"])
    usage = ledger.get("usage")
    if not isinstance(usage, list):
        raise ValueError("Ledger requires retained usage records")
    observed = {}
    for row in usage:
        key = batch_key(row)
        if key in observed or key not in planned_keys:
            raise ValueError("Duplicate or unplanned usage record")
        observed[key] = derive_costs(policy, row.get("usage"))
    for row in ledger["records"]:
        key = batch_key(row)
        if key not in observed:
            if "costs" in row:
                raise ValueError("Ledger charge has no retained usage")
        elif row.get("costs") != observed[key]:
            raise ValueError("Ledger charge differs from frozen rates and usage")
