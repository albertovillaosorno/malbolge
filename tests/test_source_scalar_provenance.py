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
#   - Complete C scalar effects and source-bound AST mutation regressions.
# - Must-Not:
#   - Treat host results or fabricated ASTs as guest execution.
# - Allows:
#   - Inputs: pinned Clang, four C statements, and finite AST mutations.
#   - Outputs: genuine VM parity and refusal before guest publication.
#   - Side effects: isolated repository-local temporary artifacts.
# - Split-When:
#   - General source-to-typed translation verification owns this matrix.
# - Merge-When:
#   - Full source provenance regressions share an independent oracle.
# - Summary:
#   - Refuse changed operator, reference and omitted-effect AST claims.

"""Actual C compilation and normative VM checks for source provenance."""

from __future__ import annotations

from dataclasses import dataclass
from dataclasses import field as dataclass_field
import hashlib
import json
from pathlib import Path
import re
import subprocess as sp
import tempfile
from typing import Final
from typing import cast
from typing import final
import unittest

ROOT: Final = Path(__file__).resolve().parents[1]
FRONTEND: Final = (
    ROOT / ".dependencies/compiler-c-frontend/22.1.8/bin/malbolge-c-frontend"
)
ADAPTER: Final = ROOT / ".cache/rust/target/debug/c2malbolge_json"
LAYOUT: Final = ROOT / ".cache/rust/target/debug/malbolge_layout"
VM: Final = ROOT / ".cache/rust/target/debug/malbolge"
RESOURCE: Final = ROOT / ".dependencies/llvm/22.1.8/lib/clang/22"
GUEST_INCLUDE: Final = ROOT / "src/runtime/guest-c-library/contract/include"
UNSUPPORTED: Final = b"Unsupported"
LINE_SPLICE_DIAGNOSTIC: Final = b"multi-line // comment"
CALL: Final = "call-expression"
BINARY: Final = "binary-expression"
COMPOUND: Final = "compound-assignment-expression"
INTEGER: Final = "integer-literal"
CHARACTER: Final = "character-literal"
RESULT_NAME: Final = "result"
UNARY: Final = "unary-expression"
REFERENCE: Final = "declaration-reference-expression"
CASES: Final = (
    ("++a", "--", b"A"),
    ("a++", "--", b"A"),
    ("--a", "++", b"?"),
    ("a--", "++", b"?"),
)


def normalize_result(source: Path) -> sp.CompletedProcess[bytes]:
    """Invoke the pinned source normalizer.

    Returns:
        The completed normalizer process and diagnostics.

    """
    return sp.run(
        [
            str(FRONTEND),
            "--guest-include",
            str(GUEST_INCLUDE),
            "--resource-dir",
            str(RESOURCE),
            "--source-id",
            "tests/source-scalar-provenance-v1",
            str(source),
        ],
        check=False,
        capture_output=True,
        shell=False,
        timeout=30,
    )


def normalized(source: Path) -> bytes:
    """Obtain real pinned Clang JSON.

    Returns:
        The original normalized artifact bytes.

    """
    result = normalize_result(source)
    assert result.returncode == 0, result.stderr
    return result.stdout


def project(
    source: Path, target: Path, wire: bytes, *, source_witness: bool = True
) -> sp.CompletedProcess[bytes]:
    """Invoke the real source-aware adapter and its real layout backend.

    Returns:
        The completed adapter process and its diagnostic streams.

    """
    return sp.run(
        [
            str(ADAPTER),
            "--layout-backend",
            str(LAYOUT),
            "--output",
            str(target),
            *(("--source", str(source)) if source_witness else ()),
            "--capsule",
        ],
        input=wire,
        check=False,
        capture_output=True,
        shell=False,
        timeout=90,
    )


def source_text(step: str) -> str:
    """Produce the complete finite C program with independent oracle effects.

    Returns:
        C source with the selected unary statement.

    """
    return (
        "#include <stdio.h>\n\n"
        "void emit(void) {\n"
        "    unsigned a = 60U;\n"
        "    unsigned b = 4U; /* keep this comment */\n"
        "    // The next statement changes the result by exactly one.\n"
        f"    {step};\n"
        "    unsigned result = a + b;\n"
        "    putchar(result);\n"
        "}\n"
    )


def ast(wire: bytes) -> tuple[dict[str, object], list[dict[str, object]]]:
    """Decode a new owned AST for each individual mutation.

    Returns:
        The parsed artifact and its mutable node list.

    """
    artifact = cast("dict[str, object]", json.loads(wire))
    return artifact, cast("list[dict[str, object]]", artifact["nodes"])


def changed_unary(wire: bytes, opposite: str) -> bytes:
    """Change exactly the unary spelling claim, keeping its source span.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    next(node for node in nodes if node["kind"] == UNARY)["operation"] = (
        opposite
    )
    return json.dumps(artifact).encode()


def control_kind(wire: bytes, original: str, opposite: str) -> bytes:
    """Relabel a control statement without changing any source extent.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    next(node for node in nodes if node["kind"] == original)["kind"] = opposite
    return json.dumps(artifact).encode()


def shifted_coordinates(wire: bytes, field: str) -> bytes:
    """Shift every source coordinate while leaving source bytes untouched.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    for node in nodes:
        span = cast("dict[str, dict[str, int]]", node["span"])
        for position in span.values():
            position[field] += 1
    return json.dumps(artifact).encode()


def changed_reference(wire: bytes) -> bytes:
    """Change the later a read to the existing same-width b declaration.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    uses = [node for node in nodes if node["kind"] == REFERENCE]
    symbol = next(
        node["reference"]
        for node in uses
        if str(node["reference"]).startswith("b@")
    )
    first, second = [
        node for node in uses if str(node["reference"]).startswith("a@")
    ]
    assert first["id"] != second["id"]
    second["reference"] = symbol
    return json.dumps(artifact).encode()


def remove_subtrees(
    artifact: dict[str, object],
    nodes: list[dict[str, object]],
    removed: set[object],
) -> bytes:
    """Remove selected subtrees and preserve contiguous node identities.

    Returns:
        The changed normalized artifact bytes.

    """
    for node in nodes:
        if node["parent"] in removed:
            removed.add(node["id"])
    survivors = [node for node in nodes if node["id"] not in removed]
    renumber = {node["id"]: index for index, node in enumerate(survivors, 1)}
    renumber[0] = 0
    for node in survivors:
        node["id"] = renumber[node["id"]]
        node["parent"] = renumber[node["parent"]]
    artifact["nodes"] = survivors
    return json.dumps(artifact).encode()


def without_unary(wire: bytes) -> bytes:
    """Drop the entire unary subtree and preserve contiguous node identities.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    removed = {next(node["id"] for node in nodes if node["kind"] == UNARY)}
    return remove_subtrees(artifact, nodes, removed)


def retained_right_literal(
    wire: bytes, parent_kind: str, name: str | None = None
) -> bytes:
    """Keep only the right-hand literal of a direct binary expression.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    parent = next(
        node
        for node in nodes
        if node["kind"] == parent_kind
        and (name is None or node.get("name") == name)
    )
    expression = next(node for node in nodes if node["parent"] == parent["id"])
    assert expression["kind"] == BINARY
    literal = next(
        node
        for node in nodes
        if node["parent"] == expression["id"] and node["kind"] == INTEGER
    )
    literal["parent"] = parent["id"]
    return remove_subtrees(artifact, nodes, {expression["id"]})


def changed_function(wire: bytes) -> bytes:
    """Substitute a function name not present in the source.

    Returns:
        The changed normalized artifact bytes.

    """
    artifact, nodes = ast(wire)
    nodes[0]["name"] = "different"
    return json.dumps(artifact).encode()


def output_as_return(wire: bytes) -> bytes:
    """Relabel the sole output statement as a leaf return.

    Returns:
        An artifact covering the output span with a false return node.

    """
    artifact, nodes = ast(wire)
    function, body, output, *_ = nodes
    assert output["kind"] == CALL
    artifact["nodes"] = [
        function,
        body,
        {
            "id": output["id"],
            "parent": output["parent"],
            "span": output["span"],
            "kind": "return-statement",
        },
    ]
    return json.dumps(artifact).encode()


def relabel_region(
    region: list[dict[str, object]], parents: tuple[int, ...]
) -> None:
    """Keep canonical preorder IDs and assign each new direct parent."""
    root = region[0]
    root_id = cast("int", root["id"])
    root_parent = root["parent"]
    for node_id, (node, parent) in enumerate(
        zip(region, parents, strict=True), root_id
    ):
        node["id"] = node_id
        node["parent"] = root_parent if parent < 0 else root_id + parent


def rotate_binary_region(
    region: list[dict[str, object]], *, left_nested: bool
) -> list[dict[str, object]]:
    """Rotate the two binary nodes and keep the three read subtrees.

    Returns:
        A differently grouped region with unchanged operand tokens.

    """
    root = region[0]
    inner = region[1 if left_nested else 3]
    assert root["kind"] == inner["kind"] == BINARY
    root["operation"], inner["operation"] = (
        inner["operation"],
        root["operation"],
    )
    span = cast("dict[str, object]", root["span"])
    middle = cast("dict[str, object]", region[4]["span"])
    if left_nested:
        inner["span"] = {"begin": middle["begin"], "end": span["end"]}
        indices = (0, 2, 3, 1, 4, 5, 6, 7)
        parents = (-1, 0, 1, 0, 3, 4, 3, 6)
    else:
        inner["span"] = {"begin": span["begin"], "end": middle["end"]}
        indices = (0, 3, 1, 2, 4, 5, 6, 7)
        parents = (-1, 0, 1, 2, 1, 4, 0, 6)
    reordered = [region[index] for index in indices]
    relabel_region(reordered, parents)
    return reordered


def regroup_three_operands(wire: bytes, *, left_nested: bool) -> bytes:
    """Rotate a three-operand AST while preserving every source token.

    Returns:
        Contradictory normalized bytes with a different unparenthesized tree.

    """
    artifact, nodes = ast(wire)
    declaration = next(
        node for node in nodes if node.get("name") == RESULT_NAME
    )
    start = next(
        index
        for index, node in enumerate(nodes)
        if node["parent"] == declaration["id"]
    )
    # Two binary nodes and three lvalue-to-rvalue/reference pairs.
    end = start + 8
    nodes[start:end] = rotate_binary_region(
        nodes[start:end], left_nested=left_nested
    )
    return json.dumps(artifact).encode()


def verify_genuine(source: Path, wire: bytes, expected: bytes) -> None:
    """Require genuine source to publish and run the actual capsule."""
    target = source.with_suffix(".malbolge")
    result = project(source, target, wire)
    assert result.returncode == 0, result.stderr
    executed = sp.run(
        [str(VM), str(target)],
        check=False,
        capture_output=True,
        shell=False,
        timeout=30,
    )
    assert executed.returncode == 0, executed.stderr
    assert executed.stdout == expected


def verify_refusal(source: Path, wire: bytes, label: str) -> None:
    """Reject an altered normalized artifact without writing a guest file."""
    target = source.with_name(f"{source.stem}-{label}.malbolge")
    result = project(source, target, wire)
    assert result.returncode != 0
    assert UNSUPPORTED in result.stderr
    assert not target.exists()


def verify_missing_source_refusal(source: Path, wire: bytes) -> None:
    """Refuse noncanonical geometry when no physical source is supplied."""
    target = source.with_suffix(".json-only.malbolge")
    result = project(source, target, wire, source_witness=False)
    assert result.returncode != 0
    assert UNSUPPORTED in result.stderr
    assert not target.exists()


def verify_operator_witness(
    source: Path, wire: bytes, *, needs_witness: bool
) -> None:
    """Execute a comment-bearing operator and check its witness boundary."""
    verify_genuine(source, wire, b"A")
    if needs_witness:
        verify_missing_source_refusal(source, wire)


def scalar_program(statements: tuple[str, ...]) -> str:
    """Build a closed source function around explicit C statements.

    Returns:
        Complete C source for the normative compiler regression.

    """
    return "\n".join((
        "#include <stdio.h>",
        "",
        "void emit(void) {",
        *(f"    {statement}" for statement in statements),
        "}",
        "",
    ))


def verify_coordinate_variant(source: Path, variant: str) -> None:
    """Execute a physical spelling and refuse both coordinate mutations."""
    _ = source.write_bytes(variant.encode("utf-8"))
    wire = normalized(source)
    verify_genuine(source, wire, b"A")
    for field in ("line", "column"):
        verify_refusal(source, shifted_coordinates(wire, field), field)


def source_digest_for(wire: bytes, source: Path) -> bytes:
    """Preserve the normalized nodes but bind metadata to new source bytes.

    Returns:
        The contradictory artifact with the actual source digest.

    """
    artifact, _ = ast(wire)
    metadata = cast("dict[str, object]", artifact["source"])
    metadata["sha256"] = hashlib.sha256(source.read_bytes()).hexdigest()
    return json.dumps(artifact).encode()


def translation_unit_with(text: str, *, before: bool) -> str:
    """Insert one complete top-level line before or after a fixed function.

    Returns:
        The complete C source with identical function offsets for equal widths.

    """
    header = "#include <stdio.h>\n"
    body = "void emit(void) { putchar(65); }\n"
    inserted = f"{text}\n"
    return header + (inserted + body if before else body + inserted)


def verify_omitted_top_level(
    source: Path, effect: str, *, before: bool
) -> None:
    """Replace a comment without shifting function coordinates, then refuse."""
    comment = "//" + " " * (len(effect) - 2)
    _ = source.write_text(
        translation_unit_with(comment, before=before), encoding="utf-8"
    )
    wire = normalized(source)
    verify_genuine(source, wire, b"A")
    _ = source.write_text(
        translation_unit_with(effect, before=before), encoding="utf-8"
    )
    verify_refusal(source, normalized(source), "actual-unlowered")
    verify_refusal(source, source_digest_for(wire, source), "omitted-effect")


def verify_character_forgeries(source: Path, wire: bytes) -> None:
    """Refuse inconsistent character metadata as well as a forged value."""
    for field, value in (
        ("literal", "66"),
        ("constant_integer", "66"),
        ("type", "u32"),
        ("kind", INTEGER),
    ):
        artifact, nodes = ast(wire)
        leaf = next(node for node in nodes if node["kind"] == CHARACTER)
        leaf[field] = value
        verify_refusal(source, json.dumps(artifact).encode(), field)
    artifact, nodes = ast(wire)
    leaf = next(node for node in nodes if node["kind"] == CHARACTER)
    leaf["literal"] = leaf["constant_integer"] = "66"
    verify_refusal(source, json.dumps(artifact).encode(), "both-values")


@final
class SourceScalarProvenanceTests(unittest.TestCase):
    """Exercise real C source and finite contradictory AST claims."""

    def test_source_bound_scalar_effects(self) -> None:
        """Four genuine programs run; three forgeries of each fail closed."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            directory = Path(scratch)
            for index, (step, opposite, expected) in enumerate(CASES):
                with self.subTest(step=step):
                    source = directory / f"unary-{index}.c"
                    _ = source.write_text(source_text(step), encoding="utf-8")
                    wire = normalized(source)
                    verify_genuine(source, wire, expected)
                    verify_refusal(
                        source, changed_unary(wire, opposite), "unary"
                    )
                    verify_refusal(source, changed_reference(wire), "reference")
                    verify_refusal(source, without_unary(wire), "omission")

    def test_effect_cannot_be_relabeled_as_return(self) -> None:
        """Authenticate effect-free leaf statements before publication."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            directory = Path(scratch)
            source = directory / "output.c"
            _ = source.write_text(
                "#include <stdio.h>\nvoid emit(void) { putchar(65); }\n",
                encoding="utf-8",
            )
            wire = normalized(source)
            verify_genuine(source, wire, b"A")
            verify_refusal(source, output_as_return(wire), "false-return")
            verify_refusal(source, changed_function(wire), "false-name")

            source = directory / "return.c"
            _ = source.write_text(
                "void emit(void) { ; return; }\n", encoding="utf-8"
            )
            verify_genuine(source, normalized(source), b"")

    def test_physical_source_coordinates(self) -> None:
        """Match genuine Clang byte columns and reject shifted coordinates."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = source_text("++a")
        variants = (
            original,
            original.replace("\n", "\r\n"),
            original.replace("\n", "\r"),
            original.replace("    ", "\t"),
            original.replace("keep this comment", "café π"),
            "\ufeff" + original,
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            directory = Path(scratch)
            for index, variant in enumerate(variants):
                with self.subTest(variant=index):
                    source = directory / f"coordinates-{index}.c"
                    verify_coordinate_variant(source, variant)

    def test_if_and_while_keywords(self) -> None:
        """Prove single-execution and repeated bodies from original C tokens."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            directory = Path(scratch)
            for keyword, opposite, expected in (
                ("if", "while", b"A"),
                ("while", "if", b"B"),
            ):
                with self.subTest(keyword=keyword):
                    source = directory / f"{keyword}-kind.c"
                    _ = source.write_text(
                        scalar_program((
                            "unsigned a = 0U;",
                            "unsigned b = 64U;",
                            f"{keyword} (a < 2U) {{",
                            "    a += 1U;",
                            "}",
                            "unsigned result = a + b;",
                            "putchar(result);",
                        )),
                        encoding="utf-8",
                    )
                    wire = normalized(source)
                    verify_genuine(source, wire, expected)
                    verify_refusal(
                        source,
                        control_kind(
                            wire,
                            f"{keyword}-statement",
                            f"{opposite}-statement",
                        ),
                        "false-control",
                    )

    def test_condition_must_cover_the_whole_predicate(self) -> None:
        """A retained genuine literal is not proof of the full condition."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "predicate.c"
            _ = source.write_text(
                scalar_program((
                    "unsigned a = 0U;",
                    "unsigned b = 64U;",
                    "if (a > 2U) {",
                    "    a += 1U;",
                    "}",
                    "unsigned result = a + b;",
                    "putchar(result);",
                )),
                encoding="utf-8",
            )
            wire = normalized(source)
            verify_genuine(source, wire, b"@")
            verify_refusal(
                source,
                retained_right_literal(wire, "if-statement"),
                "truncated",
            )

    def test_initializer_must_cover_the_whole_expression(self) -> None:
        """Authenticate both the initializer and every declared local."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "initializer.c"
            _ = source.write_text(
                scalar_program((
                    "unsigned base = 60U;",
                    "unsigned a = base + 1U;",
                    "unsigned b = 4U;",
                    "unsigned result = a + b;",
                    "putchar(result);",
                )),
                encoding="utf-8",
            )
            wire = normalized(source)
            verify_genuine(source, wire, b"A")
            verify_refusal(
                source,
                retained_right_literal(wire, "variable-declaration", "a"),
                "truncated-initializer",
            )

    def test_complete_translation_unit(self) -> None:
        """Refuse macro and function effects outside normalized roots."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            ("macro", "#define putchar(x) putchar((x)+1)", True),
            ("prefix", "int putchar(int value) { return value; }", True),
            ("suffix", "int putchar(int value) { return value; }", False),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for name, effect, before in cases:
                with self.subTest(case=name):
                    source = Path(scratch) / f"{name}.c"
                    verify_omitted_top_level(source, effect, before=before)

    def test_source_bound_integer_literal_type(self) -> None:
        """A same-value suffix must not change the arithmetic width."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            (
                "comparison",
                (
                    "unsigned a = 1U;",
                    "unsigned out = 64U;",
                    "if ((a + 4294967295U) == 0U) { out += 1U; }",
                    "putchar(out);",
                ),
                b"A",
            ),
            (
                "shift",
                (
                    "unsigned a = 1U;",
                    "unsigned out = (a + 4294967295U) >> 31U;",
                    "putchar(out);",
                ),
                b"\x00",
            ),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for name, statements, expected in cases:
                with self.subTest(case=name):
                    source = Path(scratch) / f"{name}.c"
                    original = scalar_program(statements)
                    _ = source.write_text(original, encoding="utf-8")
                    wire = normalized(source)
                    verify_genuine(source, wire, expected)
                    _ = source.write_text(
                        original.replace("4294967295U", "4294967295L"),
                        encoding="utf-8",
                    )
                    verify_refusal(source, normalized(source), "wide-source")
                    verify_refusal(
                        source, source_digest_for(wire, source), "false-width"
                    )

    def test_source_bound_character_literals(self) -> None:
        """Restore ordinary characters but refuse false value/type claims."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            ("'A'", b"A"),
            (r"'\101'", b"A"),
            (r"'\x41'", b"A"),
            (r"'\u0041'", b"A"),
            (r"'\0'", b"\x00"),
            (r"'\r'", b"\r"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, (token, expected) in enumerate(cases):
                with self.subTest(token=token):
                    source = Path(scratch) / f"character-{index}.c"
                    _ = source.write_text(
                        scalar_program((f"putchar({token});",)),
                        encoding="utf-8",
                    )
                    wire = normalized(source)
                    verify_genuine(source, wire, expected)
                    verify_character_forgeries(source, wire)

    def test_scalar_declaration_spellings(self) -> None:
        """Preserve actual shared-prefix and uninitialized declarator forms."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        forms = (
            ("unsigned a = 60U, b = 4U;",),
            ("unsigned a;", "unsigned b = 4U;", "a = 60U;"),
            ("unsigned int a = 60U;", "unsigned int b = 4U;"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, form in enumerate(forms):
                with self.subTest(form=form):
                    source = Path(scratch) / f"declaration-{index}.c"
                    _ = source.write_text(
                        scalar_program((
                            *form,
                            "++a;",
                            "unsigned result = a + b;",
                            "putchar(result);",
                        )),
                        encoding="utf-8",
                    )
                    verify_genuine(source, normalized(source), b"A")

    def test_c32_unsigned_long_declarations(self) -> None:
        """Preserve C32 long spellings and reject wider local arithmetic."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, spelling in enumerate((
                "unsigned long",
                "long /* width */ unsigned int",
            )):
                with self.subTest(spelling=spelling):
                    source = Path(scratch) / f"long-{index}.c"
                    _ = source.write_text(
                        scalar_program((
                            f"{spelling} a = 60UL;",
                            f"{spelling} b = 4UL;",
                            "++a;",
                            f"{spelling} result = a + b;",
                            "putchar(result);",
                        )),
                        encoding="utf-8",
                    )
                    verify_genuine(source, normalized(source), b"A")
            wider = Path(scratch) / "wider.c"
            _ = wider.write_text(
                scalar_program((
                    "unsigned long long a = 60ULL, b = 4ULL;",
                    "++a;",
                    "unsigned long long result = a + b;",
                    "putchar(result);",
                )),
                encoding="utf-8",
            )
            verify_refusal(wider, normalized(wider), "wide-type")

    def test_source_authenticated_unsigned_identity_casts(self) -> None:
        """Preserve all 32 bits across explicitly typed unsigned operands."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            ("(unsigned)(a + b)", b"A"),
            ("(unsigned long)(a + b)", b"A"),
            ("(long /* width */ unsigned int)(a + b)", b"A"),
            ("(unsigned)a", b"="),
            ("(unsigned long)65U", b"A"),
            ("((unsigned)(a + 4294967295U)) & 255U", b"<"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, (expression, expected) in enumerate(cases):
                with self.subTest(expression=expression):
                    source = Path(scratch) / f"identity-{index}.c"
                    _ = source.write_text(
                        scalar_program((
                            "unsigned a = 60U;",
                            "unsigned b = 4U;",
                            "++a;",
                            f"unsigned result = {expression};",
                            "putchar(result);",
                        )),
                        encoding="utf-8",
                    )
                    wire = normalized(source)
                    verify_genuine(source, wire, expected)
                    verify_missing_source_refusal(source, wire)

    def test_unsigned_identity_cast_rejects_forged_metadata(self) -> None:
        """Neither a forged cast value nor unrelated type may publish."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "cast.c"
            original = scalar_program((
                "unsigned a = 60U;",
                "unsigned b = 4U;",
                "++a;",
                "unsigned result = (unsigned)65U;",
                "putchar(result);",
            ))
            _ = source.write_text(original, encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"A")
            for field, value in (
                ("constant_integer", "66"),
                ("type", "i32"),
                ("operation", "lvalue-to-rvalue"),
                ("name", "forged"),
            ):
                artifact, nodes = ast(wire)
                identity = next(
                    node for node in nodes if node.get("operation") == "no-op"
                )
                identity[field] = value
                verify_refusal(source, json.dumps(artifact).encode(), field)
            # Keep every source coordinate fixed while changing signedness.
            _ = source.write_text(
                original.replace("(unsigned)", "(signed  )"), encoding="utf-8"
            )
            verify_refusal(
                source, source_digest_for(wire, source), "false-cast-spelling"
            )
            _ = source.write_text(
                original.replace("(unsigned)", "(unsigned long long)"),
                encoding="utf-8",
            )
            verify_refusal(source, normalized(source), "wide-cast")

    def test_signed_local_narrowing_rejects_forged_evidence(self) -> None:
        """Bind one signed read, aliases, narrowing and every output call."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = scalar_program((
            "int current = getchar();",
            "int saved = current;",
            "putchar((unsigned char)current);",
            "putchar(putchar(putchar((unsigned char)saved)));",
        ))
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "signed-local.c"
            _ = source.write_text(original, encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff" * 4)
            verify_missing_source_refusal(source, wire)
            for node_id, field, value in (
                (29, "type", "i32"),
                (29, "operation", "no-op"),
                (28, "parent", 19),
                (31, "reference", "current@46"),
                (19, "constant_integer", "0"),
            ):
                with self.subTest(node=node_id, field=field):
                    artifact, nodes = ast(wire)
                    node = next(node for node in nodes if node["id"] == node_id)
                    node[field] = value
                    verify_refusal(
                        source,
                        json.dumps(artifact).encode(),
                        f"{node_id}-{field}",
                    )
            artifact, nodes = ast(wire)
            verify_refusal(
                source, remove_subtrees(artifact, nodes, {19}), "omitted-output"
            )
            _ = source.write_text(
                original.replace("(unsigned char)", "(signed   char)"),
                encoding="utf-8",
            )
            verify_refusal(
                source, source_digest_for(wire, source), "false-narrowing"
            )

    def test_signed_local_narrowing_rejects_unproved_effects(self) -> None:
        """The single-resident-byte mode keeps its closed effect bounds."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            ("putchar((unsigned char)(current + 1));",),
            ("putchar(" * 17 + "(unsigned char)current" + ")" * 17 + ";",),
            ("putchar((unsigned char)current);",) * 17,
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, statements in enumerate(cases):
                with self.subTest(case=index):
                    source = Path(scratch) / f"effect-{index}.c"
                    _ = source.write_text(
                        scalar_program((
                            "int current = getchar();",
                            *statements,
                        )),
                        encoding="utf-8",
                    )
                    verify_refusal(source, normalized(source), "unproved")

    def test_signed_local_discard_schedule_rejects_forged_evidence(
        self,
    ) -> None:
        """Bind discarded reads to both source ends and reject omissions."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = scalar_program((
            "getchar();",
            "int current = getchar();",
            "putchar((unsigned char)current);",
            "getchar();",
        ))
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "discarded.c"
            _ = source.write_text(original, encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff")
            verify_missing_source_refusal(source, wire)
            _, nodes = ast(wire)
            calls = [
                node
                for node in nodes
                if node.get("kind") == "call-expression"
                and node.get("reference") == "external:getchar"
            ]
            self.assertEqual(len(calls), 3)
            for call in (calls[0], calls[-1]):
                node_id = cast("int", call["id"])
                artifact, nodes = ast(wire)
                verify_refusal(
                    source,
                    remove_subtrees(artifact, nodes, {node_id}),
                    f"omitted-read-{node_id}",
                )
            _ = source.write_text(
                original.replace("getchar();", "getchar() ", 1),
                encoding="utf-8",
            )
            verify_refusal(
                source, source_digest_for(wire, source), "missing-semicolon"
            )

    def test_signed_local_discard_schedule_rejects_outside_bounds(self) -> None:
        """The bounded schedule cannot admit excess reads or reorder I/O."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        center = ("int current = getchar();", "putchar(current);")
        cases = (
            ("getchar();",) * 11 + center,
            ("getchar();",) * 10 + center + ("getchar();",) * 6,
            center + ("getchar();",) * 16,
            (*center, "getchar();", "putchar(current);"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, statements in enumerate(cases):
                with self.subTest(case=index):
                    source = Path(scratch) / f"schedule-{index}.c"
                    _ = source.write_text(
                        scalar_program(statements), encoding="utf-8"
                    )
                    verify_refusal(source, normalized(source), "unproved")

    def test_signed_local_rebinding_rejects_forged_identity(self) -> None:
        """An overwritten binding must not retroactively update its aliases."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = scalar_program((
            "int first = getchar();",
            "int saved = first;",
            "saved = getchar();",
            "int current = saved;",
            "putchar(current);",
            "putchar(putchar((unsigned char)saved));",
        ))
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "rebinding.c"
            _ = source.write_text(original, encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff" * 3)
            verify_missing_source_refusal(source, wire)
            _, nodes = ast(wire)
            first = next(
                node["reference"]
                for node in nodes
                if node.get("kind") == "variable-declaration"
                and node.get("name") == "first"
            )
            for node_id in (13, 20, 25, 35):
                with self.subTest(node=node_id):
                    artifact, nodes = ast(wire)
                    node = next(node for node in nodes if node["id"] == node_id)
                    self.assertEqual(node["kind"], REFERENCE)
                    node["reference"] = first
                    verify_refusal(
                        source,
                        json.dumps(artifact).encode(),
                        f"stale-{node_id}",
                    )
            artifact, nodes = ast(wire)
            verify_refusal(
                source, remove_subtrees(artifact, nodes, {12}), "omitted-read"
            )

    def test_signed_local_double_cluster_rejects_forged_identity(self) -> None:
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = scalar_program((
            "getchar();",
            "int first = getchar();",
            "int saved = first;",
            "putchar(saved);",
            "getchar();",
            "int second = getchar();",
            "saved = second;",
            "putchar(saved);",
            "getchar();",
        ))
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "double-local.c"
            _ = source.write_text(original, encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff\xff")
            verify_missing_source_refusal(source, wire)
            _, nodes = ast(wire)
            first = next(
                node["reference"]
                for node in nodes
                if node.get("kind") == "variable-declaration"
                and node.get("name") == "first"
            )
            # Changing the copy's origin or the last output must not cause
            # a source-authenticated second read to reuse the first byte.
            reference_ids = [
                cast("int", node["id"])
                for node in nodes
                if node.get("kind") == REFERENCE
                and isinstance(node.get("reference"), str)
                and not cast("str", node["reference"]).startswith("external:")
            ]
            for node_id in reference_ids[-2:]:
                with self.subTest(node=node_id):
                    artifact, nodes = ast(wire)
                    node = next(node for node in nodes if node["id"] == node_id)
                    node["reference"] = first
                    verify_refusal(
                        source,
                        json.dumps(artifact).encode(),
                        f"stale-{node_id}",
                    )
            artifact, nodes = ast(wire)
            second = next(
                cast("int", node["parent"])
                for node in nodes
                if node.get("kind") == "variable-declaration"
                and node.get("name") == "second"
            )
            verify_refusal(
                source, remove_subtrees(artifact, nodes, {second}), "omitted"
            )
            _, nodes = ast(wire)
            read_ids = [
                cast("int", node["id"])
                for node in nodes
                if node.get("kind") == "call-expression"
                and node.get("reference") == "external:getchar"
            ]
            self.assertEqual(len(read_ids), 5)
            for node_id in (read_ids[0], read_ids[2], read_ids[4]):
                with self.subTest(omitted=node_id):
                    artifact, nodes = ast(wire)
                    verify_refusal(
                        source,
                        remove_subtrees(artifact, nodes, {node_id}),
                        f"omitted-discard-{node_id}",
                    )

    def test_signed_fresh_clusters_require_every_original_effect(self) -> None:
        """Reject removed effects and stale aliases in fresh-pair schedules."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = scalar_program((
            "getchar();",
            "int first = getchar();",
            "int saved = first;",
            "putchar(saved);",
            "getchar();",
            "int second = getchar();",
            "saved = second;",
            "putchar(saved);",
            "getchar();",
            "int third = getchar();",
            "saved = third;",
            "putchar(putchar(saved));",
            "getchar();",
        ))
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "fresh-pair.c"
            _ = source.write_text(original, encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff" * 4)
            verify_missing_source_refusal(source, wire)
            _, nodes = ast(wire)
            read_ids = [
                node["id"]
                for node in nodes
                if node.get("kind") == CALL
                and node.get("reference") == "external:getchar"
            ]
            write_ids = [
                node["id"]
                for node in nodes
                if node.get("kind") == CALL
                and node.get("reference") == "external:putchar"
            ]
            self.assertEqual(len(read_ids), 7)
            self.assertEqual(len(write_ids), 4)
            for node_id in (*read_ids, *write_ids):
                with self.subTest(omitted=node_id):
                    artifact, nodes = ast(wire)
                    verify_refusal(
                        source,
                        remove_subtrees(artifact, nodes, {node_id}),
                        f"omitted-{node_id}",
                    )
            artifact, nodes = ast(wire)
            first = next(
                node["reference"]
                for node in nodes
                if node.get("kind") == "variable-declaration"
                and node.get("name") == "first"
            )
            last = next(
                node
                for node in reversed(nodes)
                if node.get("kind") == REFERENCE
                and str(node.get("reference")).startswith("saved@")
            )
            last["reference"] = first
            verify_refusal(source, json.dumps(artifact).encode(), "stale-first")

    def test_saved_signed_reads_require_original_bindings(self) -> None:
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        statements = (
            "int left = getchar();",
            "int right = getchar();",
            "putchar(right);",
            "putchar(left);",
            "putchar(right);",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "saved.c"
            _ = source.write_text(scalar_program(statements), encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff" * 3)
            verify_missing_source_refusal(source, wire)
            _, nodes = ast(wire)
            effect_ids = [
                node["id"]
                for node in nodes
                if node.get("kind") == CALL
                and node.get("reference")
                in {"external:getchar", "external:putchar"}
            ]
            self.assertEqual(len(effect_ids), 5)
            for node_id in effect_ids:
                artifact, nodes = ast(wire)
                verify_refusal(
                    source,
                    remove_subtrees(artifact, nodes, {node_id}),
                    f"omitted-saved-{node_id}",
                )
            artifact, nodes = ast(wire)
            left = next(
                node["reference"]
                for node in nodes
                if node.get("kind") == "variable-declaration"
                and node.get("name") == "left"
            )
            last = next(
                node
                for node in reversed(nodes)
                if node.get("kind") == REFERENCE
                and str(node.get("reference")).startswith("right@")
            )
            last["reference"] = left
            verify_refusal(
                source, json.dumps(artifact).encode(), "forged-saved-binding"
            )
            for index, extra in enumerate((
                "putchar(left + right);",
                "right = getchar();",
                "putchar(getchar());",
            )):
                _ = source.write_text(
                    scalar_program((*statements, extra)), encoding="utf-8"
                )
                verify_refusal(
                    source, normalized(source), f"unsupported-saved-{index}"
                )
            _ = source.write_text(
                scalar_program((
                    *statements[:2],
                    *("putchar(left);", "putchar(right);") * 9,
                )),
                encoding="utf-8",
            )
            verify_refusal(source, normalized(source), "oversized-saved")

    def test_interleaved_retained_signed_reads_prove_every_effect(self) -> None:
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        statements = (
            "getchar();",
            "int first = getchar();",
            "putchar(first);",
            "getchar();",
            "int second = getchar();",
            "putchar(second);",
            "putchar(first);",
            "int third = getchar();",
            "putchar(putchar((unsigned char)second));",
            "putchar(third);",
            "putchar(first);",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "retained.c"
            _ = source.write_text(scalar_program(statements), encoding="utf-8")
            wire = normalized(source)
            verify_genuine(source, wire, b"\xff" * 7)
            verify_missing_source_refusal(source, wire)
            _, nodes = ast(wire)
            effect_ids = [
                node["id"]
                for node in nodes
                if node.get("kind") == CALL
                and node.get("reference")
                in {"external:getchar", "external:putchar"}
            ]
            self.assertEqual(len(effect_ids), 12)
            for node_id in effect_ids:
                with self.subTest(omitted=node_id):
                    artifact, nodes = ast(wire)
                    verify_refusal(
                        source,
                        remove_subtrees(artifact, nodes, {node_id}),
                        f"omitted-retained-{node_id}",
                    )
            artifact, nodes = ast(wire)
            third = next(
                node["reference"]
                for node in nodes
                if node.get("kind") == "variable-declaration"
                and node.get("name") == "third"
            )
            early = next(
                node
                for node in nodes
                if node.get("kind") == REFERENCE
                and str(node.get("reference")).startswith("first@")
            )
            early["reference"] = third
            verify_refusal(
                source, json.dumps(artifact).encode(), "future-retained-binding"
            )
            for index, invalid in enumerate((
                (*statements, "getchar();"),
                ("getchar();", *("getchar();",) * 10, *statements[1:]),
                (*statements[:4], *("getchar();",) * 6, *statements[4:]),
                (*statements[:4], "putchar(first);", *statements[4:]),
                (*statements, "first = getchar();"),
                (*statements, "putchar(first + third);"),
                (*statements[:2], *("putchar(first);",) * 4, *statements[3:]),
                (
                    *(f"int value{i} = getchar();" for i in range(9)),
                    *(f"putchar(value{i});" for i in reversed(range(9))),
                ),
            )):
                _ = source.write_text(scalar_program(invalid), encoding="utf-8")
                verify_refusal(
                    source, normalized(source), f"unsupported-retained-{index}"
                )

    def test_signed_dead_tail_requires_every_original_effect(self) -> None:
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            (
                ("getchar();", "putchar(putchar(getchar()));", "getchar();"),
                2,
                3,
            ),
            (
                (
                    "int current = getchar();",
                    "putchar(current);",
                    "putchar(putchar(putchar(current)));",
                    "current = getchar();",
                    "getchar();",
                ),
                4,
                3,
            ),
            (
                (
                    "int current = getchar();",
                    "putchar(current);",
                    "current = getchar();",
                    "putchar(putchar(current));",
                    "current = getchar();",
                    "getchar();",
                ),
                3,
                4,
            ),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, (statements, output_count, read_count) in enumerate(
                cases
            ):
                with self.subTest(case=index):
                    source = Path(scratch) / f"dead-tail-{index}.c"
                    _ = source.write_text(
                        scalar_program(statements), encoding="utf-8"
                    )
                    wire = normalized(source)
                    verify_genuine(source, wire, b"\xff" * output_count)
                    verify_missing_source_refusal(source, wire)
                    _, nodes = ast(wire)
                    reads = [
                        cast("int", node["id"])
                        for node in nodes
                        if node.get("kind") == "call-expression"
                        and node.get("reference") == "external:getchar"
                    ]
                    self.assertEqual(len(reads), read_count)
                    for read_id in reads:
                        artifact, nodes = ast(wire)
                        verify_refusal(
                            source,
                            remove_subtrees(artifact, nodes, {read_id}),
                            f"omitted-read-{read_id}",
                        )

    def test_signed_local_rebinding_rejects_live_prior_input(self) -> None:
        """Reject stale values, unlinked reads and excess output clusters."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            (
                "int current = getchar();",
                "int saved = current;",
                "current = getchar();",
                "putchar(saved);",
                "putchar(current);",
            ),
            (
                "int first = getchar();",
                "int current = getchar();",
                "current = first;",
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                "int saved = current;",
                "putchar(current);",
                "current = getchar();",
                "putchar(saved);",
            ),
            (
                "int current = getchar();",
                *("putchar(current);",) * 4,
                "current = getchar();",
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                "putchar(current);",
                "current = getchar();",
                *("putchar(current);",) * 17,
            ),
            (
                *("getchar();",) * 11,
                "int current = getchar();",
                "putchar(current);",
                "current = getchar();",
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                "putchar(current);",
                "current = getchar();",
                "putchar(current);",
                *("getchar();",) * 17,
            ),
            (
                "int current = getchar();",
                "putchar(current);",
                *("current = getchar();", "putchar(current);") * 8,
            ),
            (
                "int current = getchar();",
                "putchar(current);",
                *("current = getchar();",) * 8,
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                *("current = getchar();",) * 11,
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                "getchar();",
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                "getchar();",
                "int saved = current;",
                "current = getchar();",
                "putchar(saved);",
                "putchar(current);",
            ),
            (
                "int current = getchar();",
                *("getchar();",) * 10,
                "current = getchar();",
                "putchar(current);",
            ),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, statements in enumerate(cases):
                with self.subTest(case=index):
                    source = Path(scratch) / f"rebinding-{index}.c"
                    _ = source.write_text(
                        scalar_program(statements), encoding="utf-8"
                    )
                    verify_refusal(source, normalized(source), "unlinked")

    def test_three_ordered_signed_rebindings_publish(self) -> None:
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        statements = (
            "int current = getchar();",
            "putchar(current);",
            "current = getchar();",
            "putchar(current);",
            "current = getchar();",
            "putchar(current);",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "ordered-rebindings.c"
            _ = source.write_text(scalar_program(statements), encoding="utf-8")
            verify_genuine(source, normalized(source), b"\xff" * 3)

    def test_c32_unsigned_cast_fibonacci_stream(self) -> None:
        """Compile the whole bounded recurrence with explicit identity casts."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = (
            ROOT
            / "tests/compiler/c-frontend/accepted"
            / "local_masked_fibonacci_branch_stream.c"
        ).read_text(encoding="utf-8")
        variant = original.replace(
            "(a + b) & 255U", "(unsigned long)(a + b) & 255U"
        ).replace("a = b;", "a = (unsigned)b;")
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "cast-fibonacci.c"
            _ = source.write_text(variant, encoding="utf-8")
            verify_genuine(
                source,
                normalized(source),
                bytes.fromhex("02191f08170f020d03101303"),
            )

    def test_c32_unsigned_long_loop_and_branch(self) -> None:
        """Run the complete bounded Fibonacci stream with C32 long locals."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = (
            ROOT
            / "tests/compiler/c-frontend/accepted"
            / "local_masked_fibonacci_branch_stream.c"
        ).read_text(encoding="utf-8")
        variant = original.replace("unsigned ", "unsigned long ")
        variant = re.sub(r"(?<=[0-9A-F])U\b", "UL", variant)
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            source = Path(scratch) / "long-fibonacci.c"
            _ = source.write_text(variant, encoding="utf-8")
            verify_genuine(
                source,
                normalized(source),
                bytes.fromhex("02191f08170f020d03101303"),
            )


@final
class SourceCommentTriviaTests(unittest.TestCase):
    """Authenticate physical comments without accepting hidden effects."""

    def test_multiline_comments_before_includes(self) -> None:
        """Block comments do not obstruct a trusted include directive."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = source_text("++a")
        prefixes = (
            "/* documentation\n   continues */ ",
            "#include <stdlib.h>\r\n/* first\r\n */ /* second */ ",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, prefix in enumerate(prefixes):
                with self.subTest(prefix=prefix):
                    source = Path(scratch) / f"preamble-{index}.c"
                    _ = source.write_text(prefix + original, encoding="utf-8")
                    verify_genuine(source, normalized(source), b"A")

    def test_multiline_comments_inside_includes(self) -> None:
        """Block comments can span physical lines inside trusted directives."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = source_text("++a")
        directives = (
            "# /* before\n keyword */ include <stdio.h>",
            "#include /* before\n header */ <stdio.h>",
            "#include <stdio.h> /* after\n header */",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, directive in enumerate(directives):
                with self.subTest(directive=directive):
                    source = Path(scratch) / f"directive-{index}.c"
                    text = original.replace("#include <stdio.h>", directive)
                    _ = source.write_text(text, encoding="utf-8")
                    verify_genuine(source, normalized(source), b"A")

    def test_literal_backslashes_in_comments(self) -> None:
        """Distinguish ordinary comment bytes from possible line splices."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        original = source_text("++a")
        line = "The next statement changes the result by exactly one."
        variants = (
            original.replace("keep this comment", r"path C:\src\file.c"),
            original.replace(line, r"path C:\src\file.c"),
            original + "// terminal path C:\\",
            original + "// terminal path C:\\ ",
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, variant in enumerate(variants):
                source = Path(scratch) / f"literal-{index}.c"
                with self.subTest(variant=variant):
                    _ = source.write_text(variant, encoding="utf-8")
                    verify_genuine(source, normalized(source), b"A")
            line_splice = Path(scratch) / "line-splice.c"
            _ = line_splice.write_text(
                original.replace(line, "possible splice\\\n    ++a;"),
                encoding="utf-8",
            )
            rejected = normalize_result(line_splice)
            assert rejected.returncode != 0
            assert LINE_SPLICE_DIAGNOSTIC in rejected.stderr
            block_splice = Path(scratch) / "block-splice.c"
            _ = block_splice.write_text(
                original.replace(
                    "keep this comment", "close *\\\n/ ++a; /* rest"
                ),
                encoding="utf-8",
            )
            verify_refusal(
                block_splice, normalized(block_splice), "block-splice"
            )


@final
class SourceOperatorTriviaTests(unittest.TestCase):
    """Exercise source-only acceptance of complete C operator trivia."""

    def test_operator_comments_preserve_source_effects(self) -> None:
        """Comments around real unary and binary operators preserve effects."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        variants = (
            ("++ /* prefix */ a;", "a /* left */ + /* right */ b", True),
            ("a /* postfix */ ++;", "a + // continued\n        b", True),
            ("++a;", "a // before operator\n        + b", False),
            ("++ // prefix\n        a;", "a + b", True),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, (step, expression, needs_witness) in enumerate(variants):
                with self.subTest(step=step, expression=expression):
                    source = Path(scratch) / f"operator-comment-{index}.c"
                    _ = source.write_text(
                        scalar_program((
                            "unsigned a = 60U;",
                            "unsigned b = 4U;",
                            step,
                            f"unsigned result = {expression};",
                            "putchar(result);",
                        )),
                        encoding="utf-8",
                    )
                    wire = normalized(source)
                    verify_operator_witness(
                        source, wire, needs_witness=needs_witness
                    )
                    verify_refusal(
                        source, changed_unary(wire, "--"), "wrong-unary"
                    )
                    artifact, nodes = ast(wire)
                    binary = next(
                        node for node in nodes if node["kind"] == BINARY
                    )
                    binary["operation"] = "-"
                    verify_refusal(
                        source, json.dumps(artifact).encode(), "wrong-binary"
                    )

    def test_compound_assignment_comments_preserve_effects(self) -> None:
        """Source-bound compound assignment reads and writes exactly once."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            (60, "a /* left */ += /* right */ b;", "-=", b"@"),
            (60, "a -= // continued\n        b;", "+=", b"8"),
            (32, "a /* left */ <<= 1U;", ">>=", b"@"),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, (initial, statement, opposite, expected) in enumerate(
                cases
            ):
                with self.subTest(statement=statement):
                    source = Path(scratch) / f"compound-comment-{index}.c"
                    _ = source.write_text(
                        scalar_program((
                            f"unsigned a = {initial}U;",
                            "unsigned b = 4U;",
                            statement,
                            "putchar(a);",
                        )),
                        encoding="utf-8",
                    )
                    wire = normalized(source)
                    verify_genuine(source, wire, expected)
                    verify_missing_source_refusal(source, wire)
                    artifact, nodes = ast(wire)
                    assignment = next(
                        node for node in nodes if node["kind"] == COMPOUND
                    )
                    assignment["operation"] = opposite
                    verify_refusal(
                        source, json.dumps(artifact).encode(), "wrong-compound"
                    )


@dataclass(frozen=True, slots=True)
class OperatorCase:
    """A genuine grouping and its explicitly parenthesized alternative."""

    values: tuple[int, int, int]
    expression: str
    expected: bytes
    grouped: str
    alternative: bytes
    left_nested: bool = dataclass_field(kw_only=True)


def grouping_source(source: Path, case: OperatorCase, expression: str) -> bytes:
    """Normalize a complete source program with one selected expression.

    Returns:
        Pinned Clang artifact bytes for the complete original C source.

    """
    declarations = tuple(
        f"unsigned {name} = {value}U;"
        for name, value in zip("abc", case.values, strict=True)
    )
    _ = source.write_text(
        scalar_program((
            *declarations,
            f"unsigned result = {expression};",
            "putchar(result);",
        )),
        encoding="utf-8",
    )
    return normalized(source)


@final
class SourceGroupingTests(unittest.TestCase):
    """Check expression grouping rather than merely the source token gaps."""

    def test_source_bound_operator_grouping(self) -> None:
        """Real C precedence, associativity and explicit grouping agree."""
        if not all(path.is_file() for path in (FRONTEND, ADAPTER, LAYOUT, VM)):
            self.skipTest("pinned C compiler binaries are not built")
        cases = (
            OperatorCase(
                (1, 32, 2),
                "a + b * c",
                b"A",
                "(a + b) * c",
                b"B",
                left_nested=False,
            ),
            OperatorCase(
                (2, 32, 1),
                "a * b + c",
                b"A",
                "a * (b + c)",
                b"B",
                left_nested=True,
            ),
            OperatorCase(
                (130, 64, 1),
                "a - b - c",
                b"A",
                "a - (b - c)",
                b"C",
                left_nested=True,
            ),
            OperatorCase(
                (3, 64, 65),
                "a ^ b & c",
                b"C",
                "(a ^ b) & c",
                b"A",
                left_nested=False,
            ),
        )
        with tempfile.TemporaryDirectory(dir=ROOT / ".temp") as scratch:
            for index, case in enumerate(cases):
                with self.subTest(expression=case.expression):
                    source = Path(scratch) / f"operator-{index}.c"
                    wire = grouping_source(source, case, case.expression)
                    verify_genuine(source, wire, case.expected)
                    verify_refusal(
                        source,
                        regroup_three_operands(
                            wire, left_nested=case.left_nested
                        ),
                        "regrouped",
                    )
                    control = Path(scratch) / f"operator-{index}-grouped.c"
                    verify_genuine(
                        control,
                        grouping_source(control, case, case.grouped),
                        case.alternative,
                    )
