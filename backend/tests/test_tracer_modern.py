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
def test_static_local_in_loop_keeps_its_value_and_scope():
    code = """#include <cstdio>
int tick() {
  static int calls = 0;
  ++calls;
  return calls;
}
int main() {
  int sum = 0;
  for (int i = 0; i < 3; ++i) {
    sum += tick();
  }
  printf("%d\\n", sum);
  return 0;
}
"""
    result = run_trace(code, "cpp", image=IMAGE)
    assert isinstance(result, Trace), result
    assert result.trace, "static-local lookup aborted the trace"
    assert result.trace[-1].stdout == "6\n"
    values = set()
    for point in result.trace:
        for frame in point.stack_to_render:
            for name, cell in frame["encoded_locals"].items():
                if name.startswith("calls (static "):
                    assert frame["func_name"].startswith("tick")
                    values.add(cell[3])
    assert {1, 2, 3} <= values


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


# --- Task 4: unions (SSO strings, C unions) ----------------------------------

def members(value) -> dict:
    """Recursively map member name -> encoded value for a C_STRUCT tree
    (base-class <anon_field> wrappers are descended into)."""
    out = {}
    if isinstance(value, list) and value and value[0] == "C_STRUCT":
        for name, sub in value[3:]:
            out.setdefault(name, sub)
            for k, v in members(sub).items():
                out.setdefault(k, v)
    return out


def array_values(value) -> list:
    assert value[0] == "C_ARRAY", value
    return [e[3] for e in value[2:] if e[0] == "C_DATA"]


@pytest.mark.docker
def test_sso_string_has_local_buf():
    r = run_trace("#include <string>\nint main(){ std::string s = \"hi\"; "
                  "return (int)s.size(); }", "cpp", image=IMAGE)
    assert isinstance(r, Trace), r
    m = members(local_value(r, "main", "s"))
    assert "_M_local_buf" in m, sorted(m)
    assert array_values(m["_M_local_buf"])[:2] == [104, 105]


@pytest.mark.docker
def test_c_union_and_malloc():
    code = ("#include <stdio.h>\n#include <stdlib.h>\n"
            "union U { int i; char c[4]; };\n"
            "int main(void){\n  union U u;\n  u.i = 0x41424344;\n"
            "  int *p = malloc(3*sizeof(int));\n  p[0]=7;\n"
            "  printf(\"%d\\n\", p[0]);\n  free(p);\n  return 0;\n}")
    r = run_trace(code, "c", image=IMAGE)
    assert isinstance(r, Trace), r
    assert r.trace[-1].stdout == "7\n"
    point = next(p for p in r.trace if p.line == 9)  # the printf line
    u = members(point.stack_to_render[-1]["encoded_locals"]["u"])
    assert u["i"][3] == 1094861636
    assert "c" in u
    arrays = [v for v in point.heap.values() if v[0] == "C_ARRAY"]
    assert any(len(a) == 5 and a[2][3] == 7 for a in arrays), arrays


# --- Task 5: node-container payloads under libstdc++ 13 ----------------------

NODE_PROBE = """\
#include <forward_list>
#include <list>
#include <map>
#include <set>
#include <string>
#include <unordered_map>
int main() {
    std::list<int> l{7, 8};
    std::forward_list<int> f{1, 2};
    std::set<int> s{3, 1};
    std::map<int, int> m{{1, 10}, {2, 20}};
    std::unordered_map<int, int> h{{5, 50}};
    std::map<std::string, int> ms{{"a", 1}};
    return 0;
}
"""


def _structs(value, out):
    """Every C_STRUCT in an encoded value tree, depth first."""
    if not isinstance(value, list) or not value:
        return
    if value[0] == "C_STRUCT":
        out.append(value)
        for _name, sub in value[3:]:
            _structs(sub, out)
    elif value[0] == "C_ARRAY":
        for sub in value[2:]:
            _structs(sub, out)


def _node_payloads(result: Trace, node_prefix: str) -> list:
    """Payload value (the member holding T) of every heap node whose type
    starts with node_prefix, at the last step on `return 0;` (GCC 13 also
    steps on main's closing brace, where the destructors have already freed
    the nodes)."""
    return_line = NODE_PROBE.split("\n").index("    return 0;") + 1
    point = next(p for p in reversed(result.trace) if p.line == return_line)
    found = []
    for value in point.heap.values():
        structs = []
        _structs(value, structs)
        for st in structs:
            if st[2].startswith(node_prefix):
                payload = _find_payload(st)
                if payload is not None:
                    found.append(payload)
    return found


PAYLOAD_MEMBERS = ("_M_storage", "_M_v", "_M_value_field", "_M_data")


def _find_payload(node):
    """First payload member in the node's own subtree (the hash node keeps
    it two base classes down, in _Hash_node_value_base)."""
    for name, sub in node[3:]:
        if name in PAYLOAD_MEMBERS:
            return sub
        if name.startswith("<anon") and sub[0] == "C_STRUCT":
            found = _find_payload(sub)
            if found is not None:
                return found
    return None


def _scalars(value) -> list:
    out = []
    if isinstance(value, list) and value:
        if value[0] == "C_DATA":
            out.append(value[3])
        elif value[0] == "C_STRUCT":
            for _n, sub in value[3:]:
                out += _scalars(sub)
        elif value[0] == "C_ARRAY":
            for sub in value[2:]:
                out += _scalars(sub)
    return out


@pytest.fixture(scope="module")
def node_trace():
    r = run_trace(NODE_PROBE, "cpp", image=IMAGE)
    assert isinstance(r, Trace), r
    return r


def _payload_sets(r, prefix):
    payloads = _node_payloads(r, prefix)
    # decoded as T, not as the raw __aligned_membuf bytes it is declared as
    for p in payloads:
        assert not (p[0] == "C_STRUCT" and p[2].startswith("__aligned")), p
    return [_scalars(p) for p in payloads]


def _int_payloads(r, prefix):
    payloads = _node_payloads(r, prefix)
    assert all(p[0] == "C_DATA" and p[2] == "int" for p in payloads), payloads
    return [p[3] for p in payloads]


@pytest.mark.docker
def test_list_payload(node_trace):
    assert sorted(_int_payloads(node_trace, "_List_node<")) == [7, 8]


@pytest.mark.docker
def test_forward_list_payload(node_trace):
    assert sorted(_int_payloads(node_trace, "_Fwd_list_node<")) == [1, 2]


@pytest.mark.docker
def test_set_payload(node_trace):
    assert sorted(_int_payloads(node_trace, "_Rb_tree_node<int>")) == [1, 3]


@pytest.mark.docker
def test_map_payload(node_trace):
    pairs = _payload_sets(node_trace, "_Rb_tree_node<std::pair<int const, int>")
    pairs += _payload_sets(node_trace, "_Rb_tree_node<std::pair<const int, int>")
    assert sorted(tuple(p[:2]) for p in pairs) == [(1, 10), (2, 20)]


@pytest.mark.docker
def test_unordered_map_payload(node_trace):
    pairs = _payload_sets(node_trace, "_Hash_node<std::pair<")
    assert [tuple(p[:2]) for p in pairs] == [(5, 50)]


@pytest.mark.docker
def test_string_keyed_map_payload(node_trace):
    nodes = [p for p in _node_payloads(node_trace, "_Rb_tree_node<std::pair<const std::__cxx11::basic_string")]
    assert len(nodes) == 1, nodes
    pair = members(nodes[0])
    assert nodes[0][2].startswith("pair<"), nodes[0][2]
    assert 97 in _scalars(pair["first"])  # 'a'
    assert pair["second"][3] == 1


# --- Task 14: formal parameters are marked on each frame --------------------

@pytest.mark.docker
def test_frames_list_their_formal_parameters():
    # GCC 13 puts function-scope locals (and, one step into the body, a loop's
    # block locals) in scope from the first step, so ordered_varnames alone
    # can't say which names are parameters; call-tree labels need exactly them.
    code = ("int f(int a, int c) {\n  int b = a + c;\n"
            "  for (int i = 0; i < 1; i++) b++;\n  return b;\n}\n"
            "int main() {\n  int r = f(2, 3);\n  return r;\n}\n")
    r = run_trace(code, "cpp", image=IMAGE)
    assert isinstance(r, Trace), r
    f_frames = [fr for p in r.trace for fr in p.stack_to_render
                if fr["func_name"].startswith("f(")]
    main_frames = [fr for p in r.trace for fr in p.stack_to_render
                   if fr["func_name"] == "main"]
    assert f_frames and main_frames
    assert all(sorted(fr.get("param_names", [None])) == ["a", "c"] for fr in f_frames)
    assert all(fr.get("param_names") == [] for fr in main_frames)


# --- final review: non-UTF-8 output must not crash the Python 3 driver ------

@pytest.mark.docker
def test_non_utf8_stderr_still_traces():
    # The guest's stderr reaches the driver through Valgrind's stderr pipe;
    # Python 3 decodes pipes, and a strict decode of byte 0xC8 raised
    # UnicodeDecodeError, losing the whole trace (Python 2 never decoded).
    code = ('#include <cstdio>\nint main() {\n  fputc(200, stderr);\n'
            '  printf("ok\\n");\n  return 0;\n}\n')
    r = run_trace(code, "cpp", image=IMAGE)
    assert isinstance(r, Trace), r
    assert r.trace[-1].stdout == "ok\n"


# --- hosted fix: the driver must drain Valgrind's output while it waits ------

@pytest.mark.docker
def test_large_stderr_does_not_stall_the_driver():
    # The driver's watchdog loop polled Valgrind without reading its stdout/
    # stderr pipes; once Valgrind wrote more than a pipe buffer (64 KB) it
    # blocked, and the trace came back only when the 180 s wall-clock
    # watchdog killed it, truncated and mislabelled. On amd64 Valgrind 3.28's
    # own DWARF warnings fill it for any program using the heap; a guest that
    # writes 200 KB to stderr reproduces it on every arch.
    import time
    # One call and no big object in memory: a loop would trip the step cap's
    # spin detector, and a 200 KB buffer would be dumped into every step.
    code = ('#include <cstdio>\nint main() {\n'
            '  fprintf(stderr, "%0*d\\n", 200000, 7);\n'
            '  printf("done\\n");\n  return 0;\n}\n')
    start = time.monotonic()
    r = run_trace(code, "cpp", image=IMAGE)
    elapsed = time.monotonic() - start
    assert isinstance(r, Trace), r
    assert r.trace[-1].stdout == "done\n"
    assert r.trace[-1].event == "return"
    assert elapsed < 60, f"took {elapsed:.0f}s"
