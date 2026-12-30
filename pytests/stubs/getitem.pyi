from typing import Any, Self, SupportsIndex, final

__all__ = ["ExampleContainer"]

@final
class ExampleContainer:
    def __getitem__(self, key: Any, /) -> int: ...
    def __new__(cls, /) -> Self: ...
    def __setitem__(
        self, idx: SupportsIndex | slice, value: SupportsIndex, /
    ) -> None: ...
