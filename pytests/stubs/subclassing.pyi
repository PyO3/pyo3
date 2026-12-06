from typing import Self, final
from typing_extensions import disjoint_base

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
    def __new__(cls, /) -> SubclassableReturningExisting: ...
