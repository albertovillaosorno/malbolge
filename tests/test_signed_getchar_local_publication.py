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
#   - Native-C and real-guest EOF parity for signed local getchar aliases.
# - Must-Not:
#   - Conflate profile EOF residue with C unsigned-char conversion.
# - Allows:
#   - Inputs: bounded local C23 forms and binary stdin vectors.
#   - Outputs: native/guest parity or typed refusal without guest publication.
#   - Side effects: bounded isolated compiler and VM processes.
# - Split-When:
#   - General C local EOF branching gains a guest runtime implementation.
# - Merge-When:
#   - The complete P2 mutable EOF checksum proves local-state semantics.
# - Summary:
#   - Unconditional local aliases cannot turn signed EOF into guest 0x6a.

"""Signed getchar locals must not silently publish incorrect EOF echoes."""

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
SHAPES: Final = (
    ("direct-local", "int current = getchar();\n    putchar(current);", 1, 0),
    (
        "discard-after-output",
        "int current = getchar();\n    putchar(current);\n    getchar();",
        1,
        0,
    ),
    (
        "copied-local",
        (
            "int current = getchar();\n    int saved = current;\n    "
            "putchar(saved);"
        ),
        1,
        0,
    ),
    (
        "repeated-local",
        (
            "int current = getchar();\n    putchar(current);\n    "
            "putchar(current);"
        ),
        2,
        0,
    ),
    (
        "immutable-alias-chain",
        (
            "int current = getchar();\n    int saved = current;\n    "
            "int copied = saved;\n    putchar(current);\n    "
            "putchar(putchar(copied));\n    putchar(saved);"
        ),
        4,
        0,
    ),
    (
        "mixed-explicit-narrowing",
        (
            "int current = getchar();\n    int saved = current;\n    "
            "putchar((unsigned char)current);\n    "
            "putchar(putchar(saved));\n    "
            "putchar(putchar(putchar((unsigned char)saved)));"
        ),
        6,
        0,
    ),
    (
        "max-narrowed-output-depth",
        (
            "int current = getchar();\n    "
            + "putchar(" * 16
            + "(unsigned char)current"
            + ")" * 16
            + ";"
        ),
        16,
        0,
    ),
    (
        "discarded-prefix-local",
        "getchar();\n    int current = getchar();\n    putchar(current);",
        1,
        1,
    ),
    (
        "two-discarded-prefix-local",
        (
            "getchar();\n    getchar();\n    int current = getchar();\n"
            "    putchar(current);"
        ),
        1,
        2,
    ),
    (
        "discarded-prefix-alias",
        (
            "getchar();\n    int current = getchar();\n"
            "    int saved = current;\n    putchar(saved);"
        ),
        1,
        1,
    ),
    (
        "mixed-discard-schedule",
        (
            "getchar();\n    getchar();\n    int current = getchar();\n    "
            "int saved = current;\n    "
            "putchar(putchar((unsigned char)saved));\n    putchar(current);"
            "\n    getchar();\n    getchar();"
        ),
        3,
        2,
    ),
    (
        "max-prefix-and-suffix",
        (
            "getchar();\n    " * 10
            + "int current = getchar();\n    putchar(current);"
            + "\n    getchar();" * 5
        ),
        1,
        10,
    ),
    (
        "max-trailing",
        (
            "int current = getchar();\n    putchar(current);"
            + "\n    getchar();" * 15
        ),
        1,
        0,
    ),
    (
        "reassigned-local",
        (
            "int current = getchar();\n    current = getchar();\n    "
            "putchar(current);"
        ),
        1,
        1,
    ),
    (
        "discarded-prefix-reassigned-local",
        (
            "getchar();\n    int current = getchar();\n"
            "    current = getchar();\n    putchar(current);"
        ),
        1,
        2,
    ),
    (
        "reassigned-alias-chain",
        (
            "int first = getchar();\n    int saved = first;\n    "
            "saved = getchar();\n    int current = saved;\n    "
            "putchar(current);\n    "
            "putchar(putchar((unsigned char)saved));"
        ),
        3,
        1,
    ),
    (
        "copied-fresh-binding",
        (
            "int first = getchar();\n    int saved = getchar();\n    "
            "first = saved;\n    putchar(first);\n    putchar(saved);"
        ),
        2,
        1,
    ),
    (
        "refreshed-stale-alias",
        (
            "int current = getchar();\n    int saved = current;\n    "
            "current = getchar();\n    saved = current;\n    "
            "putchar(saved);"
        ),
        1,
        1,
    ),
    (
        "ten-dead-local-reads",
        (
            "int current = getchar();\n    "
            + "current = getchar();\n    " * 10
            + "putchar(current);"
        ),
        1,
        10,
    ),
    (
        "discard-between-rebindings",
        (
            "int current = getchar();\n    getchar();\n    "
            "current = getchar();\n    putchar(current);"
        ),
        1,
        2,
    ),
    (
        "discard-before-new-binding",
        (
            "int first = getchar();\n    getchar();\n    "
            "int current = getchar();\n    first = current;\n    "
            "putchar(first);"
        ),
        1,
        2,
    ),
    (
        "discard-before-refreshed-alias",
        (
            "int current = getchar();\n    getchar();\n    "
            "int saved = current;\n    current = getchar();\n    "
            "saved = current;\n    putchar(saved);"
        ),
        1,
        2,
    ),
    (
        "ten-mixed-dead-reads",
        (
            "int current = getchar();\n    "
            + "getchar();\n    " * 9
            + "current = getchar();\n    putchar(current);"
        ),
        1,
        10,
    ),
)
REQUIRED_SHAPES: Final = frozenset({
    "direct-local",
    "copied-local",
    "repeated-local",
    "immutable-alias-chain",
    "mixed-explicit-narrowing",
    "max-narrowed-output-depth",
    "discard-after-output",
    "discarded-prefix-local",
    "two-discarded-prefix-local",
    "discarded-prefix-alias",
    "mixed-discard-schedule",
    "max-prefix-and-suffix",
    "max-trailing",
    "reassigned-local",
    "discarded-prefix-reassigned-local",
    "reassigned-alias-chain",
    "copied-fresh-binding",
    "refreshed-stale-alias",
    "ten-dead-local-reads",
    "discard-between-rebindings",
    "discard-before-new-binding",
    "discard-before-refreshed-alias",
    "ten-mixed-dead-reads",
})
TRAILING_READ_COUNTS: Final = {
    "discard-after-output": 1,
    "mixed-discard-schedule": 2,
    "max-prefix-and-suffix": 5,
    "max-trailing": 15,
}
VECTORS: Final = (
    ("eof", b"", 255),
    ("nul", b"\x00", 0),
    ("ascii-boundary", b"\x7f\xff", 127),
    ("high-boundary", b"\x80\x00", 128),
    ("high", b"\xff", 255),
    ("truncated", b"\x05\x80", 5),
    ("prefix-eof", bytes(range(10)), 0),
    ("long-ordered", bytes(range(25)), 0),
    ("late-high", b"\x80" * 10 + b"\xff" + bytes(range(15)), 128),
)


@final
class SignedGetcharLocalPublicationTests(unittest.TestCase):
    def test_native_and_guest_or_typed_refusal(self) -> None:
        if not all(
            binary.is_file()
            for binary in (CLANG, FRONTEND, ADAPTER, LAYOUT, VM)
        ):
            self.skipTest("pinned Clang/frontend/adapter/layout/VM required")
        env = os.environ.copy()
        llvm_lib = str(ROOT / ".dependencies/llvm/22.1.8/lib")
        env["LD_LIBRARY_PATH"] = os.pathsep.join(
            part for part in (llvm_lib, env.get("LD_LIBRARY_PATH", "")) if part
        )
        for label, body, writes, read_offset in SHAPES:
            with (
                self.subTest(shape=label),
                tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw,
            ):
                directory = Path(raw)
                source = directory / "local.c"
                _ = source.write_text(
                    f"#include <stdio.h>\nvoid emit(void) {{\n    {body}\n}}\n",
                    encoding="utf-8",
                )
                wrapper = directory / "main.c"
                _ = wrapper.write_text(
                    (
                        '#include "local.c"\nint main(void) { emit(); return 0;'
                        " }\n"
                    ),
                    encoding="utf-8",
                )
                expected = {
                    name: bytes((
                        data[read_offset] if read_offset < len(data) else 255,
                    ))
                    * writes
                    for name, data, _value in VECTORS
                }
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
                            "-fsanitize=undefined",
                            "-fno-sanitize-recover=all",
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
                    for name, data, _ in VECTORS:
                        with self.subTest(
                            optimization=optimization, input=name
                        ):
                            run = subprocess.run(
                                [str(binary)],
                                input=data,
                                capture_output=True,
                                check=False,
                                timeout=10,
                            )
                            self.assertEqual(run.returncode, 0, run.stderr)
                            self.assertEqual(run.stdout, expected[name])

                target = directory / "local.malbolge"
                compiled = subprocess.run(
                    [
                        sys.executable,
                        "-B",
                        str(DRIVER),
                        "--repository-tools",
                        "--capsule",
                        "--max-wall-seconds",
                        "65",
                        "--output",
                        str(target),
                        str(source),
                    ],
                    capture_output=True,
                    check=False,
                    timeout=70,
                )
                if label in REQUIRED_SHAPES:
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                if compiled.returncode != 0:
                    self.assertIn(
                        b"normalized frontend rejected: Unsupported",
                        compiled.stderr,
                    )
                    self.assertFalse(target.exists())
                    continue
                self.assertTrue(target.is_file())
                for name, data, _ in VECTORS:
                    with self.subTest(guest_input=name):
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
                        self.assertEqual(guest.stdout, expected[name])
                        self.assertIn(b"malbolge-steps-v1:", guest.stderr)
                        if label in REQUIRED_SHAPES:
                            steps = (
                                64 + writes + TRAILING_READ_COUNTS.get(label, 0)
                            )
                            self.assertEqual(
                                guest.stderr,
                                f"malbolge-steps-v1:{steps}\n".encode(),
                            )


if __name__ == "__main__":
    _ = unittest.main()
