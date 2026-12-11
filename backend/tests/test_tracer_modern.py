"""Tracer toolchain checks (GCC 13 / Valgrind 3.28 / C++17 upgrade).

Docker-marked tests run the built tracer image `cpp-tutor-tracer:dev`.
"""
import json
import pathlib
import subprocess
import sys

import pytest

from app.trace_model import CompileError, Trace
from app.tracer_service import run_trace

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


# --- Task 3: GCC 13 / C++17 / Valgrind 3.28 image ---------------------------

@pytest.mark.docker
def test_cpp17_structured_binding_compiles():
    r = run_trace("#include <utility>\nint main(){ auto [a, b] = "
                  "std::pair<int,int>(4, 5); int s = a + b; return s; }",
                  "cpp", image=IMAGE)
    assert isinstance(r, Trace), r
    assert local_value(r, "main", "s")[3] == 9


@pytest.mark.docker
def test_bits_stdcpp_header_traces():
    r = run_trace("#include <bits/stdc++.h>\nusing namespace std;\n"
                  "int main(){ vector<int> v{3,1,2}; sort(v.begin(), v.end());"
                  " return v[0]; }", "cpp", image=IMAGE)
    assert isinstance(r, Trace), r
    assert len(r.trace) >= 3


@pytest.mark.docker
def test_compile_error_line_gcc13():
    r = run_trace("int main() {\n  int x = ;\n}", "cpp", image=IMAGE)
    assert isinstance(r, CompileError), r
    assert r.line == 2
    assert "error:" in r.message


@pytest.mark.docker
def test_valgrind_is_3_28():
    proc = subprocess.run(
        ["docker", "run", "--rm", IMAGE,
         "/opt/tracer/valgrind/inst/bin/valgrind", "--version"],
        capture_output=True, text=True, timeout=60)
    assert proc.stdout.strip() == "valgrind-3.28.0"
