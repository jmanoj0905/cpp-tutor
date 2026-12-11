"""Tracer speed checks. Docker-marked: they run the built image
`cpp-tutor-tracer:dev` (rebuild it and `docker rm -f cpp-tutor-tracer-warm`
after changing tracer/)."""
import pathlib
import time

import pytest

from app.trace_model import Trace
from app.tracer_service import run_trace

IMAGE = "cpp-tutor-tracer:dev"
ROOT = pathlib.Path(__file__).resolve().parents[2]


@pytest.mark.docker
def test_pointer_heavy_trace_is_fast():
    """trie took about 31 s when every printed pointer was named through
    VG_(describe_addr); patch 0009 classifies it without the name search."""
    code = (ROOT / "frontend/tests/fixtures/trie.cpp").read_text()
    t0 = time.monotonic()
    result = run_trace(code, "cpp", image=IMAGE)
    elapsed = time.monotonic() - t0
    assert isinstance(result, Trace)
    assert elapsed < 10.0, f"trie traced in {elapsed:.1f}s"
