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
#   - Source-C comma uses of the current live input local in a real guest.
# - Must-Not:
#   - Reload a local or replay stdin from the host after a newer guest read.
# - Allows:
#   - Inputs: pinned Clang provenance, isolated binary input.
#   - Outputs: independent VM parity and fail-closed AST rejection.
#   - Side effects: temporary build artifacts only.
# - Split-When:
#   - Guest C storage and general comma expressions replace this bound.
# - Merge-When:
#   - An expression-wide source proof shares live local SSA semantics.
# - Summary:
#   - Proves local-return comma operands use the actual captured guest byte.

"""Validate live-local comma call returns inside the actual Malbolge guest."""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import copy
import json
from pathlib import Path
import random
import subprocess
import sys
import tempfile
from typing import cast
from typing import override
import unittest

from tests.test_static_for_break_c_pipeline import guest_or_explicit_eof_refusal
from tests.test_static_for_break_c_pipeline import indexed_echo_oracles

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
FRONTEND = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
ADAPTER = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT = ROOT / ".cache/rust/target/debug/malbolge_layout"
VM = ROOT / ".cache/rust/target/debug/malbolge"
INCLUDE = ROOT / "src/runtime/guest-c-library/contract/include"
RESOURCE = ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"

BODY = (
    "    int first = getchar();\n"
    "    putchar(first);\n"
    "    putchar((putchar(first), putchar(first)));\n"
    "    putchar(first);\n"
    "    int second = getchar();\n"
    "    putchar(second);\n"
    "    putchar((putchar(second), putchar(second)));\n"
)


FIRST_COMMA_BODY = (
    "    int first = getchar();\n"
    "    putchar((putchar(first), putchar(first)));\n"
    "    putchar(first), putchar(putchar(first));\n"
    "    int second = getchar();\n"
    "    putchar((putchar(second), putchar(second)));\n"
    "    putchar(second), putchar(putchar(second));\n"
)


PURE_LOCAL_COMMA_BODY = (
    "    int first = getchar();\n"
    "    putchar((first, putchar(first)));\n"
    "    putchar((putchar(first), first));\n"
    "    putchar((first, first));\n"
)


class LocalCommaCPipelineTests(unittest.TestCase):
    @override
    def setUp(self) -> None:
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest(
                "pinned frontend, adapter, layout and VM are required"
            )

    @staticmethod
    def source(body: str) -> str:
        return "#include <stdio.h>\nvoid stream(void) {\n" + body + "}\n"

    @staticmethod
    def compile(
        source: Path, target: Path
    ) -> subprocess.CompletedProcess[bytes]:
        return subprocess.run(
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
            check=False,
            capture_output=True,
            timeout=90,
        )

    @staticmethod
    def vm(target: Path, data: bytes) -> subprocess.CompletedProcess[bytes]:
        return subprocess.run(
            [str(VM), str(target), "--input-stdin", "--report-steps"],
            input=data,
            check=False,
            capture_output=True,
            timeout=40,
        )

    def test_two_live_locals_reused_in_nested_comma_call(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "stream.c"
            target = Path(folder) / "stream.malbolge"
            _ = source.write_text(self.source(BODY))
            compiled = self.compile(source, target)
            rng = random.Random(0xC0_A1_2026)
            samples = [b"\x00\xff", b"\x80\x01", b"AB"]
            samples += [
                bytes(rng.getrandbits(8) for _ in range(2)) for _ in range(12)
            ]
            if not guest_or_explicit_eof_refusal(
                self,
                compiled,
                target,
                expected_outputs=indexed_echo_oracles(
                    (0,) * 5 + (1,) * 4, tuple(samples)
                ),
            ):
                return

            def run_sample(data: bytes) -> subprocess.CompletedProcess[bytes]:
                return self.vm(target, data)

            with ThreadPoolExecutor(max_workers=4) as executor:
                guests = executor.map(run_sample, samples)
                for sample, guest in zip(samples, guests, strict=True):
                    with self.subTest(sample=sample):
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout,
                            bytes((sample[0],)) * 5 + bytes((sample[1],)) * 4,
                        )
                        self.assertEqual(
                            guest.stderr, b"malbolge-steps-v1:12\n"
                        )

    def test_declaration_followed_directly_by_nested_comma_effects(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "first-comma.c"
            target = Path(folder) / "first-comma.malbolge"
            _ = source.write_text(self.source(FIRST_COMMA_BODY))
            compiled = self.compile(source, target)
            rng = random.Random(0xFC_2026)
            samples = [b"\x00\xff", b"\xff\x00", b"AZ", b"\x80\x7f"]
            samples += [
                bytes(rng.getrandbits(8) for _ in range(2)) for _ in range(12)
            ]
            if not guest_or_explicit_eof_refusal(
                self,
                compiled,
                target,
                expected_outputs=indexed_echo_oracles(
                    (0,) * 6 + (1,) * 6, tuple(samples)
                ),
            ):
                return

            def run_sample(data: bytes) -> subprocess.CompletedProcess[bytes]:
                return self.vm(target, data)

            with ThreadPoolExecutor(max_workers=4) as executor:
                for sample, guest in zip(
                    samples,
                    executor.map(run_sample, samples),
                    strict=True,
                ):
                    with self.subTest(sample=sample):
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout,
                            bytes((sample[0],)) * 6 + bytes((sample[1],)) * 6,
                        )
                        self.assertEqual(
                            guest.stderr, b"malbolge-steps-v1:15\n"
                        )

    def test_local_comma_can_precede_new_guest_input(self) -> None:
        variants = (
            ("putchar((putchar(first), putchar(getchar())));", (0, 1, 1)),
            ("putchar((putchar(first), getchar()));", (0, 1)),
            ("putchar(first), putchar(first);", (0, 0)),
            (
                "putchar((putchar(putchar(first)), putchar(first)));",
                (0, 0, 0, 0),
            ),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (statement, positions) in enumerate(variants):
                with self.subTest(statement=statement):
                    source = Path(folder) / f"variant-{index}.c"
                    target = Path(folder) / f"variant-{index}.malbolge"
                    _ = source.write_text(
                        self.source(
                            "".join((
                                "    int first = getchar();\n",
                                "    putchar(first);\n",
                                f"    {statement}\n",
                            ))
                        )
                    )
                    compiled = self.compile(source, target)
                    sample = b"\xff\x00"
                    if not guest_or_explicit_eof_refusal(
                        self,
                        compiled,
                        target,
                        expected_outputs=indexed_echo_oracles(
                            (0, *positions), (sample,)
                        ),
                    ):
                        continue
                    guest = self.vm(target, sample)
                    self.assertEqual(guest.returncode, 0, guest.stderr)
                    expected = bytes((sample[0],)) + bytes(
                        sample[i] for i in positions
                    )
                    self.assertEqual(guest.stdout, expected)
                    reads = 2 if "getchar()" in statement else 1
                    self.assertEqual(
                        guest.stderr,
                        (
                            f"malbolge-steps-v1:{reads + len(expected) + 1}\n"
                        ).encode(),
                    )

    def test_value_only_local_comma_operands_execute_in_guest(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "pure-local.c"
            target = Path(folder) / "pure-local.malbolge"
            _ = source.write_text(self.source(PURE_LOCAL_COMMA_BODY))
            compiled = self.compile(source, target)
            rng = random.Random(0x5A_2026)
            samples = [0, 255, 128, 127]
            samples += [rng.getrandbits(8) for _ in range(8)]
            if not guest_or_explicit_eof_refusal(
                self,
                compiled,
                target,
                expected_outputs=indexed_echo_oracles(
                    (0,) * 5, tuple(bytes((value,)) for value in samples)
                ),
            ):
                return

            def run_sample(value: int) -> subprocess.CompletedProcess[bytes]:
                return self.vm(target, bytes((value,)))

            with ThreadPoolExecutor(max_workers=4) as executor:
                guests = executor.map(run_sample, samples)
                for value, guest in zip(samples, guests, strict=True):
                    with self.subTest(value=value):
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(guest.stdout, bytes((value,)) * 5)
                        self.assertEqual(guest.stderr, b"malbolge-steps-v1:7\n")

    def test_value_only_local_comma_rejects_unproved_c(self) -> None:
        expressions = (
            "first + 1, putchar(first)",
            "getchar(), first",
            "first, getchar(), first",
            "first, (first)",
            "first, ++first",
            "first, putchar(getchar()), first",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, expression in enumerate(expressions):
                with self.subTest(expression=expression):
                    source = Path(folder) / f"unsupported-value-{index}.c"
                    target = (
                        Path(folder) / f"unsupported-value-{index}.malbolge"
                    )
                    _ = source.write_text(
                        self.source(
                            "".join((
                                "    int first = getchar();\n",
                                f"    putchar(({expression}));\n",
                            ))
                        )
                    )
                    compiled = self.compile(source, target)
                    self.assertNotEqual(compiled.returncode, 0)
                    self.assertFalse(target.exists())

    def test_value_only_local_comma_forgery_refuses_publication(self) -> None:
        changes = (
            (13, ("operation",), "integral-cast"),
            (13, ("parent",), 8),
            (14, ("reference",), "first@999"),
            (14, ("span", "end", "byte"), 999),
            (30, ("parent",), 20),
            (31, ("reference",), "external:getchar"),
            (37, ("type",), "u32"),
            (38, ("reference",), "first@999"),
            (39, ("operation",), "noop"),
            (40, ("parent",), 36),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "pure-local.c"
            _ = source.write_text(self.source(PURE_LOCAL_COMMA_BODY))
            normalized = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "pure-local-v1",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=20,
            )
            self.assertEqual(normalized.returncode, 0, normalized.stderr)
            original = cast("dict[str, object]", json.loads(normalized.stdout))
            for index, (node_id, path, value) in enumerate(changes):
                with self.subTest(node_id=node_id, path=path):
                    changed = copy.deepcopy(original)
                    node = next(
                        n
                        for n in cast(
                            "list[dict[str, object]]", changed["nodes"]
                        )
                        if n["id"] == node_id
                    )
                    field = node
                    for key in path[:-1]:
                        field = cast("dict[str, object]", field[key])
                    field[path[-1]] = value
                    target = Path(folder) / f"forged-value-{index}.malbolge"
                    result = subprocess.run(
                        [
                            str(ADAPTER),
                            "--layout-backend",
                            str(LAYOUT),
                            "--output",
                            str(target),
                            "--capsule",
                        ],
                        input=json.dumps(
                            changed, separators=(",", ":")
                        ).encode(),
                        capture_output=True,
                        check=False,
                        timeout=30,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(target.exists())

    def test_first_local_consumer_variants_preserve_input_order(self) -> None:
        cases = (
            ("    putchar(first), putchar(first);\n", (0, 0), 1),
            ("    putchar((putchar(first), getchar()));\n", (0, 1), 2),
            (
                (
                    "    putchar((putchar(first), getchar()));\n"
                    "    putchar(getchar());\n"
                ),
                (0, 1, 2),
                3,
            ),
            (
                (
                    "    int second = getchar();\n"
                    "    putchar((putchar(second), putchar(second)));\n"
                ),
                (1, 1, 1),
                2,
            ),
            ("", (), 1),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            sample = b"\xff\x00\x83"

            def run_case(
                item: tuple[int, tuple[str, tuple[int, ...], int]],
            ) -> tuple[
                subprocess.CompletedProcess[bytes],
                subprocess.CompletedProcess[bytes] | None,
            ]:
                index, (tail, _, _) = item
                source = Path(folder) / f"first-{index}.c"
                target = Path(folder) / f"first-{index}.malbolge"
                _ = source.write_text(
                    self.source("    int first = getchar();\n" + tail)
                )
                compiled = self.compile(source, target)
                guest = (
                    self.vm(target, sample)
                    if compiled.returncode == 0
                    else None
                )
                return compiled, guest

            # Independent output paths make a bounded parallel matrix safe.
            with ThreadPoolExecutor(max_workers=3) as executor:
                results = executor.map(run_case, enumerate(cases))
                for index, (
                    (tail, positions, reads),
                    (compiled, guest),
                ) in enumerate(zip(cases, results, strict=True)):
                    with self.subTest(tail=tail):
                        target = Path(folder) / f"first-{index}.malbolge"
                        published = guest_or_explicit_eof_refusal(
                            self,
                            compiled,
                            target,
                            expected_outputs=indexed_echo_oracles(
                                positions, (sample,)
                            ),
                        )
                        if not positions:
                            self.assertTrue(
                                published, "unused input must remain executable"
                            )
                        if not published:
                            continue
                        self.assertIsNotNone(guest)
                        assert guest is not None
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, bytes(sample[i] for i in positions)
                        )
                        self.assertEqual(
                            guest.stderr,
                            (
                                "malbolge-steps-v1:"
                                f"{reads + len(positions) + 1}\n"
                            ).encode(),
                        )

    def test_first_local_consumer_rejects_stale_or_unproved_c(self) -> None:
        tails = (
            "    getchar();\n    putchar(first);\n",
            "    int second = getchar();\n    putchar(first);\n",
            (
                "    putchar((putchar(first), getchar()));\n    "
                "putchar(first);\n"
            ),
            "    putchar(first + 1);\n",
            "    putchar((putchar(first), putchar(first + 1)));\n",
            "    putchar((putchar(first), (putchar(first))));\n",
            "    first = getchar();\n    putchar(first);\n",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, tail in enumerate(tails):
                with self.subTest(tail=tail):
                    source = Path(folder) / f"unsupported-{index}.c"
                    target = Path(folder) / f"unsupported-{index}.malbolge"
                    _ = source.write_text(
                        self.source("    int first = getchar();\n" + tail)
                    )
                    compiled = self.compile(source, target)
                    self.assertNotEqual(compiled.returncode, 0)
                    self.assertFalse(target.exists())

    def test_forged_first_local_comma_ast_refuses_publication(self) -> None:
        changes = (
            (3, ("parent",), 1),
            (4, ("reference",), "first@999"),
            (5, ("reference",), "external:putchar"),
            (6, ("operation",), "lvalue-to-rvalue"),
            (7, ("parent",), 3),
            (8, ("parent",), 3),
            (11, ("type",), "u32"),
            (12, ("operation",), "+"),
            (17, ("reference",), "second@166"),
            (23, ("parent",), 8),
            (37, ("parent",), 23),
            (38, ("storage_duration",), "static"),
            (51, ("reference",), "first@47"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "first-comma.c"
            _ = source.write_text(self.source(FIRST_COMMA_BODY))
            normalized = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "first-comma-v1",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=20,
            )
            self.assertEqual(normalized.returncode, 0, normalized.stderr)
            original = cast("dict[str, object]", json.loads(normalized.stdout))
            for index, (node_id, path, value) in enumerate(changes):
                with self.subTest(node_id=node_id, path=path):
                    changed = copy.deepcopy(original)
                    node = next(
                        n
                        for n in cast(
                            "list[dict[str, object]]", changed["nodes"]
                        )
                        if n["id"] == node_id
                    )
                    field = node
                    for key in path[:-1]:
                        field = cast("dict[str, object]", field[key])
                    field[path[-1]] = value
                    target = Path(folder) / f"forged-first-{index}.malbolge"
                    result = subprocess.run(
                        [
                            str(ADAPTER),
                            "--layout-backend",
                            str(LAYOUT),
                            "--output",
                            str(target),
                            "--capsule",
                        ],
                        input=json.dumps(
                            changed, separators=(",", ":")
                        ).encode(),
                        capture_output=True,
                        check=False,
                        timeout=30,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(target.exists())

    def test_input_before_stale_local_in_one_comma_refuses_target(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "stale-in-comma.c"
            target = Path(folder) / "stale-in-comma.malbolge"
            body = (
                "    int first = getchar();\n"
                "    putchar(first);\n"
                "    putchar((getchar(), putchar(first)));\n"
            )
            _ = source.write_text(self.source(body))
            compiled = self.compile(source, target)
            self.assertNotEqual(compiled.returncode, 0)
            self.assertFalse(target.exists())

    def test_forged_local_comma_ancestry_refuses_publication(self) -> None:
        changes = (
            (13, ("parent",), 17),
            (16, ("span", "end", "byte"), 1),
            (17, ("operation",), "+"),
            (18, ("parent",), 2),
            (18, ("span", "begin", "column"), 0),
            (21, ("operation",), "integral-cast"),
            (22, ("reference",), "second@161"),
            (23, ("span", "end", "byte"), 999),
            (26, ("parent",), 17),
            (27, ("reference",), "first@999"),
            (43, ("reference",), "external:getchar"),
            (47, ("type",), "u32"),
            (52, ("parent",), 47),
            (57, ("reference",), "first@47"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "original.c"
            _ = source.write_text(self.source(BODY))
            normalized = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "local-comma-v1",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=20,
            )
            self.assertEqual(normalized.returncode, 0, normalized.stderr)
            original = cast("dict[str, object]", json.loads(normalized.stdout))
            for index, (node_id, path, value) in enumerate(changes):
                with self.subTest(node_id=node_id, path=path):
                    changed = copy.deepcopy(original)
                    node = next(
                        n
                        for n in cast(
                            "list[dict[str, object]]", changed["nodes"]
                        )
                        if n["id"] == node_id
                    )
                    field = node
                    for key in path[:-1]:
                        field = cast("dict[str, object]", field[key])
                    field[path[-1]] = value
                    target = Path(folder) / f"forged-{index}.malbolge"
                    result = subprocess.run(
                        [
                            str(ADAPTER),
                            "--layout-backend",
                            str(LAYOUT),
                            "--output",
                            str(target),
                            "--capsule",
                        ],
                        input=json.dumps(
                            changed, separators=(",", ":")
                        ).encode(),
                        capture_output=True,
                        check=False,
                        timeout=30,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(target.exists())

    def test_stale_local_after_new_input_refuses_target(self) -> None:
        body = (
            "    int first = getchar();\n"
            "    putchar(first);\n"
            "    int second = getchar();\n"
            "    putchar(second);\n"
            "    putchar((putchar(first), putchar(second)));\n"
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "stale.c"
            target = Path(folder) / "stale.malbolge"
            _ = source.write_text(self.source(body))
            compiled = self.compile(source, target)
            self.assertNotEqual(compiled.returncode, 0)
            self.assertFalse(target.exists())


if __name__ == "__main__":
    _ = unittest.main()
