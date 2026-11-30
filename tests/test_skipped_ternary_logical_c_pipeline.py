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
#   - Source-authenticated C ternary inside a short-circuited Boolean guard.
# - Must-Not:
#   - Execute skipped undefined arithmetic or use host-produced guest bytes.
# - Allows:
#   - Inputs: pinned Clang source and independently forged normalized ASTs.
#   - Outputs: real guest Fibonacci stream or closed compiler rejection.
#   - Side effects: isolated temporary C and Malbolge artifacts.
# - Split-When:
#   - General guest-side C conditionals replace bounded source evaluation.
# - Merge-When:
#   - Full C and real guest output regression is consolidated.
# - Summary:
#   - An unexecuted ternary authenticates both undefined arithmetic arms.

"""Normative guest parity for a short-circuited C ternary."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import cast
from typing import override
import unittest

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / (
    "tests/compiler/c-frontend/accepted/"
    "local_skipped_ternary_logical_fibonacci.c"
)
DRIVER = ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"
VM = ROOT / ".cache/rust/target/debug/malbolge"
FRONTEND = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
ADAPTER = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT = ROOT / ".cache/rust/target/debug/malbolge_layout"
RESOURCE = ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"
GUEST_INCLUDE = ROOT / "src/runtime/guest-c-library/contract/include"
PREDICATE = "(next & 2U) != 0U"
CLANG = ROOT / ".dependencies/llvm/22.1.8/jig-bin/clang.bin"
DIVISION = "next / (next & 1U)"
REMAINDER = "next % (next & 1U)"
TERNARY_COMPARISON = f"({PREDICATE} ? {DIVISION} : {REMAINDER}) != 0U"


def cast_source() -> str:
    """Wrap both pure arithmetic arms in equal-width unsigned conversions.

    Returns:
        The complete bounded C recurrence, including skipped zero divisors.

    """
    return (
        SOURCE
        .read_text(encoding="utf-8")
        .replace(DIVISION, f"(unsigned long)({DIVISION})")
        .replace(REMAINDER, f"(unsigned)({REMAINDER})")
    )


def oracle(*, reverse: bool = False) -> bytes:
    a, b = 1, 1
    result = bytearray()
    for _ in range(12):
        term = (a + b) & 255
        value = term & 31
        if term & 1:
            if bool(term & 2) != reverse:
                assert term // (term & 1) != 0
                value = (term ^ 26) & 31
            else:
                assert term % (term & 1) == 0
        result.append(value)
        a, b = b, term
    return bytes(result)


class SkippedTernaryLogicalPipelineTests(unittest.TestCase):
    @override
    def setUp(self) -> None:
        if not all(p.is_file() for p in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned binaries not built")

    def compile(
        self, source: Path, guest: Path, identity: str
    ) -> subprocess.CompletedProcess[bytes]:
        return subprocess.run(
            [
                sys.executable,
                "-B",
                str(DRIVER),
                "--repository-tools",
                "--source-id",
                identity,
                "--capsule",
                "--output",
                str(guest),
                str(source),
            ],
            capture_output=True,
            check=False,
            timeout=180,
        )

    def test_complete_guest_fibonacci_both_arms(self) -> None:
        original = SOURCE.read_text()
        self.assertEqual(original.count(PREDICATE), 1)
        for reverse in (False, True):
            with self.subTest(reverse=reverse):
                text = (
                    original.replace(PREDICATE, "(next & 2U) == 0U")
                    if reverse
                    else original
                )
                with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
                    source = Path(temp) / "ternary.c"
                    guest = Path(temp) / "ternary.malbolge"
                    _ = source.write_text(text)
                    compiled = self.compile(
                        source, guest, f"tests/skipped-ternary-{reverse}"
                    )
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    self.assertTrue(guest.is_file())
                    for stdin in (b"", bytes((0, 255, 128))):
                        run = subprocess.run(
                            [
                                str(VM),
                                str(guest),
                                "--input-stdin",
                                "--report-steps",
                            ],
                            input=stdin,
                            capture_output=True,
                            check=False,
                            timeout=30,
                        )
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout, oracle(reverse=reverse))
                        self.assertTrue(
                            run.stderr.startswith(b"malbolge-steps-v1:")
                        )

    def test_same_width_casts_preserve_skipped_arithmetic(self) -> None:
        """Compare the full cast-bearing recurrence with native C and VM."""
        self.assertTrue(CLANG.is_file())
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            for reverse in (False, True):
                with self.subTest(reverse=reverse):
                    text = cast_source()
                    if reverse:
                        text = text.replace(PREDICATE, "(next & 2U) == 0U")
                    source = root / f"casts-{reverse}.c"
                    guest = source.with_suffix(".malbolge")
                    _ = source.write_text(text, encoding="utf-8")
                    expected = oracle(reverse=reverse)
                    self.assert_native_cast_oracle(source, expected)
                    compiled = self.compile(source, guest, "tests/cast-skip")
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    for data in (b"", b"\x00\xff\x80"):
                        run = subprocess.run(
                            [
                                str(VM),
                                str(guest),
                                "--input-stdin",
                                "--report-steps",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=30,
                        )
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout, expected)
                        self.assertTrue(
                            run.stderr.startswith(b"malbolge-steps-v1:")
                        )

    def test_explicit_unsigned_literal_casts_in_full_recurrence(self) -> None:
        """Source-backed literal casts preserve purity and guest parity."""
        original = SOURCE.read_text(encoding="utf-8")
        a, b = 1, 1
        changed = bytearray()
        for _ in range(12):
            term = (a + b) & 255
            changed.append(((term ^ 26) if term & 1 else term) & 31)
            a, b = b, term
        variants = (
            ("decimal", DIVISION, "(unsigned)0", oracle(), 43),
            ("long", REMAINDER, "(unsigned long)0", oracle(), 43),
            ("hex", DIVISION, "(unsigned)0x7", oracle(), 43),
            ("changed", REMAINDER, "(unsigned)7", bytes(changed), 47),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            for name, expression, literal, expected, steps in variants:
                with self.subTest(name=name):
                    source = root / f"{name}.c"
                    guest = source.with_suffix(".malbolge")
                    _ = source.write_text(
                        original.replace(
                            expression, f"{expression} + {literal}"
                        ),
                        encoding="utf-8",
                    )
                    self.assert_native_cast_oracle(source, expected)
                    compiled = self.compile(
                        source, guest, f"tests/literal-{name}"
                    )
                    self.assertEqual(compiled.returncode, 0, compiled.stderr)
                    for data in (b"", b"\x00\xff\x80"):
                        run = subprocess.run(
                            [
                                str(VM),
                                str(guest),
                                "--input-stdin",
                                "--report-steps",
                            ],
                            input=data,
                            capture_output=True,
                            check=False,
                            timeout=30,
                        )
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout, expected)
                        self.assertEqual(
                            run.stderr, f"malbolge-steps-v1:{steps}\n".encode()
                        )

    def test_explicit_unsigned_literal_casts_refuse_forgery(self) -> None:
        """Require authenticated spelling, literal value and cast metadata."""
        text = SOURCE.read_text(encoding="utf-8").replace(
            REMAINDER, f"{REMAINDER} + (unsigned)7"
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            source = root / "literal.c"
            _ = source.write_text(text, encoding="utf-8")
            frontend = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(GUEST_INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "tests/literal-cast-forgery",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(frontend.returncode, 0, frontend.stderr)
            original = cast("dict[str, object]", json.loads(frontend.stdout))
            self.assert_refused(original, root / "no-source.malbolge")
            for field, value in (
                ("constant_integer", "0"),
                ("operation", "no-op"),
                ("type", "i32"),
                ("reference", "external:getchar"),
                ("parent", 0),
            ):
                with self.subTest(field=field):
                    forged = cast(
                        "dict[str, object]", json.loads(frontend.stdout)
                    )
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    explicit = next(
                        node
                        for node in nodes
                        if node.get("kind") == "cast-expression"
                        and node.get("type") == "u32"
                        and node.get("operation") == "integral-cast"
                        and node.get("constant_integer") == "7"
                    )
                    explicit[field] = value
                    self.assert_refused(
                        forged, root / f"{field}.malbolge", source=source
                    )

    def test_explicit_unsigned_boolean_casts_preserve_recurrence(self) -> None:
        """Exercise selected and skipped C Boolean-to-unsigned casts."""
        original = SOURCE.read_text(encoding="utf-8")
        self.assertEqual(original.count(TERNARY_COMPARISON), 1)
        variants = (
            ("predicate", PREDICATE, "unsigned"),
            ("comparison", TERNARY_COMPARISON, "unsigned long"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            for name, expression, spelling in variants:
                for reverse in (False, True):
                    with self.subTest(name=name, reverse=reverse):
                        text = original.replace(
                            expression, f"({spelling})({expression})"
                        )
                        if reverse:
                            text = text.replace(PREDICATE, "(next & 2U) == 0U")
                        source = root / f"{name}-{reverse}.c"
                        self.assert_cast_program(source, text, reverse=reverse)

    def test_explicit_signed_boolean_casts_preserve_recurrence(self) -> None:
        """Prove signed Boolean identities on selected and skipped paths."""
        original = SOURCE.read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            for name, expression in (
                ("predicate", PREDICATE),
                ("comparison", TERNARY_COMPARISON),
            ):
                for spelling in ("int", "long"):
                    for reverse in (False, True):
                        with self.subTest(
                            name=name, spelling=spelling, reverse=reverse
                        ):
                            text = original.replace(
                                expression, f"({spelling})({expression})"
                            )
                            if reverse:
                                text = text.replace(
                                    PREDICATE, "(next & 2U) == 0U"
                                )
                            source = root / f"{name}-{spelling}-{reverse}.c"
                            self.assert_cast_program(
                                source, text, reverse=reverse
                            )

    def test_signed_boolean_casts_refuse_unproved_operands(self) -> None:
        """Keep signed scalar conversions and skipped effects unsupported."""
        original = SOURCE.read_text(encoding="utf-8")
        signed = original.replace(
            TERNARY_COMPARISON, f"(int)({TERNARY_COMPARISON})"
        )
        variants = {
            "non-boolean": original.replace(PREDICATE, "(int)(next & 2U)"),
            "wide": signed.replace("(int)(", "(long long)(", 1),
            "signed-arithmetic": original.replace(PREDICATE, "(int)(1 + 1)"),
            "selected-ub": signed.replace(DIVISION, "next / 0U"),
            "hidden-read": signed.replace(DIVISION, "(unsigned)getchar()"),
            "hidden-write": signed.replace(REMAINDER, "(unsigned)putchar(65)"),
        }
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            for name, text in variants.items():
                with self.subTest(name=name):
                    source = root / f"{name}.c"
                    guest = source.with_suffix(".malbolge")
                    _ = source.write_text(text, encoding="utf-8")
                    result = self.compile(
                        source, guest, "tests/signed-bool-cast-refusal"
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(guest.exists())

    def test_signed_boolean_casts_refuse_forged_metadata(self) -> None:
        """Require exact source and independently proven signed ancestry."""
        text = SOURCE.read_text(encoding="utf-8").replace(
            TERNARY_COMPARISON, f"(int)({TERNARY_COMPARISON})"
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            source = root / "signed-boolean.c"
            _ = source.write_text(text, encoding="utf-8")
            frontend = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(GUEST_INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "tests/signed-bool-cast-forgery",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(frontend.returncode, 0, frontend.stderr)
            original = cast("dict[str, object]", json.loads(frontend.stdout))
            self.assert_refused(original, root / "no-source.malbolge")
            for field, value in (
                ("constant_integer", "1"),
                ("operation", "lvalue-to-rvalue"),
                ("type", "u32"),
                ("reference", "external:getchar"),
                ("parent", 0),
            ):
                with self.subTest(field=field):
                    forged = cast(
                        "dict[str, object]", json.loads(frontend.stdout)
                    )
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    explicit = next(
                        node
                        for node in nodes
                        if node.get("type") == "i32"
                        and node.get("operation") == "no-op"
                    )
                    explicit[field] = value
                    self.assert_refused(
                        forged, root / f"{field}.malbolge", source=source
                    )

    def assert_cast_program(
        self, source: Path, text: str, *, reverse: bool
    ) -> None:
        """Compare an exact C variant with native C and the normative VM."""
        guest = source.with_suffix(".malbolge")
        _ = source.write_text(text, encoding="utf-8")
        expected = oracle(reverse=reverse)
        self.assert_native_cast_oracle(source, expected)
        compiled = self.compile(source, guest, "tests/explicit-boolean-cast")
        self.assertEqual(compiled.returncode, 0, compiled.stderr)
        for data in (b"", b"\x00\xff\x80"):
            run = subprocess.run(
                [str(VM), str(guest), "--input-stdin", "--report-steps"],
                input=data,
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertEqual(run.stdout, expected)
            self.assertTrue(run.stderr.startswith(b"malbolge-steps-v1:"))

    def test_boolean_casts_do_not_admit_other_signed_operands(self) -> None:
        """Keep arbitrary signed values, effects and selected UB unsupported."""
        original = SOURCE.read_text(encoding="utf-8")
        cast = original.replace(
            TERNARY_COMPARISON, f"(unsigned long)({TERNARY_COMPARISON})"
        )
        variants = {
            "non-boolean": original.replace(
                PREDICATE, "(unsigned)((int)(next & 2U))"
            ),
            "wide": cast.replace("(unsigned long)", "(unsigned long long)"),
            "selected-ub": cast.replace(DIVISION, "next / 0U"),
            "hidden-read": cast.replace(DIVISION, "(unsigned)getchar()"),
            "hidden-write": cast.replace(REMAINDER, "(unsigned)putchar(65)"),
        }
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            for name, text in variants.items():
                with self.subTest(name=name):
                    source = root / f"{name}.c"
                    guest = source.with_suffix(".malbolge")
                    _ = source.write_text(text, encoding="utf-8")
                    result = self.compile(
                        source, guest, "tests/bool-cast-refusal"
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(guest.exists())

    def test_boolean_casts_refuse_forged_source_metadata(self) -> None:
        """Reject unauthenticated explicit casts and forged cast metadata."""
        text = SOURCE.read_text(encoding="utf-8").replace(
            TERNARY_COMPARISON, f"(unsigned long)({TERNARY_COMPARISON})"
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            source = root / "boolean.c"
            _ = source.write_text(text, encoding="utf-8")
            frontend = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(GUEST_INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "tests/bool-cast-forgery",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(frontend.returncode, 0, frontend.stderr)
            original = cast("dict[str, object]", json.loads(frontend.stdout))
            self.assert_refused(original, root / "no-source.malbolge")
            for field, value in (
                ("constant_integer", "0"),
                ("operation", "no-op"),
                ("type", "i32"),
                ("reference", "external:getchar"),
            ):
                with self.subTest(field=field):
                    forged = cast(
                        "dict[str, object]", json.loads(frontend.stdout)
                    )
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    explicit = next(
                        node
                        for node in nodes
                        if node.get("type") == "u32"
                        and node.get("operation") == "integral-cast"
                    )
                    explicit[field] = value
                    self.assert_refused(
                        forged, root / f"{field}.malbolge", source=source
                    )

    def assert_native_cast_oracle(self, source: Path, expected: bytes) -> None:
        """Execute the same C source separately under two UBSan builds."""
        wrapper = source.with_name(f"{source.stem}-native.c")
        _ = wrapper.write_text(
            "\n".join((
                f'#include "{source.name}"',
                "int main(void) { emit(); return 0; }",
                "",
            )),
            encoding="utf-8",
        )
        env = os.environ.copy()
        env["LD_LIBRARY_PATH"] = os.pathsep.join(
            part
            for part in (
                str(ROOT / ".dependencies/llvm/22.1.8/lib"),
                env.get("LD_LIBRARY_PATH", ""),
            )
            if part
        )
        for optimization in ("-O0", "-O2"):
            binary = source.with_name(f"{source.stem}-{optimization[2:]}")
            built = subprocess.run(
                [
                    str(CLANG),
                    "-std=c23",
                    optimization,
                    "-fsanitize=undefined",
                    "-fno-sanitize-recover=all",
                    str(wrapper),
                    "-o",
                    str(binary),
                ],
                env=env,
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(built.returncode, 0, built.stderr)
            for data in (b"", b"\x00\xff\x80"):
                run = subprocess.run(
                    [str(binary)],
                    input=data,
                    capture_output=True,
                    check=False,
                    timeout=30,
                )
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(run.stdout, expected)

    def test_casts_do_not_hide_undefined_selected_or_effectful_arms(
        self,
    ) -> None:
        """Reject a selected zero divisor or an effect under a cast."""
        text = cast_source()
        variants = {
            "division": text.replace(DIVISION, "next / 0U"),
            "remainder": text.replace(REMAINDER, "next % 0U"),
            "input": text.replace(DIVISION, "(unsigned)getchar()"),
            "output": text.replace(REMAINDER, "(unsigned)putchar(65)"),
            "wide": text.replace("(unsigned long)", "(unsigned long long)"),
        }
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            for label, candidate in variants.items():
                with self.subTest(label=label):
                    self.assertNotEqual(candidate, text)
                    source = Path(temp) / f"cast-{label}.c"
                    guest = source.with_suffix(".malbolge")
                    _ = source.write_text(candidate, encoding="utf-8")
                    compiled = self.compile(source, guest, "tests/cast-refusal")
                    self.assertNotEqual(compiled.returncode, 0)
                    self.assertFalse(guest.exists())

    def test_source_witness_does_not_authenticate_forged_cast_metadata(
        self,
    ) -> None:
        """Neither skipped nor selected casts accept forged AST metadata."""
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            root = Path(temp)
            source = root / "forged-cast.c"
            _ = source.write_text(cast_source(), encoding="utf-8")
            frontend = subprocess.run(
                [
                    str(FRONTEND),
                    "--guest-include",
                    str(GUEST_INCLUDE),
                    "--resource-dir",
                    str(RESOURCE),
                    "--source-id",
                    "tests/cast-forgery",
                    str(source),
                ],
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(frontend.returncode, 0, frontend.stderr)
            original = cast("dict[str, object]", json.loads(frontend.stdout))
            self.assert_refused(original, root / "no-source.malbolge")
            for label, field, value in (
                # Zero is correct when the remainder is actually selected,
                # but not an authenticated constant for a skipped zero divide.
                ("skipped-constant", "constant_integer", "0"),
                ("wrong-constant", "constant_integer", "1"),
                ("wrong-type", "type", "i32"),
                ("wrong-operation", "operation", "lvalue-to-rvalue"),
                ("hidden-effect", "reference", "external:getchar"),
            ):
                with self.subTest(label=label):
                    forged = cast(
                        "dict[str, object]", json.loads(frontend.stdout)
                    )
                    nodes = cast("list[dict[str, object]]", forged["nodes"])
                    identity = next(
                        n for n in nodes if n.get("operation") == "no-op"
                    )
                    identity[field] = value
                    self.assert_refused(
                        forged, root / f"{label}.malbolge", source=source
                    )

    def test_undefined_selected_arithmetic_and_hidden_effects_refuse(
        self,
    ) -> None:
        source_text = SOURCE.read_text()
        variants = {
            "selected-zero-division": source_text.replace(
                "next / (next & 1U)", "next / 0U"
            ),
            "selected-zero-remainder": source_text.replace(
                "next % (next & 1U)", "next % 0U"
            ),
            "hidden-input": source_text.replace(
                "next / (next & 1U)", "(unsigned)getchar() / (next & 1U)"
            ),
            "hidden-output": source_text.replace(
                "next % (next & 1U)", "(unsigned)putchar(65) % (next & 1U)"
            ),
            "hidden-guard-input": source_text.replace(
                PREDICATE, "((unsigned)getchar() & 2U) != 0U"
            ),
            "hidden-comma": source_text.replace(
                "next / (next & 1U)", "next / (putchar(65), (next & 1U))"
            ),
        }
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            for label, candidate in variants.items():
                with self.subTest(label=label):
                    self.assertNotEqual(candidate, source_text)
                    source = Path(temp) / f"{label}.c"
                    guest = source.with_suffix(".malbolge")
                    _ = source.write_text(candidate)
                    refused = self.compile(
                        source, guest, f"tests/{label}-ternary"
                    )
                    self.assertNotEqual(refused.returncode, 0)
                    self.assertFalse(guest.exists())

    def test_skipped_ternary_forged_ast_refuses(self) -> None:
        frontend = subprocess.run(
            [
                str(FRONTEND),
                "--guest-include",
                str(GUEST_INCLUDE),
                "--resource-dir",
                str(RESOURCE),
                "--source-id",
                "tests/skipped-ternary-logical-ast-v1",
                str(SOURCE),
            ],
            capture_output=True,
            check=False,
            timeout=30,
        )
        self.assertEqual(frontend.returncode, 0, frontend.stderr)
        original = frontend.stdout
        nodes = cast("list[dict[str, object]]", json.loads(original)["nodes"])
        ternary = next(
            n for n in nodes if n["kind"] == "conditional-expression"
        )
        division = next(n for n in nodes if n.get("operation") == "/")
        remainder = next(n for n in nodes if n.get("operation") == "%")
        condition = next(
            n
            for n in nodes
            if n["parent"] == ternary["id"] and n.get("operation") == "!="
        )
        mutations = (
            ("ternary-type", ternary, "type", "i32"),
            ("ternary-parent", ternary, "parent", 0),
            ("ternary-effect", ternary, "reference", "external:getchar"),
            ("ternary-kind", ternary, "kind", "call-expression"),
            ("then-parent", division, "parent", 0),
            ("else-parent", remainder, "parent", 0),
            ("condition-parent", condition, "parent", 0),
            ("then-effect", division, "reference", "external:putchar"),
            ("else-effect", remainder, "reference", "external:getchar"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as temp:
            for label, node, field, value in mutations:
                with self.subTest(label=label):
                    forged = cast("dict[str, object]", json.loads(original))
                    forged_nodes = cast(
                        "list[dict[str, object]]", forged["nodes"]
                    )
                    node_id = node["id"]
                    assert isinstance(node_id, int)
                    forged_nodes[node_id - 1][field] = value
                    self.assert_refused(
                        forged, Path(temp) / f"{label}.malbolge"
                    )
            for point in ("begin", "end"):
                for coordinate in ("byte", "column"):
                    with self.subTest(point=point, coordinate=coordinate):
                        forged = cast("dict[str, object]", json.loads(original))
                        forged_nodes = cast(
                            "list[dict[str, object]]", forged["nodes"]
                        )
                        ternary_id = ternary["id"]
                        assert isinstance(ternary_id, int)
                        span = cast(
                            "dict[str, dict[str, int]]",
                            forged_nodes[ternary_id - 1]["span"],
                        )
                        span[point][coordinate] += 1
                        self.assert_refused(
                            forged,
                            Path(temp) / f"{point}-{coordinate}.malbolge",
                        )

    def assert_refused(
        self, tree: object, output: Path, *, source: Path | None = None
    ) -> None:
        refused = subprocess.run(
            [
                str(ADAPTER),
                "--layout-backend",
                str(LAYOUT),
                "--output",
                str(output),
                *(("--source", str(source)) if source is not None else ()),
                "--capsule",
            ],
            input=json.dumps(tree).encode(),
            capture_output=True,
            check=False,
            timeout=30,
        )
        self.assertNotEqual(refused.returncode, 0, refused.stderr)
        self.assertFalse(output.exists())


if __name__ == "__main__":
    _ = unittest.main()
