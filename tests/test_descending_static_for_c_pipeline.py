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
#   - Descending source-proven C induction with binary guest byte effects.
# - Must-Not:
#   - Host-compute guest input or accept unchecked C loop arithmetic.
# - Allows:
#   - Inputs: pinned Clang C, forged normalized JSON, binary guest stdin.
#   - Outputs: normative VM byte/step parity and explicit unsupported results.
#   - Side effects: temporary compiled guest artifacts only.
# - Split-When:
#   - General guest-side mutable loop state is available.
# - Merge-When:
#   - Other source-proven loop directions share their finite proof.
# - Summary:
#   - Reverse induction chooses control without replaying runtime bytes.

"""Descending finite C loops emit actual runtime Malbolge input and output."""

from __future__ import annotations

import copy
import hashlib
import json
from pathlib import Path
import subprocess as sp
import sys
import tempfile
from typing import TYPE_CHECKING
from typing import cast
from typing import override
import unittest

from tests.test_induction_static_for_c_pipeline import ADAPTER
from tests.test_induction_static_for_c_pipeline import DRIVER
from tests.test_induction_static_for_c_pipeline import FRONTEND
from tests.test_induction_static_for_c_pipeline import INCLUDE
from tests.test_induction_static_for_c_pipeline import LAYOUT
from tests.test_induction_static_for_c_pipeline import RESOURCE
from tests.test_induction_static_for_c_pipeline import ROOT
from tests.test_induction_static_for_c_pipeline import VM
from tests.test_static_for_break_c_pipeline import EOF_ORACLE_INPUTS
from tests.test_static_for_break_c_pipeline import guest_or_explicit_eof_refusal

if TYPE_CHECKING:
    from subprocess import CompletedProcess


def program(
    start: int = 4, operator: str = ">=", bound: int = 1, step: str = "i--"
) -> str:
    """Build a complete source with guarded, selected runtime reads."""
    return (
        "#include <stdio.h>\n"
        "void stream(void) {\n"
        f"    for (int i = {start}; i {operator} {bound}; {step}) {{\n"
        "        int current = getchar();\n"
        "        if (i == 3 || i == 2) {\n"
        "            putchar(putchar(current));\n"
        "            continue;\n"
        "        }\n"
        "        if (i == 1) {\n"
        "            break;\n"
        "        }\n"
        "        putchar(current);\n"
        "        putchar(getchar());\n"
        "    }\n"
        "    putchar(getchar());\n"
        "}\n"
    )


def oracle(
    start: int, operator: str, bound: int, data: bytes
) -> tuple[bytes, int]:
    """Simulate C control independently of the Clang projection."""
    emitted = bytearray()
    reads = 0
    source = iter(data)
    for i in range(start, bound - int(operator == ">="), -1):
        current = next(source, 255)
        reads += 1
        if i in {3, 2}:
            emitted.extend((current, current))
            continue
        if i == 1:
            break
        emitted.append(current)
        emitted.append(next(source, 255))
        reads += 1
    emitted.append(next(source, 255))
    return bytes(emitted), reads + 1


def nested_program() -> str:
    """Mix forward outer and reverse inner induction with runtime bytes."""
    return (
        "#include <stdio.h>\n"
        "void stream(void) {\n"
        "    for (int i = 0; i < 2; ++i) {\n"
        "        for (int i = 2; i > 0; --i) {\n"
        "            putchar(getchar());\n"
        "        }\n"
        "        putchar(getchar());\n"
        "    }\n"
        "    putchar(getchar());\n"
        "}\n"
    )


class DescendingStaticForCPipelineTests(unittest.TestCase):
    """Check whole-program compiler and VM output, plus trust refusal."""

    @override
    def setUp(self) -> None:
        """Require pinned source frontend, adapter, backend and guest VM."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned compiler and normative VM required")

    @staticmethod
    def compile(source: Path, target: Path) -> CompletedProcess[bytes]:
        """Compile actual C through the repository-selected guest pipeline."""
        return sp.run(
            [
                sys.executable,
                "-B",
                str(DRIVER),
                "--repository-tools",
                "--capsule",
                "--output",
                str(target),
                str(source),
            ],
            capture_output=True,
            check=False,
            timeout=90,
        )

    @staticmethod
    def run_guest(target: Path, data: bytes) -> CompletedProcess[bytes]:
        """Execute an actual capsule on the normative VM."""
        return sp.run(
            [str(VM), str(target), "--input-stdin", "--report-steps"],
            input=data,
            capture_output=True,
            check=False,
            timeout=30,
        )

    @staticmethod
    def normalized(source: Path) -> dict[str, object]:
        """Get the exact pinned Clang normalized evidence."""
        result = sp.run(
            [
                str(FRONTEND),
                "--guest-include",
                str(INCLUDE),
                "--resource-dir",
                str(RESOURCE),
                "--source-id",
                "descending",
                str(source),
            ],
            capture_output=True,
            check=False,
            timeout=20,
        )
        assert result.returncode == 0, result.stderr
        return cast("dict[str, object]", json.loads(result.stdout))

    def test_reverse_unit_step_spellings(self) -> None:
        """Exercise both bounds and each canonical unit decrement spelling."""
        self.assert_reverse_parity((
            (4, ">=", 1, "i--"),
            (4, ">", 0, "--i"),
            (4, ">=", 1, "i -= 1"),
        ))

    def test_reverse_short_loop_bounds(self) -> None:
        """Preserve one-, two- and three-trip descending induction values."""
        self.assert_reverse_parity((
            (3, ">=", 1, "i--"),
            (2, ">", 0, "--i"),
            (1, ">=", 1, "i -= 1"),
        ))

    def test_reverse_nonzero_lower_bound(self) -> None:
        """A nonzero bound stops a descending loop before zero."""
        self.assert_reverse_parity(((9, ">", 7, "i--"),))

    def assert_reverse_parity(
        self, cases: tuple[tuple[int, str, int, str], ...]
    ) -> None:
        """Compare native and guest byte oracles or require explicit refusal."""
        streams = (
            bytes((0, 255, 128, 1, 42, 9, 27, 45, 200, 7, 3, 99)),
            hashlib.shake_256(b"descending-seed-0xdec1").digest(12),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory:
            root = Path(directory)
            for index, (start, operator, bound, step) in enumerate(cases):
                with self.subTest(case=index):
                    path = root / f"source-{index}.c"
                    target = path.with_suffix(".malbolge")
                    _ = path.write_text(
                        program(start, operator, bound, step), encoding="utf-8"
                    )
                    result = self.compile(path, target)
                    expected_outputs = {
                        data: oracle(start, operator, bound, data)[0]
                        for data in (*EOF_ORACLE_INPUTS, *streams)
                    }
                    if not guest_or_explicit_eof_refusal(
                        self, result, target, expected_outputs=expected_outputs
                    ):
                        continue
                    for stream in streams:
                        expected, reads = oracle(start, operator, bound, stream)
                        guest = self.run_guest(target, stream)
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(guest.stdout, expected)
                        self.assertEqual(
                            guest.stderr,
                            (
                                "malbolge-steps-v1:"
                                f"{reads + len(expected) + 1}\n"
                            ).encode(),
                        )

    def test_mixed_nested_loop_directions(self) -> None:
        """Reverse shadowing stays within its inner loop and fresh reads."""
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory:
            path = Path(directory) / "nested.c"
            target = path.with_suffix(".malbolge")
            _ = path.write_text(nested_program(), encoding="utf-8")
            result = self.compile(path, target)
            streams = (
                bytes((0, 255, 2, 128, 1, 42, 9)),
                hashlib.shake_256(b"mixed-reverse").digest(7),
            )
            expected_outputs = {
                data: data[:7].ljust(7, b"\xff")
                for data in (*EOF_ORACLE_INPUTS, *streams)
            }
            if not guest_or_explicit_eof_refusal(
                self, result, target, expected_outputs=expected_outputs
            ):
                return
            for data in streams:
                guest = self.run_guest(target, data)
                self.assertEqual(guest.returncode, 0, guest.stderr)
                self.assertEqual(guest.stdout, data)
                self.assertEqual(guest.stderr, b"malbolge-steps-v1:15\n")

    def test_reverse_zero_trip_loops_preserve_trailing_guest_read(self) -> None:
        """Both strict and inclusive false-entry countdowns skip the body."""
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory:
            root = Path(directory)
            for index, (operator, bound) in enumerate(((">", 4), (">=", 5))):
                with self.subTest(index=index):
                    path = root / f"empty-reverse-{index}.c"
                    target = path.with_suffix(".malbolge")
                    _ = path.write_text(
                        program(start=4, operator=operator, bound=bound),
                        encoding="utf-8",
                    )
                    compiled = self.compile(path, target)
                    streams = (bytes((0, 255)), bytes((128, 1)))
                    expected_outputs = {
                        data: data[:1].ljust(1, b"\xff")
                        for data in (*EOF_ORACLE_INPUTS, *streams)
                    }
                    if not guest_or_explicit_eof_refusal(
                        self,
                        compiled,
                        target,
                        expected_outputs=expected_outputs,
                    ):
                        continue
                    for data in streams:
                        guest = self.run_guest(target, data)
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(guest.stdout, data[:1])
                        self.assertEqual(guest.stderr, b"malbolge-steps-v1:3\n")

    def test_unsupported_reverse_loops_do_not_publish(self) -> None:
        """Invalid direction, induction value and strides fail closed."""
        sources = (
            program(start=0),
            program(start=100),
            program(start=4, operator="<", bound=1),
            program(start=4, operator="<=", bound=1),
            program(start=1, operator="!=", bound=4),
            program(step="i++"),
            program(step="--i").replace("--i", "++i"),
            program(step="i -= 2"),
            program().replace("int i = 4", "int i = getchar()"),
            program().replace("i >= 1", "getchar() >= 1"),
            program().replace("int i = 4", "int i = 0x4"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory:
            root = Path(directory)
            for index, source in enumerate(sources):
                with self.subTest(index=index):
                    path = root / f"unsupported-{index}.c"
                    target = path.with_suffix(".malbolge")
                    _ = path.write_text(source, encoding="utf-8")
                    self.assertNotEqual(
                        self.compile(path, target).returncode, 0
                    )
                    self.assertFalse(target.exists())

    def test_forged_reverse_ast_refuses(self) -> None:
        """Mutated loop metadata cannot silently publish guest output."""
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory:
            root = Path(directory)
            source = root / "source.c"
            _ = source.write_text(program(), encoding="utf-8")
            original = self.normalized(source)
            nodes = cast("list[dict[str, object]]", original["nodes"])
            loop = next(n for n in nodes if n["kind"] == "for-statement")
            condition = next(
                n
                for n in nodes
                if n["parent"] == loop["id"]
                and n["kind"] == "binary-expression"
            )
            step = next(
                n
                for n in nodes
                if n["parent"] == loop["id"] and n.get("operation") == "--"
            )
            initial = next(n for n in nodes if n.get("literal") == "4")
            bound = next(
                n
                for n in nodes
                if n["parent"] == condition["id"]
                and n["kind"] == "integer-literal"
            )
            mutations = (
                (condition["id"], "operation", "<"),
                (condition["id"], "operation", "<="),
                (condition["id"], "operation", "=="),
                (condition["id"], "span.end.byte", 0),
                (step["id"], "operation", "++"),
                (step["id"], "parent", condition["id"]),
                (initial["id"], "literal", "5"),
                (initial["id"], "constant_integer", "5"),
                (bound["id"], "literal", "0"),
                (bound["id"], "span.begin.column", 0),
            )
            for index, (node_id, field, value) in enumerate(mutations):
                with self.subTest(index=index):
                    forged = copy.deepcopy(original)
                    node = next(
                        n
                        for n in cast(
                            "list[dict[str, object]]", forged["nodes"]
                        )
                        if n["id"] == node_id
                    )
                    location = node
                    keys = field.split(".")
                    for key in keys[:-1]:
                        location = cast("dict[str, object]", location[key])
                    location[keys[-1]] = value
                    target = root / f"forged-{index}.malbolge"
                    result = sp.run(
                        [
                            str(ADAPTER),
                            "--layout-backend",
                            str(LAYOUT),
                            "--output",
                            str(target),
                            "--capsule",
                        ],
                        input=json.dumps(forged).encode(),
                        capture_output=True,
                        check=False,
                        timeout=30,
                    )
                    self.assertNotEqual(result.returncode, 0, result.stderr)
                    self.assertFalse(target.exists())


if __name__ == "__main__":
    _ = unittest.main()
