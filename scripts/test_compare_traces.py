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


if __name__ == "__main__":
    unittest.main()
