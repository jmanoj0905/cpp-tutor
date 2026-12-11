"""Tests for compare_traces.py. Run: python3 scripts/test_compare_traces.py"""
import copy
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import compare_traces  # noqa: E402


def point(line, event="step_line", stdout="", locals_=None, func="main"):
    enc = {k: v for k, v in (locals_ or {}).items()}
    return {
        "line": line, "event": event, "func_name": func, "stdout": stdout,
        "stack_to_render": [{
            "func_name": func, "frame_id": "0x1000",
            "encoded_locals": enc, "ordered_varnames": list(enc),
        }],
        "heap": {}, "globals": {}, "ordered_globals": [],
    }


def sample_trace():
    x = ["C_DATA", "0xFFF000", "int", 3]
    return {"code": "int main(){}", "trace": [
        point(1, "call", locals_={"x": x}),
        point(2, locals_={"x": x}),
        point(3, stdout="hi\n", locals_={"x": x}),
        point(3, "return", stdout="hi\n", locals_={"x": x}),
    ]}


class CompareTracesTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.fix = os.path.join(self.tmp.name, "fixtures")
        self.out = os.path.join(self.tmp.name, "out")
        os.makedirs(os.path.join(self.fix, "grp"))
        os.makedirs(self.out)

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, old, new=None, err=None):
        with open(os.path.join(self.fix, "grp", "prog.json"), "w") as f:
            json.dump(old, f)
        if new is not None:
            with open(os.path.join(self.out, "grp__prog.json"), "w") as f:
                json.dump(new, f)
        if err is not None:
            with open(os.path.join(self.out, "grp__prog.err"), "w") as f:
                f.write(err)

    def only_row(self):
        rows = compare_traces.compare(self.fix, self.out)
        self.assertEqual(len(rows), 1)
        return rows[0]

    def test_identical_traces_are_ok(self):
        t = sample_trace()
        self.write(t, t)
        self.assertEqual(self.only_row().status, "OK")
        self.assertEqual(compare_traces.main([self.fix, self.out]), 0)

    def test_missing_output_is_fail(self):
        self.write(sample_trace(), err="vex: Assertion 'x' failed.\n")
        row = self.only_row()
        self.assertEqual(row.status, "FAIL")
        self.assertIn("assert", row.notes)
        self.assertEqual(compare_traces.main([self.fix, self.out]), 1)

    def test_stdout_change_is_diff(self):
        old = sample_trace()
        new = copy.deepcopy(old)
        new["trace"][-1]["stdout"] = "bye\n"
        self.write(old, new)
        row = self.only_row()
        self.assertEqual(row.status, "DIFF")
        self.assertIn("stdout differs", " ".join(row.notes))
        self.assertEqual(compare_traces.main([self.fix, self.out]), 0)
        self.assertEqual(
            compare_traces.main([self.fix, self.out, "--strict"]), 1)

    def test_exception_event_present_on_both_sides_is_ok(self):
        old = sample_trace()
        old["trace"][2]["event"] = "exception"
        self.write(old, copy.deepcopy(old))
        self.assertEqual(self.only_row().status, "OK")

    def test_addresses_ignored(self):
        old = sample_trace()
        new = json.loads(json.dumps(old).replace("0xFFF000", "0xABC123")
                         .replace("0x1000", "0x2000"))
        self.write(old, new)
        self.assertEqual(self.only_row().status, "OK")


def shift_addresses(value, delta=0x1000):
    """Deep copy of an OPT trace with every 0x... address moved by delta."""
    import re
    def fix(s):
        return re.sub(r"0x[0-9a-fA-F]+",
                      lambda m: hex(int(m.group(0), 16) + delta), s)
    if isinstance(value, dict):
        return {fix(k): shift_addresses(v, delta) for k, v in value.items()}
    if isinstance(value, list):
        return [shift_addresses(v, delta) for v in value]
    if isinstance(value, str):
        return fix(value)
    return value


def pointer_trace(q_addr):
    p = ["C_DATA", "0xFFF008", "int*", "0x5000"]
    q = ["C_DATA", "0xFFF010", "int*", q_addr]
    t = sample_trace()
    for pt in t["trace"]:
        pt["stack_to_render"][0]["encoded_locals"].update(p=p, q=q)
        pt["heap"] = {"0x5000": ["C_DATA", "0x5000", "int", 1],
                      "0x6000": ["C_DATA", "0x6000", "int", 2]}
    return t


class ExactTest(unittest.TestCase):
    def test_shifted_addresses_are_equal(self):
        a = pointer_trace("0x5000")
        a["trace"][1]["stack_to_render"][0]["encoded_locals"]["r"] = \
            ["C_DATA", "0xFFF018", "int*", ["REF", "0x6000"]]
        b = shift_addresses(a)
        self.assertEqual(b["trace"][0]["stack_to_render"][0]["frame_id"],
                         "0x2000")
        self.assertIsNone(compare_traces.exact_diff(a, b))

    def test_value_change_reports_path(self):
        a = sample_trace()
        b = copy.deepcopy(a)
        b["trace"][2]["stack_to_render"][0]["encoded_locals"]["x"] = \
            ["C_DATA", "0xFFF000", "int", 4]
        d = compare_traces.exact_diff(a, b)
        self.assertIsNotNone(d)
        self.assertIn("trace[2]", d)
        self.assertIn("x", d)

    def test_aliasing_change_is_detected(self):
        a = pointer_trace("0x5000")   # p and q alias
        b = pointer_trace("0x6000")   # q points elsewhere
        self.assertIsNotNone(compare_traces.exact_diff(a, b))

    def test_noise_paths_are_ignored(self):
        """A leaf that differs between two runs of the SAME baseline (stack
        garbage holding a per-run canary) is noise, not a regression."""
        def with_garbage(v):
            t = sample_trace()
            t["trace"][1]["stack_to_render"][0]["encoded_locals"]["g"] = \
                ["C_DATA", "0xFFF020", "size_t", v]
            return t
        base, base2, cand = with_garbage(11), with_garbage(22), with_garbage(33)
        self.assertIsNotNone(compare_traces.exact_diff(base, cand))
        self.assertIsNone(compare_traces.exact_diff(base, cand, noise=base2))
        cand["trace"][2]["stdout"] = "changed"
        d = compare_traces.exact_diff(base, cand, noise=base2)
        self.assertIn("trace[2].stdout", d)

    def test_cli_exact_exits_nonzero_on_diff(self):
        with tempfile.TemporaryDirectory() as tmp:
            fx, out = os.path.join(tmp, "fx"), os.path.join(tmp, "out")
            os.makedirs(os.path.join(fx, "grp"))
            os.makedirs(out)
            a = sample_trace()
            b = copy.deepcopy(a)
            b["trace"][-1]["stdout"] = "bye\n"
            with open(os.path.join(fx, "grp", "prog.json"), "w") as f:
                json.dump(a, f)
            with open(os.path.join(out, "grp__prog.json"), "w") as f:
                json.dump(b, f)
            self.assertEqual(compare_traces.main([fx, out, "--exact"]), 1)
            with open(os.path.join(out, "grp__prog.json"), "w") as f:
                json.dump(shift_addresses(a), f)
            self.assertEqual(compare_traces.main([fx, out, "--exact"]), 0)


if __name__ == "__main__":
    unittest.main()
