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
#   - Real C compilation to unframed current-profile guest VM execution.
# - Must-Not:
#   - Substitute a host C run or infer raw profile identity from source bytes.
# - Allows:
#   - Inputs: pinned Clang, verified compiler stages, raw and capsule modes.
#   - Outputs: exact guest bytes and normative VM step receipts.
#   - Side effects: temporary project-local compiled C and guest files only.
# - Split-When:
#   - A general C runtime subsumes the bounded witnessed byte pairs.
# - Merge-When:
#   - One integration suite covers raw-profile public VM handoff.
# - Summary:
#   - C-to-raw and C-to-capsule builds execute the same guest effects.
# - Description:
#   - Verifies compiled raw output under explicit profile selection, not C.
# - Usage:
#   - MALBOLGE_RAW_PROFILE_BIN_ROOT=/path/to/debug python3.14 -B -m unittest
#     tests.test_c2malbolge_raw_profile -v
# - Defaults:
#   - Skip only when the pinned native toolchain is unavailable.

"""Source C -> verified raw Malbolge -> explicitly selected public guest VM."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import final
from typing import override
import unittest

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
FRONTEND = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
GUEST_INCLUDE = ROOT / "src/runtime/guest-c-library/contract/include"
RESOURCE = ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"
BIN_ROOT = Path(
    os.environ.get(
        "MALBOLGE_RAW_PROFILE_BIN_ROOT", str(ROOT / ".cache/rust/target/debug")
    )
)
ADAPTER = BIN_ROOT / "c2malbolge_json"
LAYOUT = BIN_ROOT / "malbolge_layout"
VM = BIN_ROOT / "malbolge"
EXAMPLE_Q = ROOT / "src/interface/command-line/composition/examples/emit-qp.c"
EXAMPLE_ZPH = (
    ROOT / "src/interface/command-line/composition/examples/emit-zph.c"
)
EXAMPLE_T4 = ROOT / "src/interface/command-line/composition/examples/emit-t4.c"
EXAMPLE_QESC79 = ROOT / "docs/technical/examples/corpus/emit-qesc79.c"
EXAMPLE_QOP6 = ROOT / "docs/technical/examples/corpus/emit-qop6.c"
EXAMPLE_SEVEN = ROOT / "docs/technical/examples/corpus/emit-seven.c"
EXAMPLE_EIGHT = ROOT / "docs/technical/examples/corpus/emit-eight.c"
EXAMPLE_NINE = ROOT / "docs/technical/examples/corpus/emit-nine.c"
EXAMPLE_TEN = ROOT / "docs/technical/examples/corpus/emit-ten.c"
EXAMPLE_ELEVEN = ROOT / "docs/technical/examples/corpus/emit-eleven.c"
EXAMPLE_TWELVE = ROOT / "docs/technical/examples/corpus/emit-twelve.c"


@final
class RawProfileNativePipelineTests(unittest.TestCase):
    @override
    def setUp(self) -> None:
        tools = (FRONTEND, ADAPTER, LAYOUT, VM)
        if (
            not GUEST_INCLUDE.is_dir()
            or not RESOURCE.is_dir()
            or any(
                not item.is_file() or not os.access(item, os.X_OK)
                for item in tools
            )
        ):
            if "MALBOLGE_RAW_PROFILE_BIN_ROOT" in os.environ:
                self.fail(
                    "explicit pinned frontend, layout or VM tools unavailable"
                )
            self.skipTest(
                "pinned Clang and compiled compiler/VM binaries required"
            )

    def compile_c(
        self, source: Path, output: Path, *, capsule: bool
    ) -> subprocess.CompletedProcess[bytes]:
        command = [
            sys.executable,
            "-B",
            str(DRIVER),
            "--frontend",
            str(FRONTEND),
            "--json-adapter",
            str(ADAPTER),
            "--layout-backend",
            str(LAYOUT),
            "--guest-include",
            str(GUEST_INCLUDE),
            "--resource-dir",
            str(RESOURCE),
            "--source-id",
            f"fixtures/{source.name}",
            "--output",
            str(output),
        ]
        if capsule:
            command.append("--capsule")
        command.append(str(source))
        return subprocess.run(
            command, capture_output=True, check=False, timeout=150
        )

    def run_guest(
        self, output: Path, *, raw: bool
    ) -> subprocess.CompletedProcess[bytes]:
        command = [str(VM), str(output), "--report-steps"]
        if raw:
            command.extend(["--raw-profile", "malbolge-2026"])
        return subprocess.run(
            command, capture_output=True, check=False, timeout=60
        )

    def test_source_bound_raw_matches_capsule_under_normative_vm(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory_name:
            directory = Path(directory_name)
            for name, source_text, expected, steps in (
                ("zero-z", "putchar(0); putchar('Z');", b"\x00Z", 5),
                ("checked-in-qp", None, b"Q.", 8),
                ("checked-in-zph", None, b"Z%H", 8),
                (
                    "q-period-o",
                    "putchar('Q'); putchar('.'); putchar('O');",
                    b"Q.O",
                    9,
                ),
                (
                    "y-hyphen-p",
                    "putchar('Y'); putchar('-'); putchar('P');",
                    b"Y-P",
                    10,
                ),
                (
                    "t-quote-o",
                    "putchar('T'); putchar(34); putchar('O');",
                    b'T"O',
                    12,
                ),
                (
                    "t-quote-q",
                    "putchar('T'); putchar(34); putchar('Q');",
                    b'T"Q',
                    14,
                ),
            ):
                with self.subTest(name=name):
                    source = directory / f"{name}.c"
                    if name == "checked-in-zph":
                        source = EXAMPLE_ZPH
                    elif source_text is None:
                        source = EXAMPLE_Q
                    else:
                        _ = source.write_text(
                            "#include <stdio.h>\nvoid emit(void) { "
                            + source_text
                            + " }\n",
                            encoding="ascii",
                        )
                    outputs: list[subprocess.CompletedProcess[bytes]] = []
                    for capsule in (False, True):
                        mode = "capsule" if capsule else "raw"
                        guest_file = directory / f"{name}-{mode}.malbolge"
                        built = self.compile_c(
                            source, guest_file, capsule=capsule
                        )
                        self.assertEqual(built.returncode, 0, built.stderr)
                        self.assertTrue(guest_file.is_file())
                        if not capsule:
                            self.assertTrue(
                                all(
                                    33 <= byte <= 126
                                    for byte in guest_file.read_bytes()
                                )
                            )
                        executed = self.run_guest(guest_file, raw=not capsule)
                        self.assertEqual(
                            executed.returncode, 0, executed.stderr
                        )
                        self.assertEqual(executed.stdout, expected)
                        self.assertEqual(
                            executed.stderr,
                            f"malbolge-steps-v1:{steps}\n".encode("ascii"),
                        )
                        outputs.append(executed)
                    self.assertEqual(outputs[0].stdout, outputs[1].stdout)
                    self.assertEqual(outputs[0].stderr, outputs[1].stderr)

    def test_four_distinct_guest_bytes_raw_match_capsule(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory_name:
            directory = Path(directory_name)
            outputs: list[subprocess.CompletedProcess[bytes]] = []
            for capsule in (False, True):
                mode = "capsule" if capsule else "raw"
                guest_file = directory / f"four-distinct-{mode}.malbolge"
                built = self.compile_c(EXAMPLE_T4, guest_file, capsule=capsule)
                self.assertEqual(built.returncode, 0, built.stderr)
                self.assertTrue(guest_file.is_file())
                if not capsule:
                    self.assertTrue(
                        all(
                            33 <= byte <= 126
                            for byte in guest_file.read_bytes()
                        )
                    )
                executed = self.run_guest(guest_file, raw=not capsule)
                self.assertEqual(executed.returncode, 0, executed.stderr)
                self.assertEqual(executed.stdout, b"T=4>")
                self.assertEqual(executed.stderr, b"malbolge-steps-v1:21\n")
                outputs.append(executed)
            self.assertEqual(outputs[0].stdout, outputs[1].stdout)
            self.assertEqual(outputs[0].stderr, outputs[1].stderr)

    def assert_raw_and_capsule_case(
        self,
        directory: Path,
        name: str,
        source: Path,
        expected: bytes,
        steps: int,
    ) -> None:
        outputs: list[subprocess.CompletedProcess[bytes]] = []
        for capsule in (False, True):
            mode = "capsule" if capsule else "raw"
            guest_file = directory / f"{name}-{mode}.malbolge"
            built = self.compile_c(source, guest_file, capsule=capsule)
            self.assertEqual(built.returncode, 0, built.stderr)
            self.assertTrue(guest_file.is_file())
            if not capsule:
                self.assertTrue(
                    all(33 <= byte <= 126 for byte in guest_file.read_bytes())
                )
            executed = self.run_guest(guest_file, raw=not capsule)
            self.assertEqual(executed.returncode, 0, executed.stderr)
            self.assertEqual(executed.stdout, expected)
            self.assertEqual(
                executed.stderr,
                f"malbolge-steps-v1:{steps}\n".encode("ascii"),
            )
            outputs.append(executed)
        self.assertEqual(outputs[0].stdout, outputs[1].stdout)
        self.assertEqual(outputs[0].stderr, outputs[1].stderr)

    def test_five_through_ten_binary_guest_bytes_raw_match_capsule(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory_name:
            directory = Path(directory_name)
            for name, source, expected, steps in (
                ("five-distinct", EXAMPLE_QESC79, b'Q"\x1b79', 23),
                ("six-distinct", EXAMPLE_QOP6, b"Q\x1cO\x1dP\x1b", 15),
                ("seven-distinct", EXAMPLE_SEVEN, b"6>5\x02T\x1f\x18", 21),
                ("eight-distinct", EXAMPLE_EIGHT, b"S \x17<6\x01R\x06", 21),
                (
                    "nine-distinct",
                    EXAMPLE_NINE,
                    b"T=\x8d\xd1\xc0\xb4\xbf\xd2\xa2",
                    21,
                ),
                (
                    "ten-distinct",
                    EXAMPLE_TEN,
                    b'Q"\xfd\xce\xa5\x98\xba\xb6\x87\xcb',
                    23,
                ),
            ):
                with self.subTest(name=name):
                    self.assert_raw_and_capsule_case(
                        directory, name, source, expected, steps
                    )

    def test_eleven_distinct_guest_bytes_raw_match_capsule(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory_name:
            self.assert_raw_and_capsule_case(
                Path(directory_name),
                "eleven-distinct",
                EXAMPLE_ELEVEN,
                b"P\x1d\x1a6\x05\xb4\xba\xb3\x84\xcf\x9e",
                24,
            )

    def test_twelve_distinct_guest_bytes_raw_match_capsule(self) -> None:
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as directory_name:
            self.assert_raw_and_capsule_case(
                Path(directory_name),
                "twelve-distinct",
                EXAMPLE_TWELVE,
                b"Q748\xfb\xce\x9f\x98\xb8\xb4\x83\xcd",
                27,
            )


if __name__ == "__main__":
    _ = unittest.main()
