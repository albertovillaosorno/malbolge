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
#   - Source-C signed EOF-to-unsigned-char output parity at guest publication.
# - Must-Not:
#   - Admit byte-only EOF surrogates or pass on a compiler timeout.
# - Allows:
#   - Inputs: one frozen C23 read/write program and four finite byte streams.
#   - Outputs: independent Clang/guest parity or typed unsupported refusal.
#   - Side effects: bounded subprocesses and isolated temporary artifacts.
# - Split-When:
#   - Source-C EOF-dependent output becomes generally executable.
# - Merge-When:
#   - The P2 EOF-checksum gate proves this full conversion path.
# - Summary:
#   - EOF must not accidentally become the Malbolge profile's low byte.

"""A real guest may implement C putchar(getchar()) or refuse it, never lie."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import Final
from typing import final
import unittest

ROOT: Final = Path(__file__).resolve().parents[1]
DRIVER: Final = (
    ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
)
CLANG: Final = ROOT / ".dependencies/llvm/22.1.8/jig-bin/clang.bin"
FRONTEND: Final = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
ADAPTER: Final = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT: Final = ROOT / ".cache/rust/target/debug/malbolge_layout"
VM: Final = ROOT / ".cache/rust/target/debug/malbolge"
SOURCE: Final = "#include <stdio.h>\nvoid emit(void) { putchar(getchar()); }\n"
VECTORS: Final = (
    ("eof", b"", b"\xff"),
    ("nul", b"\x00", b"\x00"),
    ("ascii", b"A", b"A"),
    ("high-byte", b"\xff", b"\xff"),
)


@final
class GetcharEofPublicationTests(unittest.TestCase):
    def test_independent_native_eof_oracles(self) -> None:
        if not CLANG.is_file():
            self.skipTest("pinned Clang required")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            directory = Path(raw)
            source = directory / "getchar.c"
            _ = source.write_text(SOURCE, encoding="utf-8")
            wrapper = directory / "main.c"
            _ = wrapper.write_text(
                '#include "getchar.c"\nint main(void) { emit(); return 0; }\n',
                encoding="utf-8",
            )
            env = os.environ.copy()
            llvm_lib = str(ROOT / ".dependencies/llvm/22.1.8/lib")
            env["LD_LIBRARY_PATH"] = os.pathsep.join(
                part
                for part in (llvm_lib, env.get("LD_LIBRARY_PATH", ""))
                if part
            )
            for optimization in ("-O0", "-O2"):
                native = directory / f"native-{optimization[2:]}"
                built = subprocess.run(
                    [
                        str(CLANG),
                        "-std=c23",
                        optimization,
                        "-Wall",
                        "-Wextra",
                        "-Werror",
                        str(wrapper),
                        "-o",
                        str(native),
                    ],
                    env=env,
                    capture_output=True,
                    check=False,
                    timeout=10,
                )
                self.assertEqual(built.returncode, 0, built.stderr)
                for label, data, expected in VECTORS:
                    with self.subTest(optimization=optimization, input=label):
                        run = subprocess.run(
                            [str(native)],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=10,
                        )
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout, expected)

    def test_discarded_signed_getchar_executes_on_real_guest(self) -> None:
        """An unused C i32 getchar must consume input and handle EOF."""
        if not all(
            binary.is_file()
            for binary in (CLANG, FRONTEND, ADAPTER, LAYOUT, VM)
        ):
            self.skipTest("pinned source compiler and guest VM required")
        for count in (1, 2):
            with (
                self.subTest(reads=count),
                tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw,
            ):
                directory = Path(raw)
                source = directory / "discarded.c"
                _ = source.write_text(
                    "#include <stdio.h>\nvoid emit(void) { "
                    + "getchar(); " * count
                    + "}\n",
                    encoding="utf-8",
                )
                target = directory / "discarded.malbolge"
                compiled = subprocess.run(
                    [
                        sys.executable,
                        "-B",
                        str(DRIVER),
                        "--repository-tools",
                        "--capsule",
                        "--max-wall-seconds",
                        "40",
                        "--output",
                        str(target),
                        str(source),
                    ],
                    capture_output=True,
                    check=False,
                    timeout=45,
                )
                self.assertEqual(compiled.returncode, 0, compiled.stderr)
                self.assertTrue(target.is_file())
                for data in (b"", b"\xff", b"\x00\x80"):
                    with self.subTest(input=data):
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
                        self.assertEqual(guest.stdout, b"")
                        self.assertIn(
                            f"malbolge-steps-v1:{count + 1}".encode(),
                            guest.stderr,
                        )

    def test_parenthesized_and_discard_prefix_eof_not_miscompiled(self) -> None:
        """Equivalent unguarded signed reads cannot publish EOF surrogates."""
        if not all(
            binary.is_file()
            for binary in (CLANG, FRONTEND, ADAPTER, LAYOUT, VM)
        ):
            self.skipTest("pinned frontend and real guest VM required")
        variants = (
            ("parenthesized", "putchar((getchar()));"),
            ("double-parenthesized", "putchar(((getchar())));"),
            ("discard-prefix", "getchar(); putchar(getchar());"),
            ("discard-suffix", "putchar(getchar()); getchar();"),
            ("return-suffix", "putchar(getchar()); return;"),
            ("identity-plus-zero", "putchar(getchar() + 0);"),
            ("identity-plus-zero-return", "putchar(getchar() + 0); return;"),
            ("identity-xor-zero", "putchar(getchar() ^ 0);"),
            ("unsigned-char-cast", "putchar((unsigned char)getchar());"),
            ("nested-putchar", "putchar(putchar(getchar()));"),
            ("comma-discard", "putchar((getchar(), getchar()));"),
            (
                "double-discard-prefix",
                "getchar(); getchar(); putchar(((getchar())));",
            ),
        )
        vectors = (b"", b"\x00", b"\xff", b"\x00\x80", b"\xff\x00\x7f")
        env = os.environ.copy()
        llvm_lib = str(ROOT / ".dependencies/llvm/22.1.8/lib")
        env["LD_LIBRARY_PATH"] = os.pathsep.join(
            part for part in (llvm_lib, env.get("LD_LIBRARY_PATH", "")) if part
        )
        for name, statement in variants:
            with (
                self.subTest(shape=name),
                tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw,
            ):
                directory = Path(raw)
                source = directory / "getchar.c"
                _ = source.write_text(
                    f"#include <stdio.h>\nvoid emit(void) {{ {statement} }}\n",
                    encoding="utf-8",
                )
                wrapper = directory / "main.c"
                _ = wrapper.write_text(
                    (
                        '#include "getchar.c"\nint main(void) { emit(); return '
                        "0; }\n"
                    ),
                    encoding="utf-8",
                )
                oracles: list[list[bytes]] = []
                for optimization in ("-O0", "-O2"):
                    binary = directory / f"native-{optimization[2:]}"
                    built = subprocess.run(
                        [
                            str(CLANG),
                            "-std=c23",
                            optimization,
                            "-Wall",
                            "-Wextra",
                            "-Werror",
                            str(wrapper),
                            "-o",
                            str(binary),
                        ],
                        env=env,
                        capture_output=True,
                        check=False,
                        timeout=15,
                    )
                    self.assertEqual(built.returncode, 0, built.stderr)
                    outputs: list[bytes] = []
                    for data in vectors:
                        native = subprocess.run(
                            [str(binary)],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=10,
                        )
                        self.assertEqual(native.returncode, 0, native.stderr)
                        outputs.append(native.stdout)
                    oracles.append(outputs)
                self.assertEqual(oracles[0], oracles[1])
                # A nested putchar also emits the inner call's byte.
                expected_eof = b"\xff" * (2 if name == "nested-putchar" else 1)
                self.assertEqual(oracles[0][0], expected_eof)

                target = directory / "getchar.malbolge"
                compiled = subprocess.run(
                    [
                        sys.executable,
                        "-B",
                        str(DRIVER),
                        "--repository-tools",
                        "--capsule",
                        "--max-wall-seconds",
                        "70",
                        "--output",
                        str(target),
                        str(source),
                    ],
                    capture_output=True,
                    check=False,
                    timeout=75,
                )
                if compiled.returncode != 0:
                    self.assertIn(
                        b"normalized frontend rejected: Unsupported",
                        compiled.stderr,
                    )
                    self.assertFalse(target.exists())
                    continue
                self.assertTrue(target.is_file())
                for data, expected in zip(vectors, oracles[0], strict=True):
                    guest = subprocess.run(
                        [
                            str(VM),
                            str(target),
                            "--input-stdin",
                            "--max-steps",
                            "1000",
                        ],
                        input=data,
                        capture_output=True,
                        check=False,
                        timeout=15,
                    )
                    self.assertEqual(guest.returncode, 0, guest.stderr)
                    self.assertEqual(guest.stdout, expected)

    def test_repeated_direct_signed_echo_refuses_without_eof_lowering(
        self,
    ) -> None:
        """A valid multi-read C echo cannot publish EOF's profile low byte."""
        if not all(
            binary.is_file()
            for binary in (CLANG, FRONTEND, ADAPTER, LAYOUT, VM)
        ):
            self.skipTest("pinned Clang and real compiler/VM required")
        variants = (
            ("two", "putchar(getchar()); putchar(getchar());", (0, 1)),
            ("three", "putchar(getchar()); " * 3, (0, 1, 2)),
            (
                "return",
                "putchar(getchar()); putchar(getchar()); return;",
                (0, 1),
            ),
            (
                "interleaved",
                "putchar(getchar()); getchar(); putchar(getchar());",
                (0, 2),
            ),
            (
                "discarded-edges",
                "getchar(); putchar(getchar()); getchar(); putchar(getchar());",
                (1, 3),
            ),
        )
        vectors = (b"", b"A", b"A\x00", b"\xff", b"\x00\x80\xffA")
        env = os.environ.copy()
        llvm_lib = str(ROOT / ".dependencies/llvm/22.1.8/lib")
        env["LD_LIBRARY_PATH"] = os.pathsep.join(
            part for part in (llvm_lib, env.get("LD_LIBRARY_PATH", "")) if part
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            directory = Path(raw)
            for name, statement, read_indices in variants:
                with self.subTest(source=name):
                    source = directory / f"{name}.c"
                    _ = source.write_text(
                        f"#include <stdio.h>\nvoid emit(void) {{ {statement} }}\n",
                        encoding="utf-8",
                    )
                    wrapper = directory / f"{name}-main.c"
                    _ = wrapper.write_text(
                        f'#include "{name}.c"\nint main(void) {{ emit(); return 0; }}\n',
                        encoding="utf-8",
                    )
                    expected = [
                        bytes(
                            data[index] if index < len(data) else 255
                            for index in read_indices
                        )
                        for data in vectors
                    ]
                    for optimization in ("-O0", "-O2"):
                        binary = directory / f"{name}-{optimization[2:]}"
                        built = subprocess.run(
                            [
                                str(CLANG),
                                "-std=c23",
                                optimization,
                                "-Wall",
                                "-Wextra",
                                "-Werror",
                                str(wrapper),
                                "-o",
                                str(binary),
                            ],
                            env=env,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(built.returncode, 0, built.stderr)
                        for data, oracle in zip(vectors, expected, strict=True):
                            native = subprocess.run(
                                [str(binary)],
                                input=data,
                                capture_output=True,
                                check=False,
                                timeout=10,
                            )
                            self.assertEqual(
                                native.returncode, 0, native.stderr
                            )
                            self.assertEqual(native.stdout, oracle)
                    target = directory / f"{name}.malbolge"
                    compiled = subprocess.run(
                        [
                            sys.executable,
                            "-B",
                            str(DRIVER),
                            "--repository-tools",
                            "--capsule",
                            "--max-wall-seconds",
                            "70",
                            "--output",
                            str(target),
                            str(source),
                        ],
                        capture_output=True,
                        check=False,
                        timeout=75,
                    )
                    if compiled.returncode != 0:
                        self.assertIn(
                            b"normalized frontend rejected: Unsupported",
                            compiled.stderr,
                        )
                        self.assertFalse(target.exists())
                        continue
                    self.assertTrue(target.is_file())
                    for data, oracle in zip(vectors, expected, strict=True):
                        guest = subprocess.run(
                            [
                                str(VM),
                                str(target),
                                "--input-stdin",
                                "--max-steps",
                                "1000",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=15,
                        )
                        self.assertEqual(guest.returncode, 0, guest.stderr)
                        self.assertEqual(guest.stdout, oracle)

    # Safe refusal is mandatory until guest output can convert signed EOF.
    def test_source_c_eof_conversion_executes_correctly_or_refuses(
        self,
    ) -> None:
        """A direct getchar output must be correct at EOF or refuse."""
        if not all(
            binary.is_file()
            for binary in (CLANG, FRONTEND, ADAPTER, LAYOUT, VM)
        ):
            self.skipTest("pinned Clang and real compiler/VM binaries required")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            directory = Path(raw)
            source = directory / "getchar.c"
            _ = source.write_text(SOURCE, encoding="utf-8")
            target = directory / "getchar.malbolge"
            compiled = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(DRIVER),
                    "--repository-tools",
                    "--capsule",
                    "--max-wall-seconds",
                    "70",
                    "--output",
                    str(target),
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=75,
            )
            if compiled.returncode != 0:
                # Unsupported is safe; a timeout, crash, or stray guest file
                # is not a proof that the compiler rejected this operation.
                self.assertIn(
                    b"normalized frontend rejected: Unsupported",
                    compiled.stderr,
                )
                self.assertFalse(target.exists())
                return
            self.assertTrue(
                target.is_file(), "compiler claimed an absent guest"
            )
            for label, data, expected in VECTORS:
                with self.subTest(guest_input=label):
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
                    self.assertEqual(guest.stdout, expected)
                    self.assertIn(b"malbolge-steps-v1:", guest.stderr)


if __name__ == "__main__":
    _ = unittest.main()
