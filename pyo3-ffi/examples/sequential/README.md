# sequential

A project built using only `pyo3_ffi`, without any of PyO3's safe api. It supports both subinterpreters and free-threaded Python.

## Building and Testing

With Python 3.12 or later and `uv`, build and test the example from this directory:

```shell
uv run --locked --no-default-groups --extra dev pytest
```

This uses the example's own `uv.lock`. In a newly generated project, omit `--locked` on the first run to create a lockfile.

Alternatively, with Nox and `uv` installed, run the tests in a Nox session:

```shell
nox
```

## Copying this example

Use [`cargo-generate`](https://crates.io/crates/cargo-generate):

```bash
$ cargo install cargo-generate
$ cargo generate --git https://github.com/PyO3/pyo3 examples/sequential
```

(`cargo generate` will take a little while to clone the PyO3 repo first; be patient when waiting for the command to run.)
