import pathlib

import pytest
from pyo3_pytests import NO_STD
from pyo3_pytests import path as rpath

pytestmark = pytest.mark.skipif(NO_STD, reason="path is not available in `no_std`")


def test_make_path():
    p = rpath.make_path()
    assert p == pathlib.Path("/root")


def test_take_pathbuf():
    p = "/root"
    assert rpath.take_pathbuf(p) == pathlib.Path(p)


def test_take_pathlib():
    p = pathlib.Path("/root")
    assert rpath.take_pathbuf(p) == p


def test_take_pathlike():
    assert rpath.take_pathbuf(PathLike("/root")) == pathlib.Path("/root")


def test_take_invalid_pathlike():
    with pytest.raises(TypeError):
        assert rpath.take_pathbuf(PathLike(1))


def test_take_invalid():
    with pytest.raises(TypeError):
        assert rpath.take_pathbuf(3)  # type: ignore[bad-argument-type, ty:invalid-argument-type]


class PathLike:
    def __init__(self, path):
        self._path = path

    def __fspath__(self):
        return self._path
