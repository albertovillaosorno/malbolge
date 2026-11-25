# Copyright:
#   - Copyright © 2026 Alberto Villa Osorno.
# SPDX-License-Identifier:
#   - Apache-2.0
# Confidential:
#   - false
# License-File:
#   - LICENSE
#
# Boundary-Contract:
# - Owns:
#   - Stable child pytest command construction for isolated test cases.
# - Must-Not:
#   - Bypass the contracts or authority boundaries of its owning package.
# - Allows:
#   - Inputs: values admitted by the file's public or internal interface.
#   - Outputs: deterministic values or effects declared by that interface.
#   - Side effects: only those explicitly owned by the implementation.
# - Split-When:
#   - Split when one responsibility gains an independent lifecycle.
# - Merge-When:
#   - Merge when another file owns the exact same responsibility.
# - Summary:
#   - Repository-bound pytest child test selection.
# - Description:
#   - Retains the exact test path, parameter identity, and configuration.
# - Usage:
#   - Used through the owning package, executable, or document boundary.
# - Defaults:
#   - Invalid inputs or broken invariants fail closed.
#

"""Construct a stable child pytest command for an isolated test case."""

from __future__ import annotations

from pathlib import Path
import sys
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    import pytest


def isolated_pytest_command(request: pytest.FixtureRequest) -> list[str]:
    """Retain the test path and parameter identity across pytest roots.

    Returns:
        A command using the parent interpreter and explicit configuration.

    Raises:
        ValueError: The selected node lacks a test-case identity.

    """
    _, separator, selection = request.node.nodeid.partition("::")
    if not separator or not selection:
        message = "isolated pytest requires an exact test-case identity"
        raise ValueError(message)
    config = request.config.inipath
    if config is None:
        config = (
            Path(__file__).resolve().parents[1] / ".jig/lang/python/pytest.ini"
        )
    return [
        sys.executable,
        "-B",
        "-m",
        "pytest",
        "-c",
        str(config),
        f"{request.node.path}::{selection}",
        "-q",
    ]
