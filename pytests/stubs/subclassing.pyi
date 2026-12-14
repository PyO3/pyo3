from typing import Self, disjoint_base, final

__all__ = ["SubDict", "Subclass", "Subclassable", "SubclassableReturningExisting"]

@final
class SubDict(dict):
    def __new__(cls, /) -> Self: ...

@final
class Subclass(Subclassable):
    def __new__(cls, /) -> Self: ...

@disjoint_base
class Subclassable:
    def __new__(cls, /) -> Self: ...

@disjoint_base
class SubclassableReturningExisting:
    def __new__(cls, /) -> SubclassableReturningExisting: ...  # noqa: PYI034
