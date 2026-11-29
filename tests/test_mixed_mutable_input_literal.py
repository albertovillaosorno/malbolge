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
#   - Source-checked mutable unsigned output after one signed input effect.
# - Must-Not:
#   - Count host C output as guest execution or accept unchecked source edits.
# - Allows:
#   - Inputs: one frozen source, binary/EOF streams and negative mutations.
#   - Outputs: native C23 parity and canonical typed admission/refusal.
#   - Side effects: isolated pinned Clang/compiler/VM subprocesses.
# - Split-When:
#   - General stateful C IR includes this example in a common matrix.
# - Merge-When:
#   - Complete mutable EOF checksum proves the same I/O and storage boundary.
# - Summary:
#   - Source proof admits mixed effects before backend guest verification.

"""Source-prove a mixed signed input effect and constant-propagated C update."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import Final
from typing import cast
from typing import final
import unittest

ROOT: Final = Path(__file__).resolve().parents[1]
SOURCE: Final = (
    ROOT / "tests/compiler/c-frontend/accepted/mixed_mutable_input_literal.c"
)
CLANG: Final = ROOT / ".dependencies/llvm/22.1.8/bin/clang"
FRONTEND: Final = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
ADAPTER: Final = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT: Final = ROOT / ".cache/rust/target/debug/malbolge_layout"
VM: Final = ROOT / ".cache/rust/target/debug/malbolge"
DRIVER: Final = (
    ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
)
VECTORS: Final = (b"", b"\x00", b"\xff", b"\x00\x80\xff", b"\x05\x00\x81")
EXPECTED_BYTE: Final = b"\x0b"
ORDERED_SOURCE: Final = (
    ROOT / "tests/compiler/c-frontend/accepted/mixed_mutable_ordered_updates.c"
)
ORDERED_SHA: Final = (
    "461372f30414b603442333232a38d3c9b308a43d4aa51345fb6473f8f8324f2d"
)


def run_compiler(
    source: Path, target: Path
) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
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


@final
class MixedMutableInputLiteralTests(unittest.TestCase):
    def test_native_and_authenticated_typed_projection(self) -> None:
        self.assertEqual(
            hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
            "b52c90cad6e21b07663724aab0c5651a21ecbd3b95aa8e6134e21fc0dfcd8d18",
        )
        self.assertTrue(
            all(
                path.is_file()
                for path in (CLANG, FRONTEND, ADAPTER, LAYOUT, VM)
            )
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            directory = Path(raw)
            wrapper = directory / "main.c"
            _ = wrapper.write_text(
                (
                    f'#include "{SOURCE}"\n'
                    f"int main(void) {{ emit(); return 0; }}\n"
                ),
                encoding="utf-8",
            )
            env = os.environ.copy()
            env["LD_LIBRARY_PATH"] = str(ROOT / ".dependencies/llvm/22.1.8/lib")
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
                        "-Wno-unused-variable",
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
                for data in VECTORS:
                    with self.subTest(optimization=optimization, data=data):
                        run = subprocess.run(
                            [str(binary)],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=10,
                        )
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout, EXPECTED_BYTE)
            frontend = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(ROOT / "src/runtime/guest-c-library/contract/include"),
                    "--resource-dir",
                    str(ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"),
                    "--source-id",
                    SOURCE.name,
                    str(SOURCE),
                ],
                env=env,
                capture_output=True,
                check=False,
                timeout=15,
            )
            self.assertEqual(frontend.returncode, 0, frontend.stderr)
            target = directory / "unpublished.malbolge"
            # The injected backend is deliberately unavailable. Reaching it
            # proves source authentication and canonical typed-IR admission,
            # not an executable guest artifact.
            projection = subprocess.run(
                [
                    str(ADAPTER),
                    "--layout-backend",
                    "/bin/false",
                    "--output",
                    str(target),
                    "--source",
                    str(SOURCE),
                ],
                input=frontend.stdout,
                capture_output=True,
                check=False,
                timeout=15,
            )
            self.assertNotEqual(projection.returncode, 0)
            self.assertIn(
                b"layout backend exited unsuccessfully", projection.stderr
            )
            self.assertFalse(target.exists())

    def test_complete_source_publishes_verified_guest(self) -> None:
        # This test is deliberately more expensive than typed-only admission:
        # every output byte is executed by the normative Malbolge interpreter.
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            artifact = Path(raw) / "mixed-local.malbolge"
            compiled = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(DRIVER),
                    "--repository-tools",
                    "--capsule",
                    "--max-wall-seconds",
                    "180",
                    "--output",
                    str(artifact),
                    str(SOURCE),
                ],
                capture_output=True,
                check=False,
                timeout=190,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            self.assertTrue(artifact.is_file())
            self.assertEqual(len(artifact.read_bytes()), 1087)
            for data in VECTORS:
                with self.subTest(data=data):
                    guest = subprocess.run(
                        [str(VM), str(artifact), "--report-steps"],
                        input=data,
                        capture_output=True,
                        check=False,
                        timeout=25,
                    )
                    self.assertEqual(guest.returncode, 0, guest.stderr)
                    self.assertEqual(guest.stdout, EXPECTED_BYTE)
                    self.assertEqual(
                        guest.stderr.strip(), b"malbolge-steps-v1:5"
                    )

    def test_unproved_input_effects_never_publish(self) -> None:
        """Keep genuine dynamic and unproved I/O outside the closed slice."""
        original = SOURCE.read_bytes()
        for label, old, new in (
            ("read-binding", b"current = getchar()", b"current = putchar(1)"),
            (
                "output-binding",
                b"putchar((int)checksum)",
                b"putchar((int)current)",
            ),
        ):
            with (
                self.subTest(label=label),
                tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw,
            ):
                directory = Path(raw)
                changed = original.replace(old, new)
                self.assertNotEqual(changed, original)
                source = directory / "changed.c"
                _ = source.write_bytes(changed)
                target = directory / "wrong.malbolge"
                result = run_compiler(source, target)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(
                    b"normalized frontend rejected: Unsupported", result.stderr
                )
                self.assertFalse(target.exists())

    def _check_variant_native(self, source: Path, expected: bytes) -> None:
        wrapper = source.with_name("main.c")
        _ = wrapper.write_text(
            f'#include "{source}"\nint main(void) {{ emit(); return 0; }}\n',
            encoding="utf-8",
        )
        env = os.environ.copy()
        env["LD_LIBRARY_PATH"] = str(ROOT / ".dependencies/llvm/22.1.8/lib")
        for optimization in ("-O0", "-O2"):
            binary = source.with_name(f"native-{optimization[2:]}")
            built = subprocess.run(
                [
                    str(CLANG),
                    "-std=c23",
                    optimization,
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-Wno-unused-variable",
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
            assert built.returncode == 0, built.stderr
            for data in VECTORS:
                with self.subTest(optimization=optimization, data=data):
                    run = subprocess.run(
                        [str(binary)],
                        input=data,
                        capture_output=True,
                        check=False,
                        timeout=10,
                    )
                    assert run.returncode == 0, run.stderr
                    assert run.stdout == expected

    def _check_variant_guest(
        self, source: Path, expected: bytes, steps: int
    ) -> None:
        target = source.with_suffix(".malbolge")
        compiled = run_compiler(source, target)
        assert compiled.returncode == 0, compiled.stderr
        assert target.is_file()
        for data in VECTORS:
            with self.subTest(data=data):
                guest = subprocess.run(
                    [str(VM), str(target), "--report-steps"],
                    input=data,
                    capture_output=True,
                    check=False,
                    timeout=25,
                )
                assert guest.returncode == 0, guest.stderr
                assert guest.stdout == expected
                assert (
                    guest.stderr.strip()
                    == f"malbolge-steps-v1:{steps}".encode()
                )

    def _check_stale_variant(self, source: Path, original_wire: bytes) -> None:
        artifact = cast("dict[str, object]", json.loads(original_wire))
        metadata = cast("dict[str, object]", artifact["source"])
        metadata["sha256"] = hashlib.sha256(source.read_bytes()).hexdigest()
        target = source.with_name("stale.malbolge")
        projected = subprocess.run(
            [
                str(ADAPTER),
                "--layout-backend",
                "/bin/false",
                "--output",
                str(target),
                "--source",
                str(source),
            ],
            input=json.dumps(artifact).encode(),
            capture_output=True,
            check=False,
            timeout=15,
        )
        assert projected.returncode != 0
        assert b"normalized frontend rejected: Unsupported" in projected.stderr
        assert not target.exists()

    def test_genuine_literal_variants_and_stale_artifact_refusal(self) -> None:
        """Admit changed constant arithmetic, not stale source-bound claims."""
        original = SOURCE.read_bytes()
        normalized = subprocess.run(
            [
                str(FRONTEND),
                "--guest-include",
                str(ROOT / "src/runtime/guest-c-library/contract/include"),
                "--resource-dir",
                str(ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"),
                "--source-id",
                SOURCE.name,
                str(SOURCE),
            ],
            capture_output=True,
            check=False,
            timeout=15,
        )
        assert normalized.returncode == 0, normalized.stderr
        # Exact same-width edits preserve source locations while changing
        # the integer or operator token. A new Clang result is required.
        cases = (
            (
                "initial-value",
                b"checksum = 0U;",
                b"checksum = 1U;",
                b"\x0c",
                32,
            ),
            (
                "xor-update",
                b"checksum += 11U;",
                b"checksum ^= 11U;",
                b"\x0b",
                5,
            ),
        )
        for label, old, new, expected, steps in cases:
            with (
                self.subTest(label=label),
                tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw,
            ):
                source = Path(raw) / "changed.c"
                changed = original.replace(old, new)
                assert changed != original
                assert len(changed) == len(original)
                _ = source.write_bytes(changed)
                self._check_variant_native(source, expected)
                self._check_variant_guest(source, expected, steps)
                self._check_stale_variant(source, normalized.stdout)

    def test_ordered_updates_native_and_typed_admission(self) -> None:
        self.assertEqual(
            hashlib.sha256(ORDERED_SOURCE.read_bytes()).hexdigest(), ORDERED_SHA
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            directory = Path(raw)
            wrapper = directory / "main.c"
            _ = wrapper.write_text(
                (
                    f'#include "{ORDERED_SOURCE}"\n'
                    f"int main(void) {{ emit(); return 0; }}\n"
                ),
                encoding="utf-8",
            )
            env = os.environ.copy()
            env["LD_LIBRARY_PATH"] = str(ROOT / ".dependencies/llvm/22.1.8/lib")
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
                        "-Wno-unused-variable",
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
                for data in VECTORS:
                    with self.subTest(optimization=optimization, data=data):
                        run = subprocess.run(
                            [str(binary)],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=10,
                        )
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout, EXPECTED_BYTE)
            frontend = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(ROOT / "src/runtime/guest-c-library/contract/include"),
                    "--resource-dir",
                    str(ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"),
                    "--source-id",
                    ORDERED_SOURCE.name,
                    str(ORDERED_SOURCE),
                ],
                env=env,
                capture_output=True,
                check=False,
                timeout=15,
            )
            self.assertEqual(frontend.returncode, 0, frontend.stderr)
            target = directory / "unpublished.malbolge"
            projection = subprocess.run(
                [
                    str(ADAPTER),
                    "--layout-backend",
                    "/bin/false",
                    "--output",
                    str(target),
                    "--source",
                    str(ORDERED_SOURCE),
                ],
                input=frontend.stdout,
                capture_output=True,
                check=False,
                timeout=15,
            )
            self.assertNotEqual(projection.returncode, 0)
            self.assertIn(
                b"layout backend exited unsuccessfully", projection.stderr
            )
            self.assertFalse(target.exists())

    def test_ordered_updates_complete_guest(self) -> None:
        # Real 15-trit VM execution, not host-synthesized output. An input
        # effect occurs even on EOF and is independent of the folded local.
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw:
            artifact = Path(raw) / "ordered.malbolge"
            compiled = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(DRIVER),
                    "--repository-tools",
                    "--capsule",
                    "--max-wall-seconds",
                    "180",
                    "--output",
                    str(artifact),
                    str(ORDERED_SOURCE),
                ],
                capture_output=True,
                check=False,
                timeout=190,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            self.assertTrue(artifact.is_file())
            self.assertEqual(len(artifact.read_bytes()), 1087)
            for data in VECTORS:
                with self.subTest(data=data):
                    guest = subprocess.run(
                        [str(VM), str(artifact), "--report-steps"],
                        input=data,
                        capture_output=True,
                        check=False,
                        timeout=25,
                    )
                    self.assertEqual(guest.returncode, 0, guest.stderr)
                    self.assertEqual(guest.stdout, EXPECTED_BYTE)
                    self.assertEqual(
                        guest.stderr.strip(), b"malbolge-steps-v1:5"
                    )

    def test_ordered_updates_reject_dynamic_or_extra_effects(self) -> None:
        original = ORDERED_SOURCE.read_bytes()
        mutations = (
            (
                "dynamic-operand",
                b"checksum ^= 7U;",
                b"checksum ^= (unsigned)current;",
            ),
            ("unsupported-op", b"checksum += 5U;", b"checksum *= 5U;"),
            ("out-of-range", b"checksum ^= 7U;", b"checksum ^= 500U;"),
            ("signed-output", b"putchar((int)checksum)", b"putchar(current)"),
            (
                "extra-update",
                b"checksum ^= 7U;",
                b"checksum ^= 7U;\n    checksum += 1U;",
            ),
        )
        for label, old, new in mutations:
            with (
                self.subTest(label=label),
                tempfile.TemporaryDirectory(dir=ROOT / ".temp") as raw,
            ):
                changed = original.replace(old, new)
                self.assertNotEqual(changed, original)
                path = Path(raw) / "changed.c"
                _ = path.write_bytes(changed)
                target = Path(raw) / "rejected.malbolge"
                compiled = run_compiler(path, target)
                self.assertNotEqual(compiled.returncode, 0)
                self.assertIn(
                    b"normalized frontend rejected: Unsupported",
                    compiled.stderr,
                )
                self.assertFalse(target.exists())


if __name__ == "__main__":
    _ = unittest.main()
