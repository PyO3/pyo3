# string_sum

A project built using only `pyo3_ffi`, without any of PyO3's safe api.

## Building and Testing

With `uv`, build and test the example from this directory:

```shell
uv run --locked --no-default-groups --extra dev pytest
```

This uses the repository's workspace `uv.lock`. In a newly generated project, omit `--locked` on the first run to create a local lockfile.

Alternatively, with Nox and `uv` installed, run the tests in a Nox session:

```shell
nox
```

## Copying this example

Use [`cargo-generate`](https://crates.io/crates/cargo-generate):

```bash
$ cargo install cargo-generate
$ cargo generate --git https://github.com/PyO3/pyo3 examples/string_sum
```

(`cargo generate` will take a little while to clone the PyO3 repo first; be patient when waiting for the command to run.)
