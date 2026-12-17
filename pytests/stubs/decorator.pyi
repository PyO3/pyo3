from typing import Any, Self, final

__all__ = ["Counter"]

@final
class Counter:
    """
    A function decorator that keeps track how often it is called.

    It otherwise doesn't do anything special.
    """
    def __call__(self, /, *args, **kwargs) -> Any: ...
    def __new__(cls, /, wraps: Any) -> Self: ...
    @property
    def count(self, /) -> int: ...
