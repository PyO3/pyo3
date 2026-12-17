from pyo3_pytests.subclassing import (
    Subclass,
    Subclassable,
    SubclassableReturningExisting,
)


class SomeSubClass(Subclassable):
    def __str__(self):
        return "SomeSubclass"


def test_python_subclassing():
    a = SomeSubClass()
    assert str(a) == "SomeSubclass"
    assert type(a) is SomeSubClass


def test_rust_subclassing():
    a = Subclass()
    assert str(a) == "Subclass"
    assert type(a) is Subclass


def test_python_subclassing_new_returning_existing():
    class SomeSubClass(SubclassableReturningExisting):
        pass

    # `#[new]` returns an existing object rather than initializing an instance of `cls`
    assert type(SomeSubClass()) is SubclassableReturningExisting
