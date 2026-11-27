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
#   - Source-C local inputs composed with nested putchar returns.
# - Must-Not:
#   - Substitute host output for VM execution or assume EOF semantics.
# - Allows:
#   - Inputs: pinned Clang JSON, isolated guest binaries and byte streams.
#   - Outputs: independent runtime I/O oracles and closed refusals.
#   - Side effects: temporary compiler/VM fixtures only.
# - Split-When:
#   - General dynamic guest C call/dataflow owns this behavior.
# - Merge-When:
#   - Full source-C I/O trace regression subsumes composed calls.
# - Summary:
#   - Putchar return values must preserve the latest successful input.

"""Verify nested C byte returns, including true EOF, or explicit refusal."""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
from typing import cast
from typing import final
from typing import override
import unittest

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
FRONTEND_DIR = ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin"
FRONTEND = FRONTEND_DIR / "malbolge-c-frontend"
ADAPTER = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT = ROOT / ".cache/rust/target/debug/malbolge_layout"
VM = ROOT / ".cache/rust/target/debug/malbolge"
CLANG = ROOT / ".dependencies/llvm/22.1.8/bin/clang"
INCLUDE = ROOT / "src/runtime/guest-c-library/contract/include"
RESOURCE = ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"


@final
class ComposedCByteEchoPipelineTests(unittest.TestCase):
    @override
    def setUp(self) -> None:
        if not all(
            path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM, CLANG)
        ):
            self.skipTest("pinned compiler and VM executables are not built")

    @staticmethod
    def source(body: str) -> str:
        return "#include <stdio.h>\nvoid emit(void) {\n" + body + "}\n"

    @staticmethod
    def build(source: Path, target: Path) -> subprocess.CompletedProcess[bytes]:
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
                "composed-byte-return-v1",
                str(source),
            ],
            capture_output=True,
            check=False,
            timeout=20,
        )
        if result.returncode != 0:
            raise AssertionError(result.stderr)
        return cast("dict[str, object]", json.loads(result.stdout))

    @staticmethod
    def _expected_stream(data: bytes, repeats: tuple[int, ...]) -> bytes:
        # C getchar returns signed -1 after exhaustion; putchar converts
        # that to unsigned char 255 before returning the successful byte.
        padded = data[: len(repeats)].ljust(len(repeats), b"\xff")
        return bytes(
            byte
            for byte, count in zip(padded, repeats, strict=True)
            for _ in range(count)
        )

    def _check_native(
        self, source: Path, repeats: tuple[int, ...], samples: list[bytes]
    ) -> None:
        wrapper = source.with_suffix(".entry.c")
        _ = wrapper.write_text(
            f'#include "{source.name}"\n'
            + "int main(void) { emit(); return 0; }\n",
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
            assert compiled.returncode == 0, compiled.stderr
            for data in samples:
                with self.subTest(native=optimization, stream=data):
                    observed = subprocess.run(
                        [str(native)],
                        input=data,
                        capture_output=True,
                        check=False,
                        timeout=10,
                    )
                    assert observed.returncode == 0, observed.stderr
                    assert observed.stdout == self._expected_stream(
                        data, repeats
                    )

    def _check_publication(
        self,
        source: Path,
        target: Path,
        *,
        repeats: tuple[int, ...],
        samples: list[bytes],
    ) -> None:
        self._check_native(source, repeats, samples)
        built = self.build(source, target)
        if built.returncode != 0:
            # A successful-byte trace is not a source-C program at EOF.
            # Until a genuine signed conversion is linked, the compiler
            # must refuse before the backend publishes an artifact.
            assert b"normalized frontend rejected: Unsupported" in built.stderr
            assert not target.exists()
            return
        assert target.is_file()

        def run_guest(data: bytes) -> subprocess.CompletedProcess[bytes]:
            return subprocess.run(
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
                timeout=40,
            )

        # Successful publication must now include exhausted and partial
        # input, not just the old successful-byte-only guest witness.
        with ThreadPoolExecutor(max_workers=7) as executor:
            for data, guest in zip(
                samples, executor.map(run_guest, samples), strict=True
            ):
                with self.subTest(guest=data):
                    assert guest.returncode == 0, guest.stderr
                    assert guest.stdout == self._expected_stream(data, repeats)
                    self.assertRegex(
                        guest.stderr, rb"^malbolge-steps-v1:[0-9]+\n$"
                    )

    def test_mixed_local_nested_and_direct_nested_include_eof(self) -> None:
        cases = (
            (
                (
                    "    int first = getchar();\n"
                    "    putchar(putchar(first));\n"
                    "    putchar(first);\n"
                    "    putchar(putchar(getchar()));\n"
                    "    int second = getchar();\n"
                    "    putchar(putchar(putchar(second)));\n"
                    "    putchar(second);\n"
                ),
                (3, 2, 4),
            ),
            (
                (
                    "    putchar(putchar(getchar()));\n"
                    "    int z = getchar();\n"
                    "    putchar(putchar(z));\n"
                    "    putchar(putchar(z));\n"
                ),
                (2, 4),
            ),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, (body, repeats) in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"composed-{index}.c"
                    target = Path(folder) / f"composed-{index}.malbolge"
                    _ = source.write_text(self.source(body), encoding="utf-8")
                    seeded = random.Random(0xC0A5E + index)
                    samples = [
                        b"",
                        *[
                            b"\x00\xff\x80"[:width]
                            for width in range(1, len(repeats))
                        ],
                        b"\x00\xff\x80"[: len(repeats)],
                        b"A\n\xfe"[: len(repeats)],
                        b"ABCZ",
                    ]
                    for _ in range(12):
                        samples.append(
                            bytes(seeded.getrandbits(8) for _ in repeats)
                        )
                    self._check_publication(
                        source, target, repeats=repeats, samples=samples
                    )

    def test_sixteen_nested_outputs_include_signed_eof(self) -> None:
        body = (
            "    int x = getchar();\n    "
            + "putchar(" * 16
            + "x"
            + ")" * 16
            + ";\n"
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "deep-local.c"
            target = Path(folder) / "deep-local.malbolge"
            _ = source.write_text(self.source(body), encoding="utf-8")
            self._check_publication(
                source,
                target,
                repeats=(16,),
                samples=[b"", b"\x00", b"\xff", b"\x80Z"],
            )

    def test_rejected_source_never_publishes_guest(self) -> None:
        excessive_depth = "    int x = getchar();\n    "
        excessive_depth += "putchar(" * 17 + "x" + ")" * 17 + ";\n"
        cases = (
            "    int x = getchar();\n    putchar(putchar(x + 1));\n",
            (
                "    int x = getchar();\n    putchar(putchar(x));\n"
                "    int y = getchar();\n    putchar(putchar(x));\n"
            ),
            "    int x = getchar();\n    x = 7;\n    putchar(putchar(x));\n",
            "    int x = getchar();\n    putchar(putchar((unsigned)x));\n",
            (
                "    int x = getchar();\n    putchar(putchar(x));\n"
                "    putchar(putchar(EOF));\n"
            ),
            excessive_depth,
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            for index, body in enumerate(cases):
                with self.subTest(index=index):
                    source = Path(folder) / f"invalid-{index}.c"
                    target = Path(folder) / f"invalid-{index}.malbolge"
                    _ = source.write_text(self.source(body), encoding="utf-8")
                    result = self.build(source, target)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(target.exists())

    def test_forged_local_nested_call_proofs_reject(self) -> None:
        body = "    int x = getchar();\n    putchar(putchar(putchar(x)));\n"
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as folder:
            source = Path(folder) / "forged-base.c"
            _ = source.write_text(self.source(body), encoding="utf-8")
            original = self.normalized(source)
            changes = (
                (8, ("parent",), 1),
                (11, ("parent",), 2),
                (14, ("parent",), 2),
                (17, ("parent",), 8),
                (18, ("reference",), "x@999"),
                (8, ("span", "end", "column"), 99),
                (11, ("span", "begin", "byte"), 0),
                (14, ("span", "end", "byte"), 999),
                (17, ("span", "begin", "column"), 100),
                (18, ("span", "end", "column"), 999),
                (9, ("operation",), "integral-cast"),
                (15, ("reference",), "external:getchar"),
                (17, ("operation",), "integral-cast"),
                (14, ("type",), "u32"),
            )
            for index, (node_id, path, value) in enumerate(changes):
                with self.subTest(index=index):
                    forged = copy.deepcopy(original)
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    node = next(n for n in nodes if n["id"] == node_id)
                    field = node
                    for name in path[:-1]:
                        field = cast("dict[str, object]", field[name])
                    field[path[-1]] = value
                    target = Path(folder) / f"forged-{index}.malbolge"
                    forged_json = json.dumps(forged, separators=(",", ":"))
                    forged_bytes = forged_json.encode()
                    result = subprocess.run(
                        [
                            str(ADAPTER),
                            "--layout-backend",
                            str(LAYOUT),
                            "--output",
                            str(target),
                            "--capsule",
                        ],
                        input=forged_bytes,
                        capture_output=True,
                        check=False,
                        timeout=30,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(target.exists())


if __name__ == "__main__":
    _ = unittest.main()
