import os
from pathlib import Path

import pytest

from bench import Bench


def pytest_addoption(parser):
    parser.addoption("--bench-elf", type=Path, help="Matter firmware built with bench-assumed-position")
    parser.addoption("--switches-elf", type=Path, help="Matter firmware that reads the position switches")


def bench_for(request, option):
    elf = request.config.getoption(option)
    if elf is None:
        pytest.skip(f"needs {option}")
    name = request.module.__name__
    bench = Bench(elf.resolve(), Path(__file__).parent / "build" / "logs" / f"{name}-{os.getpid()}")
    request.addfinalizer(bench.close)
    return bench


@pytest.fixture(scope="module")
def bench(request):
    """A lock that assumes its position. Shared by a file's tests, in order."""
    return bench_for(request, "--bench-elf")


@pytest.fixture(scope="module")
def switches(request):
    """A lock that reads its position switches. Shared by a file's tests, in order."""
    return bench_for(request, "--switches-elf")
