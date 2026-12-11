"""Tracer toolchain checks (GCC 13 / Valgrind 3.28 / C++17 upgrade).

Docker-marked tests run the built tracer image `cpp-tutor-tracer:dev`.
"""
import json
import pathlib
import subprocess
import sys

import pytest

from app.trace_model import Trace

IMAGE = "cpp-tutor-tracer:dev"
DRIVER_DIR = pathlib.Path(__file__).resolve().parents[2] / "tracer" / "opt-cpp-backend"


def local_value(result: Trace, func: str, name: str) -> list:
    """Encoded value of local `name` in the LAST step whose top frame's
    func_name starts with `func`."""
    for point in reversed(result.trace):
        if not point.stack_to_render:
            continue
        top = point.stack_to_render[-1]
        if top.get("func_name", "").startswith(func) \
                and name in top.get("encoded_locals", {}):
            return top["encoded_locals"][name]
    raise AssertionError(f"no step in {func} has local {name}")


def heap_values(result: Trace, step: int) -> list[list]:
    """Encoded heap values at `step`."""
    return list(result.trace[step].heap.values())


def test_python3_driver_syntax():
    for script in ("run_cpp_backend.py", "vg_to_opt_trace.py"):
        proc = subprocess.run(
            [sys.executable, "-m", "py_compile", str(DRIVER_DIR / script)],
            capture_output=True, text=True)
        assert proc.returncode == 0, proc.stderr


@pytest.mark.docker
def test_stdin_round_trip():
    code = ('#include <iostream>\nint main(){int n; std::cin>>n; '
            'std::cout<<n*2<<"\\n"; return 0;}')
    proc = subprocess.run(
        ["docker", "run", "--rm", IMAGE, "python",
         "/opt/tracer/run_cpp_backend.py", code, "cpp", "5\n", "--jsondump"],
        capture_output=True, text=True, timeout=240)
    trace = json.loads(proc.stdout)["trace"]
    assert trace[-1]["stdout"] == "10\n"

