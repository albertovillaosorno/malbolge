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
#   - Complete nested C putchar-return guest binary-I/O behavior and refusals.
# - Must-Not:
#   - Claim failed output semantics or host-emulated guest effects.
# - Allows:
#   - Inputs: pinned Clang JSON, canonical adapter and actual guest VM.
#   - Outputs: separately calculated byte-stream oracle and no-artifact rejects.
#   - Side effects: isolated temporary source files and subprocesses.
# - Split-When:
#   - General dynamic C call-return compilation covers these projections.
# - Merge-When:
#   - Source-C I/O semantic matrices subsume this expression grammar.
# - Summary:
#   - Each nested successful putchar returns the byte it just emitted.

"""Guest-execute nested putchar return forwarding with source-proven AST."""

from __future__ import annotations

import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import cast
from typing import final
from typing import override
import unittest

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
FRONTEND = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
ADAPTER = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT = ROOT / ".cache/rust/target/debug/malbolge_layout"
VM = ROOT / ".cache/rust/target/debug/malbolge"
CLANG = ROOT / ".dependencies/llvm/22.1.8/bin/clang"
INCLUDE = ROOT / "src/runtime/guest-c-library/contract/include"
RESOURCE = ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"


def c_source(depths: tuple[int, ...]) -> str:
    return (
        "#include <stdio.h>\nvoid emit(void) {\n"
        + "".join(
            "    " + "putchar(" * depth + "getchar()" + ")" * depth + ";\n"
            for depth in depths
        )
        + "}\n"
    )


@final
class NestedCByteEchoPipelineTests(unittest.TestCase):
    @override
    def setUp(self) -> None:
        if not all(
            path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM, CLANG)
        ):
            self.skipTest("pinned compiler and VM executables are not built")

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
            capture_output=True,
            check=False,
            timeout=100,
        )

    @staticmethod
    def normalized(source: Path) -> dict[str, object]:
        result = subprocess.run(
            [
                str(FRONTEND),
                "--guest-include",
                str(INCLUDE),
                "--resource-dir",
                str(RESOURCE),
                "--source-id",
                "nested-byte-return-v1",
                str(source),
            ],
            check=False,
            capture_output=True,
            timeout=20,
        )
        if result.returncode != 0:
            raise AssertionError(result.stderr)
        return cast("dict[str, object]", json.loads(result.stdout))

    @staticmethod
    def forged_compile(
        artifact: dict[str, object], target: Path, source: Path | None = None
    ) -> subprocess.CompletedProcess[bytes]:
        return subprocess.run(
            [
                str(ADAPTER),
                "--layout-backend",
                str(LAYOUT),
                "--output",
                str(target),
                "--capsule",
                *(["--source", str(source)] if source is not None else []),
            ],
            input=json.dumps(artifact, separators=(",", ":")).encode(),
            capture_output=True,
            check=False,
            timeout=30,
        )

    @staticmethod
    def expected(
        data: bytes,
        depths: tuple[int, ...],
        read_indices: tuple[int, ...] | None = None,
    ) -> bytes:
        indices = (
            read_indices if read_indices is not None else range(len(depths))
        )
        padded = (
            data[index] if index < len(data) else 255 for index in indices
        )
        return bytes(
            byte
            for byte, depth in zip(padded, depths, strict=True)
            for _ in range(depth)
        )

    def check_native(
        self,
        source: Path,
        depths: tuple[int, ...],
        samples: tuple[bytes, ...],
        read_indices: tuple[int, ...] | None = None,
    ) -> None:
        wrapper = source.with_suffix(".entry.c")
        main = "int main(void) { emit(); return 0; }\n"
        _ = wrapper.write_text(
            f'#include "{source.name}"\n{main}',
            encoding="utf-8",
        )
        env = os.environ.copy()
        env["LD_LIBRARY_PATH"] = str(ROOT / ".dependencies/llvm/22.1.8/lib")
        for optimization in ("-O0", "-O2"):
            native = source.with_suffix(f".native-{optimization[2:]}")
            compiled = subprocess.run(
                [
                    str(CLANG),
                    "-std=c23",
                    optimization,
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-fsanitize=undefined",
                    "-fno-sanitize-recover=all",
                    str(wrapper),
                    "-o",
                    str(native),
                ],
                capture_output=True,
                check=False,
                env=env,
                timeout=20,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            for data in samples:
                run = subprocess.run(
                    [str(native)],
                    input=data,
                    capture_output=True,
                    check=False,
                    timeout=10,
                )
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(
                    run.stdout, self.expected(data, depths, read_indices)
                )

    def test_nested_calls_emit_guest_runtime_values_in_c_evaluation_order(
        self,
    ) -> None:
        # The one-read converter handles every depth 1..16, including EOF.
        # Independent conversions use virgin operand pairs: first depth
        # 1..3 and subsequent depth 1..16, up to eight live clusters.
        cases: tuple[tuple[int, ...], ...] = (
            (1,),
            (2,),
            (16,),
            (1, 1),
            (2, 2),
            (3, 16),
            (4, 1),
            (1, 17),
            (3, 1, 2),
            (2, 4, 3, 1, 2),
            (1, 1, 1, 1, 1, 1, 1, 1),
            (1,) * 9,
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, depths in enumerate(cases):
                with self.subTest(depths=depths):
                    source = Path(folder) / f"nested-{index}.c"
                    target = Path(folder) / f"nested-{index}.malbolge"
                    _ = source.write_text(c_source(depths), encoding="utf-8")
                    samples = (
                        b"",
                        b"\x00",
                        b"\xff",
                        b"\x80",
                        bytes((0, 255, 128, 10, 65, 254)),
                        bytes((65, 10, 0, 255, 128, 1)),
                    )
                    self.check_native(source, depths, samples)
                    result = self.compile(source, target)
                    if len(depths) > 8 or (
                        len(depths) > 1
                        and (depths[0] > 3 or max(depths[1:]) > 16)
                    ):
                        self.assertNotEqual(result.returncode, 0)
                        self.assertIn(b"Unsupported", result.stderr)
                        self.assertFalse(target.exists())
                        continue
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertTrue(target.is_file())
                    self.assertTrue(depths)
                    if not depths:
                        self.fail("empty depth schedule")
                    steps = (
                        64 + depths[0]
                        if len(depths) == 1
                        else (
                            163
                            + depths[-1]
                            + sum(
                                66 * index + 51
                                for index in range(2, len(depths))
                            )
                        )
                    )
                    for data in samples:
                        vm = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                            ],
                            input=data,
                            check=False,
                            capture_output=True,
                            timeout=20,
                        )
                        self.assertEqual(vm.returncode, 0, vm.stderr)
                        self.assertEqual(vm.stdout, self.expected(data, depths))
                        self.assertEqual(
                            vm.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_signed_local_clusters_preserve_read_identity(self) -> None:
        cases = (
            (
                (1, 1),
                (
                    "    int current = getchar();\n"
                    "    putchar(current);\n"
                    "    current = getchar();\n"
                    "    putchar(current);\n"
                ),
            ),
            (
                (1, 2),
                (
                    "    int first = getchar();\n"
                    "    putchar(first);\n"
                    "    int second = getchar();\n"
                    "    putchar(putchar(second));\n"
                ),
            ),
            (
                (2, 2),
                (
                    "    int current = getchar();\n"
                    "    int saved = current;\n"
                    "    putchar(putchar(saved));\n"
                    "    current = getchar();\n"
                    "    saved = current;\n"
                    "    putchar((unsigned char)saved);\n"
                    "    putchar(current);\n"
                ),
            ),
            (
                (3, 16),
                (
                    "    int first = getchar();\n"
                    "    int saved = first;\n"
                    "    putchar(putchar(putchar((unsigned char)saved)));\n"
                    "    int second = getchar();\n"
                    "    first = second;\n"
                )
                + "    putchar(first);\n" * 16,
            ),
        )
        samples = (
            b"",
            b"\x00",
            b"\x80",
            b"\xff",
            b"\x00\xff",
            b"\x7f\x80",
            b"\xff\x00\x41",
            b"\x80\x7f\x00\xff",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (depths, body) in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"local-{index}.c"
                    target = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        "#include <stdio.h>\nvoid emit(void) {\n"
                        + body
                        + "}\n",
                        encoding="utf-8",
                    )
                    self.check_native(source, depths, samples)
                    compiled = self.compile(source, target)
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    self.assertTrue(target.is_file())
                    for data in samples:
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                                "--max-steps",
                                "1000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, self.expected(data, depths)
                        )
                        steps = 163 + depths[1]
                        self.assertEqual(
                            guest.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_two_saved_signed_reads_can_emit_in_any_order(self) -> None:
        cases = (
            ((1, 1), (1, 0), "    putchar(right);\n    putchar(left);\n", 383),
            (
                (1, 2, 1),
                (0, 1, 0),
                (
                    "    putchar(left);\n"
                    "    putchar(putchar((unsigned char)right));\n"
                    "    putchar(left);\n"
                ),
                833,
            ),
            (
                (1,) * 16,
                (0, 1) * 8,
                "    putchar(left);\n    putchar(right);\n" * 8,
                3764,
            ),
        )
        samples = (
            b"",
            b"\x00",
            b"\xff",
            b"\x80",
            b"\x00\xff",
            b"\xff\x00",
            b"\x80\x7f",
            b"\x80\x00\x2a",
        )
        header = (
            "#include <stdio.h>\nvoid emit(void) {\n"
            "    int left = getchar();\n"
            "    int right = getchar();\n"
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (depths, reads, body, steps) in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"saved-{index}.c"
                    target = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        header + body + "}\n",
                        encoding="utf-8",
                    )
                    self.check_native(source, depths, samples, reads)
                    compiled = self.compile(source, target)
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    for data in samples:
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                                "--max-steps",
                                "100000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, self.expected(data, depths, reads)
                        )
                        self.assertEqual(
                            guest.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_retained_signed_reads_with_fixed_slot_discards(self) -> None:
        cases = (
            (
                (
                    "int first = getchar();\n"
                    "getchar();\n"
                    "int second = getchar();\n"
                    "putchar(second);\n"
                    "putchar(first);\n"
                ),
                (1, 1),
                (2, 0),
                383,
            ),
            (
                "getchar();\n" * 10
                + "int first = getchar();\n"
                + "putchar(first);\n" * 3
                + "getchar();\n" * 6
                + "int second = getchar();\n"
                + "putchar(second);\nputchar(first);\n",
                (1,) * 5,
                (10, 10, 10, 17, 10),
                383,
            ),
            (
                (
                    "getchar();\n"
                    "int first = getchar();\n"
                    "putchar(first);\n"
                    "getchar();\n"
                    "int second = getchar();\n"
                    "putchar(second);\n"
                    "putchar(first);\n"
                    "int third = getchar();\n"
                    "putchar(putchar((unsigned char)second));\n"
                    "putchar(third);\n"
                    "putchar(first);\n"
                ),
                (1, 1, 1, 2, 1, 1),
                (1, 3, 1, 3, 4, 1),
                1628,
            ),
        )
        pattern = bytes((0, 255, 128, 127, 1, 254, 42, 17, 90)) * 3
        samples = tuple(pattern[:length] for length in range(20))
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (body, depths, reads, steps) in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"retained-discard-{index}.c"
                    target = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        "#include <stdio.h>\nvoid emit(void) {\n"
                        + body
                        + "}\n",
                        encoding="utf-8",
                    )
                    self.check_native(source, depths, samples, reads)
                    compiled = self.compile(source, target)
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    for data in samples:
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                                "--max-steps",
                                "100000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, self.expected(data, depths, reads)
                        )
                        self.assertEqual(
                            guest.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_interleaved_retained_signed_reads(self) -> None:
        interleaved = (
            "    int first = getchar();\n"
            "    putchar(first);\n"
            "    int second = getchar();\n"
            "    putchar(second);\n"
            "    putchar(first);\n"
            "    int third = getchar();\n"
            "    putchar(putchar((unsigned char)second));\n"
            "    putchar(third);\n"
            "    putchar(first);\n"
        )
        eight = "".join(
            f"    int value{i} = getchar();\n" for i in range(8)
        ) + "".join(f"    putchar(value{i});\n" for i in reversed(range(8)))
        boundary = (
            "    int value0 = getchar();\n"
            + "    putchar(value0);\n" * 3
            + "".join(f"    int value{i} = getchar();\n" for i in range(1, 8))
            + "    putchar(value7);\n" * 6
            + "".join(f"    putchar(value{i});\n" for i in reversed(range(7)))
        )
        cases = (
            (interleaved, (1, 1, 1, 2, 1, 1), (0, 1, 0, 1, 2, 0), 1628),
            (eight, (1,) * 8, tuple(reversed(range(8))), 8573),
            (
                boundary,
                (1,) * 16,
                (0,) * 3 + (7,) * 6 + tuple(reversed(range(7))),
                8579,
            ),
        )
        pattern = bytes.fromhex("00ff807f01fe2a115a")
        samples = tuple(pattern[:length] for length in range(len(pattern) + 1))
        samples += (pattern[::-1], b"\x80")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (body, depths, reads, steps) in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"retained-{index}.c"
                    target = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        "#include <stdio.h>\nvoid emit(void) {\n"
                        + body
                        + "}\n",
                        encoding="utf-8",
                    )
                    self.check_native(source, depths, samples, reads)
                    compiled = self.compile(source, target)
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    for data in samples:
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                                "--max-steps",
                                "100000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, self.expected(data, depths, reads)
                        )
                        self.assertEqual(
                            guest.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_signed_clusters_preserve_discard_schedule(self) -> None:
        discard = "    getchar();\n"
        first = "    int current = getchar();\n    putchar(current);\n"
        second = "    current = getchar();\n    putchar(current);\n"
        direct_first = "    putchar(putchar(getchar()));\n"
        direct_second = "    putchar(getchar());\n"
        cases = (
            (
                (2, 1),
                (1, 1, 1),
                discard + direct_first + discard + direct_second + discard,
            ),
            (
                (2, 1),
                (10, 6, 0),
                discard * 10 + direct_first + discard * 6 + direct_second,
            ),
            ((1, 1), (1, 1, 1), discard + first + discard + second + discard),
            (
                (2, 2),
                (1, 1, 1),
                discard
                + direct_first
                + discard
                + "    int current = getchar();\n"
                + "    int saved = current;\n"
                + "    putchar(putchar((unsigned char)saved));\n"
                + discard,
            ),
            (
                (1, 2),
                (0, 1, 0),
                first + discard + direct_first,
            ),
            (
                (3, 16),
                (10, 6, 0),
                discard * 10
                + "    putchar(putchar(putchar(getchar())));\n"
                + discard * 6
                + first
                + "    putchar(current);\n" * 15,
            ),
            (
                (3, 16),
                (0, 0, 16),
                first
                + "    putchar(putchar(current));\n"
                + "    "
                + "putchar(" * 16
                + "getchar()"
                + ")" * 16
                + ";\n"
                + discard * 16,
            ),
            (
                (3, 16),
                (10, 6, 0),
                discard * 10
                + first
                + "    putchar(putchar(current));\n"
                + discard * 6
                + second
                + "    putchar(current);\n" * 15,
            ),
            ((1, 1), (0, 0, 16), first + second + discard * 16),
            (
                (1, 2),
                (0, 2, 0),
                first
                + "    current = getchar();\n"
                + discard
                + second
                + "    putchar((unsigned char)current);\n",
            ),
            ((2,), (1, 0, 1), discard + direct_first + discard),
            ((1,), (0, 0, 15), direct_second + discard * 15),
            (
                (3,),
                (10, 0, 3),
                discard * 10
                + "    putchar(putchar(putchar(getchar())));\n"
                + discard * 3,
            ),
            (
                (4,),
                (0, 0, 12),
                first
                + "    putchar(putchar(putchar(current)));\n"
                + "    current = getchar();\n" * 12,
            ),
            (
                (1, 2),
                (0, 0, 2),
                first
                + "    current = getchar();\n"
                + "    putchar(putchar(current));\n"
                + "    current = getchar();\n"
                + discard,
            ),
            (
                (1, 1),
                (0, 0, 16),
                first + second + "    current = getchar();\n" * 16,
            ),
        )
        samples = (
            b"",
            b"\x00",
            b"\x80",
            b"\xff",
            b"\x00\xff",
            bytes(range(40)),
            bytes(range(255, 215, -1)),
            b"\x80" * 40,
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (depths, schedule, body) in enumerate(cases):
                with self.subTest(index=index):
                    leading, between, trailing = schedule
                    indices = (leading, leading + between + 1)[: len(depths)]
                    source = Path(folder) / f"discard-{index}.c"
                    target = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        "#include <stdio.h>\nvoid emit(void) {\n"
                        + body
                        + "}\n",
                        encoding="utf-8",
                    )
                    self.check_native(source, depths, samples, indices)
                    compiled = self.compile(source, target)
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    self.assertTrue(target.is_file())
                    for data in samples:
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                                "--max-steps",
                                "1000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, self.expected(data, depths, indices)
                        )
                        steps = (
                            64 + depths[0] + trailing
                            if len(depths) == 1
                            else 163 + depths[1] + trailing
                        )
                        self.assertEqual(
                            guest.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_parametric_clusters_preserve_local_and_discard_effects(
        self,
    ) -> None:
        """Actual complete C sources use three and four independent reads."""
        discard = "    getchar();\n"
        first = (
            "    int current = getchar();\n"
            "    int saved = current;\n"
            "    putchar(putchar(saved));\n"
        )
        refresh = (
            "    current = getchar();\n"
            "    saved = current;\n"
            "    putchar((unsigned char)saved);\n"
        )
        two = "    putchar(putchar(getchar()));\n"
        cases = (
            ((2, 1, 2), (0, 2, 3), 348, first + discard + refresh + two),
            (
                (2, 1, 2, 1),
                (2, 4, 7, 8),
                598,
                discard * 2
                + first
                + discard
                + refresh
                + discard * 2
                + two
                + "    putchar(getchar());\n"
                + discard * 2,
            ),
        )
        samples = (
            b"",
            b"\x00",
            b"\x80",
            b"\xff",
            b"\x80\x53\x00\xff",
            bytes(range(24)),
            bytes(range(255, 231, -1)),
            b"\x80" * 24,
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (depths, indices, steps, body) in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"cluster-{index}.c"
                    target = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        "#include <stdio.h>\nvoid emit(void) {\n"
                        + body
                        + "}\n",
                        encoding="utf-8",
                    )
                    self.check_native(source, depths, samples, indices)
                    compiled = self.compile(source, target)
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    for data in samples:
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--report-steps",
                                "--max-steps",
                                "100000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(
                            guest.stdout, self.expected(data, depths, indices)
                        )
                        self.assertEqual(
                            guest.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode(),
                        )

    def test_source_effect_mutations_never_publish(self) -> None:
        discard = "    getchar();\n"
        direct = "    putchar(getchar());\n"
        first = "    int current = getchar();\n    putchar(current);\n"
        second = "    current = getchar();\n    putchar(current);\n"
        bad_sources = (
            discard * 11 + direct * 2,
            direct + discard * 7 + direct,
            direct * 2 + discard * 17,
            discard * 10 + direct + discard * 6 + direct + discard,
            first + direct + "    putchar(current);\n",
            direct
            + "    int current = getchar();\n    putchar(current);\n"
            + direct * 7,
            "    int current = getchar();\n"
            + "    putchar(current);\n" * 4
            + direct,
            direct * 8
            + "    int current = getchar();\n    putchar(current);\n",
            discard * 11
            + direct
            + "    int current = getchar();\n    putchar(current);\n",
            direct
            + discard * 7
            + "    int current = getchar();\n    putchar(current);\n",
            "    putchar(putchar(getchar() + 1));\n",
            "    putchar(putchar(1));\n",
            direct + discard * 16,
            discard * 11 + direct,
            first + "    current = getchar();\n" * 16,
            first + second + "    current = getchar();\n" * 17,
            first
            + "    current = getchar();\n" * 8
            + "    putchar(current);\n",
            "    putchar(putchar(getchar()));\n    putchar(0);\n",
            "    if (1) putchar(putchar(getchar()));\n",
            "    int value = getchar();\n    putchar(putchar(value + 1));\n",
            "    putchar(putchar(getchar()));\n    putchar(putchar(EOF));\n",
            "    " + "putchar(" * 17 + "getchar()" + ")" * 17 + ";\n",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, body in enumerate(bad_sources):
                with self.subTest(index=index):
                    source = Path(folder) / f"bad-{index}.c"
                    target = Path(folder) / f"bad-{index}.malbolge"
                    _ = source.write_text(
                        "#include <stdio.h>\nvoid emit(void) {\n"
                        + body
                        + "}\n",
                        encoding="utf-8",
                    )
                    built = self.compile(source, target)
                    self.assertNotEqual(built.returncode, 0)
                    self.assertFalse(target.exists())

    def test_double_echo_requires_both_original_effects(self) -> None:
        """The two signed chains cannot be omitted, overlapped or forged."""
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "double.c"
            target = Path(folder) / "double.malbolge"
            _ = source.write_text(c_source((1, 2)), encoding="utf-8")
            normalized = self.normalized(source)
            refused = self.forged_compile(normalized, target)
            self.assertNotEqual(refused.returncode, 0)
            self.assertFalse(target.exists())
            for node_id, key, value in (
                (9, "parent", 3),
                (12, "parent", 2),
                (15, "reference", "external:putchar"),
                (16, "operation", "integral-cast"),
            ):
                with self.subTest(node=node_id, key=key):
                    forged = copy.deepcopy(normalized)
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    node = next(node for node in nodes if node["id"] == node_id)
                    node[key] = value
                    refused = self.forged_compile(forged, target, source)
                    self.assertNotEqual(refused.returncode, 0)
                    self.assertFalse(target.exists())
            forged = copy.deepcopy(normalized)
            nodes = cast("list[dict[str, object]]", forged["nodes"])
            forged["nodes"] = nodes[:8]
            refused = self.forged_compile(forged, target, source)
            self.assertNotEqual(refused.returncode, 0)
            self.assertFalse(target.exists())

    def test_forged_nested_ancestry_and_source_spans_reject(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "nested-base.c"
            _ = source.write_text(c_source((3,)), encoding="utf-8")
            normalized = self.normalized(source)
            changes = (
                (3, ("parent",), 1),
                (6, ("parent",), 2),
                (9, ("parent",), 3),
                (12, ("parent",), 5),
                (3, ("reference",), "external:getchar"),
                (6, ("reference",), "external:getchar"),
                (9, ("reference",), "external:getchar"),
                (12, ("reference",), "external:putchar"),
                (3, ("span", "end", "column"), 99),
                (6, ("span", "end", "byte"), 99),
                (9, ("span", "begin", "column"), 99),
                (12, ("span", "begin", "byte"), 99),
                (12, ("type",), "u32"),
                (4, ("operation",), "integral-cast"),
                (5, ("reference",), "external:getchar"),
                (3, ("constant_integer",), "1"),
            )
            for index, (node_id, path, value) in enumerate(changes):
                with self.subTest(index=index):
                    forged = copy.deepcopy(normalized)
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    node = next(node for node in nodes if node["id"] == node_id)
                    target_value = node
                    for part in path[:-1]:
                        target_value = cast(
                            "dict[str, object]", target_value[part]
                        )
                    target_value[path[-1]] = value
                    target = Path(folder) / f"forged-{index}.malbolge"
                    for witness in (None, source):
                        result = self.forged_compile(forged, target, witness)
                        self.assertNotEqual(result.returncode, 0)
                        self.assertFalse(target.exists())


if __name__ == "__main__":
    _ = unittest.main()
