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
#   - Process-level failure ordering and source binding for the C driver.
# - Must-Not:
#   - Mistake stub executables for a pinned Clang or real Malbolge guest.
# - Allows:
#   - Inputs: temporary C sources and controlled executable stubs.
#   - Outputs: exact invocation, no-clobber and fail-closed assertions.
#   - Side effects: isolated ignored .temp fixtures only.
# - Split-When:
#   - Actual native Clang build gains independent end-to-end acceptance.
# - Merge-When:
#   - One verified compiler command replaces process composition.
# - Summary:
#   - A failing or forged frontend never launches the publishing adapter.
# - Description:
#   - Real compiler/VM acceptance remains with their own executable tests.
# - Usage:
#   - python3.14 -B -m unittest tests/test_c2malbolge_pipeline.py -v
# - Defaults:
#   - No mock case claims C-to-Malbolge semantic completeness.

"""Subprocess composition tests use stubs, not compiler implementations."""

import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import textwrap
from typing import TYPE_CHECKING
from typing import cast
from typing import final
from typing import override
import unittest

if TYPE_CHECKING:
    from collections.abc import Callable

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "src/interface/command-line/composition/scripts/c2malbolge.py"

STUB_ARTIFACT_BYTES = b"stub-artifact"
NO_CLOBBER_DIAGNOSTIC = b"no-clobber"
FRONTEND_WALL_LIMIT_DIAGNOSTIC = b"native C frontend wall-time limit exceeded"
ADAPTER_WALL_LIMIT_DIAGNOSTIC = (
    b"JSON-to-target adapter wall-time limit exceeded"
)
INVALID_WALL_LIMIT_DIAGNOSTIC = b"wall limit"
FRONTEND_FAILURE_DIAGNOSTIC = b"native C frontend failed"
INVALID_FRONTEND_JSON_DIAGNOSTIC = b"invalid normalized frontend JSON"
TRACEBACK_MARKER = b"Traceback"
SOURCE_CHANGE_DIAGNOSTIC = b"source changed"
ADAPTER_FAILURE_DIAGNOSTIC = b"JSON-to-target adapter failed"
MISSING_PUBLICATION_DIAGNOSTIC = b"did not publish"
EXISTING_OUTPUT_DIAGNOSTIC = b"already exists"
EXISTING_OUTPUT_BYTES = b"existing"
PORTABLE_SOURCE_BASENAME = "ordinary-name.c"
PORTABLE_SOURCE_ID_ALPHABET = "abcdefghijklmnopqrstuvwxyz0123456789-."
REGULAR_FILE_DIAGNOSTIC = b"regular file"
POSIX_HOST = "posix"

STUB = textwrap.dedent("""\
    #!/usr/bin/env python3
    import hashlib
    import json
    import os
    import subprocess
    from pathlib import Path
    import sys
    import time

    role = Path(sys.argv[0]).name
    mode = os.environ.get('COMPILER_STUB_MODE', '')
    with open(os.environ['COMPILER_STUB_TRACE'], 'ab') as trace:
        trace.write(b'F' if role == 'frontend' else b'A')
    if role == 'frontend':
        if mode == 'FRONTEND_HANG':
            time.sleep(10)
        if mode == 'SLOW_BOTH_STAGES':
            time.sleep(0.65)
        if mode == 'FRONTEND_INHERITED_PIPE':
            subprocess.Popen(
                [sys.executable, '-c', 'import time; time.sleep(10)'],
                stdin=subprocess.DEVNULL,
                stdout=sys.stdout,
                stderr=subprocess.DEVNULL,
            )
        if mode == 'FRONTEND_FAILURE':
            sys.exit(3)
        if mode == 'OVERSIZE':
            sys.stdout.buffer.write(b'x' * 1_048_577)
            sys.exit(0)
        if mode == 'EXCESSIVE_NESTING':
            nested = '[' * 100000 + '0' + ']' * 100000
            sys.stdout.write('{"source":' + nested + '}')
            sys.exit(0)
        source = Path(sys.argv[-1])
        payload = {
            'source': {
                'id': sys.argv[sys.argv.index('--source-id') + 1],
                'sha256': hashlib.sha256(source.read_bytes()).hexdigest(),
            },
        }
        if mode == 'WRONG_DIGEST':
            payload['source']['sha256'] = 'f' * 64
        if mode == 'WRONG_ID':
            payload['source']['id'] = 'not-this-source.c'
        if mode == 'SOURCE_CHANGED':
            source.write_bytes(b'void noop(void) { }\\n')
        if mode == 'DUPLICATE':
            print('{' + '\"source\": {},' + '\"source\": {}' + '}')
        else:
            print(json.dumps(payload))
    else:
        if mode == 'ADAPTER_HANG':
            time.sleep(10)
        if mode == 'SLOW_BOTH_STAGES':
            time.sleep(0.65)
        layout = os.environ['COMPILER_STUB_LAYOUT']
        assert sys.argv[1:3] == ['--layout-backend', layout]
        assert sys.argv[3] == '--output'
        capsule = os.environ['COMPILER_STUB_CAPSULE'] == '1'
        assert ('--capsule' in sys.argv) == capsule
        payload = json.loads(sys.stdin.buffer.read())
        assert payload['source']['id'] == 'fixtures/noop.c'
        if mode == 'ADAPTER_FAILURE':
            sys.exit(4)
        if mode == 'ADAPTER_FALSE_SUCCESS':
            sys.exit(0)
        Path(sys.argv[4]).write_bytes(b'stub-artifact')
    """)


@final
class CToMalbolgeDriverTests(unittest.TestCase):
    @override
    def __init__(self, methodName: str = "runTest") -> None:
        super().__init__(methodName)
        self.temporary: tempfile.TemporaryDirectory[str] | None = None
        self.path = Path()
        self.source = Path()
        self.target = Path()
        self.trace = Path()
        self.frontend = Path()
        self.adapter = Path()
        self.layout = Path()

    @override
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(dir=ROOT / ".temp")
        self.addCleanup(self.temporary.cleanup)
        self.path = Path(self.temporary.name)
        self.source = self.path / "program.c"
        _ = self.source.write_bytes(b"void noop(void) { return; }\n")
        self.target = self.path / "output.malbolge"
        self.trace = self.path / "trace"
        self.frontend = self.path / "frontend"
        self.adapter = self.path / "adapter"
        self.layout = self.path / "layout"
        for executable in (self.frontend, self.adapter):
            _ = executable.write_text(STUB, encoding="utf-8")
            _ = executable.chmod(0o700)

    def run_pipeline(
        self,
        mode: str = "",
        *,
        capsule: bool = True,
        source_id: str = "fixtures/noop.c",
        max_wall_seconds: str | None = None,
    ) -> subprocess.CompletedProcess[bytes]:
        environment = os.environ.copy()
        environment.update({
            "COMPILER_STUB_MODE": mode,
            "COMPILER_STUB_TRACE": str(self.trace),
            "COMPILER_STUB_LAYOUT": str(self.layout),
            "COMPILER_STUB_CAPSULE": "1" if capsule else "0",
        })
        argv = [
            sys.executable,
            "-B",
            str(DRIVER),
            "--frontend",
            str(self.frontend),
            "--json-adapter",
            str(self.adapter),
            "--layout-backend",
            str(self.layout),
            "--guest-include",
            str(self.path),
            "--resource-dir",
            str(self.path),
            "--source-id",
            source_id,
            "--output",
            str(self.target),
        ]
        if capsule:
            argv.append("--capsule")
        if max_wall_seconds is not None:
            argv.extend(("--max-wall-seconds", max_wall_seconds))
        argv.append(str(self.source))
        return subprocess.run(
            argv, env=environment, capture_output=True, check=False
        )

    def assert_stages(self, expected: bytes) -> None:
        assert (
            self.trace.read_bytes() if self.trace.exists() else b""
        ) == expected

    def test_success_calls_frontend_then_adapter_with_source_bound_json(
        self,
    ) -> None:
        for capsule in (False, True):
            with self.subTest(capsule=capsule):
                self.target.unlink(missing_ok=True)
                self.trace.unlink(missing_ok=True)
                completed = self.run_pipeline(capsule=capsule)
                assert completed.returncode == 0, completed.stderr
                self.assert_stages(b"FA")
                assert self.target.read_bytes() == STUB_ARTIFACT_BYTES

    def test_finite_wall_budget_preserves_success_and_no_clobber(self) -> None:
        completed = self.run_pipeline(max_wall_seconds="30")
        assert completed.returncode == 0, completed.stderr
        self.assert_stages(b"FA")
        assert self.target.read_bytes() == STUB_ARTIFACT_BYTES
        repeated = self.run_pipeline(max_wall_seconds="30")
        assert repeated.returncode != 0
        assert NO_CLOBBER_DIAGNOSTIC in repeated.stderr
        self.assert_stages(b"FA")
        assert self.target.read_bytes() == STUB_ARTIFACT_BYTES

    def test_finite_wall_budget_rejects_hung_frontend_without_adapter(
        self,
    ) -> None:
        completed = self.run_pipeline("FRONTEND_HANG", max_wall_seconds="1")
        assert completed.returncode != 0
        assert FRONTEND_WALL_LIMIT_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"F")
        assert not self.target.exists()

    @unittest.skipUnless(os.name == POSIX_HOST, "process groups are POSIX-only")
    def test_child_exit_with_inherited_pipe_still_obeys_budget(self) -> None:
        completed = self.run_pipeline(
            "FRONTEND_INHERITED_PIPE", max_wall_seconds="1"
        )
        assert completed.returncode != 0
        assert FRONTEND_WALL_LIMIT_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"F")
        assert not self.target.exists()

    def test_finite_wall_budget_rejects_hung_adapter_without_artifact(
        self,
    ) -> None:
        completed = self.run_pipeline("ADAPTER_HANG", max_wall_seconds="1")
        assert completed.returncode != 0
        assert ADAPTER_WALL_LIMIT_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"FA")
        assert not self.target.exists()

    def test_one_budget_is_shared_across_both_compiler_stages(self) -> None:
        completed = self.run_pipeline("SLOW_BOTH_STAGES", max_wall_seconds="1")
        assert completed.returncode != 0
        assert ADAPTER_WALL_LIMIT_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"FA")
        assert not self.target.exists()

    def test_invalid_wall_budget_rejects_before_any_child(self) -> None:
        for budget in ("0", "-1", "86401", "nonsense", "1.5"):
            with self.subTest(budget=budget):
                completed = self.run_pipeline(max_wall_seconds=budget)
                assert completed.returncode != 0
                assert INVALID_WALL_LIMIT_DIAGNOSTIC in completed.stderr
                self.assert_stages(b"")
                assert not self.target.exists()

    def test_frontend_failure_never_invokes_adapter(self) -> None:
        completed = self.run_pipeline("FRONTEND_FAILURE")
        assert completed.returncode != 0
        assert FRONTEND_FAILURE_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"F")
        assert not self.target.exists()

    def test_mismatch_or_corrupted_json_never_invokes_adapter(self) -> None:
        for mode in ("WRONG_DIGEST", "WRONG_ID", "DUPLICATE", "OVERSIZE"):
            with self.subTest(mode=mode):
                self.trace.unlink(missing_ok=True)
                completed = self.run_pipeline(mode)
                assert completed.returncode != 0
                self.assert_stages(b"F")
                assert not self.target.exists()

    def test_excessively_nested_frontend_json_fails_with_typed_diagnostic(
        self,
    ) -> None:
        completed = self.run_pipeline("EXCESSIVE_NESTING")
        assert completed.returncode != 0
        assert INVALID_FRONTEND_JSON_DIAGNOSTIC in completed.stderr
        assert TRACEBACK_MARKER not in completed.stderr
        self.assert_stages(b"F")
        assert not self.target.exists()

    def test_source_mutation_during_frontend_rejects_before_publication(
        self,
    ) -> None:
        completed = self.run_pipeline("SOURCE_CHANGED")
        assert completed.returncode != 0
        assert SOURCE_CHANGE_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"F")
        assert not self.target.exists()

    def test_adapter_failure_does_not_claim_publication(self) -> None:
        completed = self.run_pipeline("ADAPTER_FAILURE")
        assert completed.returncode != 0
        assert ADAPTER_FAILURE_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"FA")
        assert not self.target.exists()

    def test_adapter_success_without_artifact_is_not_a_success(self) -> None:
        completed = self.run_pipeline("ADAPTER_FALSE_SUCCESS")
        assert completed.returncode != 0
        assert MISSING_PUBLICATION_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"FA")
        assert not self.target.exists()

    def test_existing_output_is_not_overwritten_or_compiled(self) -> None:
        _ = self.target.write_bytes(b"existing")
        completed = self.run_pipeline()
        assert completed.returncode != 0
        assert EXISTING_OUTPUT_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"")
        assert self.target.read_bytes() == EXISTING_OUTPUT_BYTES

    def test_default_source_id_encodes_nonportable_basenames(self) -> None:
        # A physical filename is not the logical Clang source identity. The
        # default must stay portable without changing the selected source bytes.
        module = runpy.run_path(str(DRIVER), run_name="malbolge_driver_test")
        default_source_id = cast(
            "Callable[[str], str]", module["default_source_id"]
        )
        assert (
            default_source_id("folder/ordinary-name.c")
            == PORTABLE_SOURCE_BASENAME
        )
        assert (
            default_source_id("other/ordinary-name.c")
            == PORTABLE_SOURCE_BASENAME
        )
        for basename in ("source with spaces.c", "caf\u00e9.c", "a:b.c"):
            with self.subTest(basename=basename):
                digest = hashlib.sha256(os.fsencode(basename)).hexdigest()
                expected = f"source-{digest}.c"
                assert default_source_id(f"folder/{basename}") == expected
                assert all(
                    byte in PORTABLE_SOURCE_ID_ALPHABET for byte in expected
                )
                assert default_source_id(f"other/{basename}") == expected

    def test_invalid_portable_source_id_prevents_all_stages(self) -> None:
        for source_id in (
            "/absolute.c",
            "../bad.c",
            "a//b.c",
            "a\\b.c",
            "drive:C.c",
            "name with spaces.c",
            "caf\u00e9.c",
            "line\nbreak.c",
            "question?.c",
        ):
            with self.subTest(source_id=source_id):
                self.trace.unlink(missing_ok=True)
                completed = self.run_pipeline(source_id=source_id)
                assert completed.returncode != 0
                self.assert_stages(b"")
                assert not self.target.exists()

    @unittest.skipUnless(
        hasattr(os, "mkfifo") and hasattr(os, "O_NONBLOCK"), "POSIX only"
    )
    def test_named_pipe_source_is_rejected_without_blocking(self) -> None:
        self.source.unlink()
        mkfifo = cast(
            "Callable[[Path], None] | None", getattr(os, "mkfifo", None)
        )
        assert mkfifo is not None
        mkfifo(self.source)
        completed = self.run_pipeline()
        assert completed.returncode != 0
        assert REGULAR_FILE_DIAGNOSTIC in completed.stderr
        self.assert_stages(b"")


if __name__ == "__main__":
    _ = unittest.main()
