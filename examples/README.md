# PyO3 Examples

## Recipes

Each recipe pairs a Rust module with Python tests. Run `nox -s test` from [`pytests/`](../pytests/) to build the shared extension and run the tests.

| Recipe | Description |
| ------ | ----------- |
| [decorator](recipes/decorator/) | Use `__call__` to count calls to a decorated function. See [Emulating callable objects](https://pyo3.rs/latest/class/call.html). |
| [getitem](recipes/getitem/) | Implement `__getitem__` and `__setitem__` for both integer indices and [Python slices](https://docs.rs/pyo3/latest/pyo3/types/struct.PySlice.html). |
| [word-count](recipes/word-count/) | Compare Python, sequential Rust, and parallel Rust with Rayon. Run `nox -s bench -- -k word_count` from `pytests/` to benchmark them. |

## Templates

| Template | Description |
| -------- | ----------- |
| `maturin-starter` | A template project which is configured to use [`maturin`](https://github.com/PyO3/maturin) for development. |
| `meson-starter` | A template project which is configured to use [`meson-python`](https://github.com/mesonbuild/meson-python) for development. |
| `setuptools-rust-starter` | A template project which is configured to use [`setuptools_rust`](https://github.com/PyO3/setuptools-rust/) for development. |
| `plugin` | Illustrates how to use Python as a scripting language within a Rust application |

Note that there are also other examples in the `pyo3-ffi/examples`
directory that illustrate how to create rust extensions using raw FFI calls into
the CPython C API instead of using PyO3's abstractions.

## Creating new projects from these examples

To copy a template, use [`cargo-generate`](https://crates.io/crates/cargo-generate). For example:

```bash
$ cargo install cargo-generate
$ cargo generate --git https://github.com/PyO3/pyo3 examples/templates/maturin-starter
```

(`cargo generate` will take a little while to clone the PyO3 repo first; be patient when waiting for the command to run.)
