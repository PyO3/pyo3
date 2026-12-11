# import the contents of the Rust library into the Python extension
from .maturin_starter_nostd import *

# optional: include the documentation from the Rust module
from .maturin_starter_nostd import (
    __all__,
    __doc__,  # noqa: F401
)

__all__ = __all__ + ["PythonClass"]


class PythonClass:
    def __init__(self, value: int) -> None:
        self.value = value
