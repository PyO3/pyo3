from __future__ import annotations

import argparse
import functools
import io
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import sysconfig
import tarfile
import tempfile
from collections.abc import Iterable, Iterator
from contextlib import ExitStack, contextmanager
from difflib import unified_diff
from functools import lru_cache
from glob import glob
from operator import contains
from pathlib import Path
from shlex import quote
from typing import Any, Literal, Protocol
from urllib.error import HTTPError
from urllib.request import urlopen

import nox.command

try:
    import tomllib as toml
except ImportError:
    try:
        import toml
    except ImportError:
        toml = None

nox.options.sessions = ["test", "clippy", "rustfmt", "ruff", "rumdl", "docs", "typos"]
nox.options.default_venv_backend = "uv"

# by default make warnings from inner processes fatal
os.environ.setdefault("PYTHONWARNINGS", "error")

PYO3_DIR = Path(__file__).parent
PYO3_TARGET = Path(os.environ.get("CARGO_TARGET_DIR", PYO3_DIR / "target")).absolute()
PYO3_GUIDE_SRC = PYO3_DIR / "guide" / "src"
PYO3_GUIDE_TARGET = PYO3_TARGET / "guide"
PYO3_DOCS_TARGET = PYO3_TARGET / "doc"
FREE_THREADED_BUILD = bool(sysconfig.get_config_var("Py_GIL_DISABLED"))

Implementation = Literal["cpython", "pypy", "graalpy"]


def uv_sync(
    session: nox.Session,
    groups: Iterable[str] = (),
    packages: Iterable[str] = (),
    no_install_project: bool = False,
    reinstall_package: str | None = None,
) -> None:
    cmd = ["uv", "sync", "--locked", "--no-default-groups"]
    cmd.extend([f"--group={g}" for g in groups])
    cmd.extend([f"--package={p}" for p in packages])
    if no_install_project:
        cmd.append("--no-install-project")
    if reinstall_package:
        cmd.append(f"--reinstall-package={reinstall_package}")
    session.run_install(
        *cmd,
        external=True,
        env={
            "UV_PROJECT_ENVIRONMENT": session.virtualenv.location,
            "UV_PYTHON": session.virtualenv.location,
        },
    )


def _get_output(*args: str, env: dict[str, str] | None = None) -> str:
    try:
        return subprocess.run(
            args, capture_output=True, text=True, check=True, stdin=None, env=env
        ).stdout
    except subprocess.CalledProcessError as e:
        print(f"Command {args} failed with exit code {e.returncode}")
        print(f"stdout:\n{e.stdout}")
        print(f"stderr:\n{e.stderr}")
        raise nox.command.CommandFailed() from e


def _parse_supported_interpreter_version(
    python_impl: Literal["cpython", "pypy", "graalpy"],
) -> tuple[str, str]:
    output = _get_output("cargo", "metadata", "--format-version=1", "--no-deps")
    cargo_packages = json.loads(output)["packages"]
    # Check Python interpreter version support in package metadata
    package = "pyo3-ffi"
    metadata = next(pkg["metadata"] for pkg in cargo_packages if pkg["name"] == package)
    version_info = metadata[python_impl]
    assert "min-version" in version_info, f"missing min-version for {python_impl}"
    assert "max-version" in version_info, f"missing max-version for {python_impl}"
    return version_info["min-version"], version_info["max-version"]


def _supported_interpreter_versions(
    python_impl: Literal["cpython", "pypy", "graalpy"],
) -> list[str]:
    min_version, max_version = _parse_supported_interpreter_version(python_impl)
    major = int(min_version.split(".")[0])
    assert major == 3, f"unsupported Python major version {major}"
    min_minor = int(min_version.split(".")[1])
    max_minor = int(max_version.split(".")[1])
    versions = [f"{major}.{minor}" for minor in range(min_minor, max_minor + 1)]
    # Add free-threaded builds for 3.14+
    if python_impl == "cpython":
        versions += [f"{major}.{minor}t" for minor in range(14, max_minor + 1)]
    return versions


@functools.cache
def _is_no_std() -> bool:
    no_std = os.environ.get("PYO3_WIP_NO_STD")
    if no_std is None:
        return False
    no_std = no_std.strip()
    return no_std == "1" or no_std.lower() == "true"


PY_VERSIONS = _supported_interpreter_versions("cpython")
ABI3_PY_VERSIONS = [p for p in PY_VERSIONS if not p.endswith("t")]
ABI3T_PY_VERSIONS = [
    p for p in PY_VERSIONS if p.endswith("t") and int(p.split(".")[1].strip("t")) > 14
]
PYPY_VERSIONS = _supported_interpreter_versions("pypy")
GRAALPY_VERSIONS = _supported_interpreter_versions("graalpy")


@nox.session(venv_backend="none")
def test(session: nox.Session) -> None:
    test_rust(session)
    test_py(session)


@nox.session(name="test-rust", venv_backend="none")
def test_rust(session: nox.Session):
    _run_cargo_test(session, package="pyo3-build-config")
    _run_cargo_test(session, package="pyo3-macros-backend")
    _run_cargo_test(session, package="pyo3-macros")

    extra_flags = []
    # pypy and graalpy don't have Py_Initialize APIs, so we can only
    # build the main tests, not run them
    if sys.implementation.name in ("pypy", "graalpy"):
        extra_flags.append("--no-run")

    _run_cargo_test(session, package="pyo3-ffi", extra_flags=extra_flags)

    env = os.environ.copy()
    extra_flags.append("--no-default-features")

    if is_rust_nightly():
        # Forcing doctest merge helps smoke test that merged doctests are running
        # correctly. Requires a nightly flag; Rust 2024 edition will attempt to
        # merge doctests but silently fall back if the merge fails due to e.g.
        # symbol conflicts. Using `standalone_crate` can isolate problematic tests
        # as a short-term workaround.
        env["RUSTDOCFLAGS"] = (
            env.get("RUSTDOCFLAGS", "") + " -Z unstable-options --merge-doctests=yes"
        )

    for feature_set in _get_feature_sets():
        flags = extra_flags.copy()

        if feature_set is None or "full" not in feature_set:
            # doctests require at least the macros feature, which is
            # activated by the full feature set
            #
            # using `--all-targets` makes cargo run everything except doctests
            flags.append("--all-targets")

        # We need to pass the feature set to the test command
        # so that it can be used in the test code
        # (e.g. for `#[cfg(feature = "abi3-py39")]`)
        _run_cargo_test(session, features=feature_set, extra_flags=flags, env=env)

        if feature_set is not None and "full" in feature_set:
            # UI tests can have different output depending on features enabled, but
            # need at least the macros feature, so "downgrade" full to macros to
            # capture this divergent output
            _run_cargo_test(
                session,
                features=feature_set.replace("full", "macros"),
                extra_flags=[*extra_flags, "--test", "test_compile_error"],
                env=env,
            )

        if (
            feature_set
            and "abi3" in feature_set
            and "abi3t" not in feature_set
            and "full" in feature_set
            and sys.version_info >= (3, 10)
            and sys.implementation.name != "pypy"
        ):
            # run abi3-py39 tests to check abi3 forward compatibility
            _run_cargo_test(
                session,
                features=feature_set.replace("abi3", "abi3-py39"),
                extra_flags=flags,
                env=env,
            )

        if (
            feature_set
            and "abi3t" in feature_set
            and "full" in feature_set
            and sys.version_info >= (3, 16)
        ):
            # run abi3t-py315 tests to check for abi3t forward
            # compatibility
            _run_cargo_test(
                session,
                features=feature_set.replace("abi3t", "abi3t-py315"),
                extra_flags=flags,
            )


@nox.session(name="test-py", venv_backend="none")
def test_py(session: nox.Session) -> None:
    features = (
        ",".join(f"pyo3/{feat}" for feat in _REQUIRED_FOR_NO_STD)
        if _is_no_std()
        else ""
    )
    extra_args = ("--", f"--features={features}") if features else ()

    _run(session, "nox", "-f", "pytests/noxfile.py", *extra_args, external=True)

    # In the repository, require the checked-in lockfiles. Generated projects
    # run their own Nox sessions and can create a local lockfile instead.
    for example in glob("pyo3-ffi/examples/*/noxfile.py"):
        _run(session, "nox", "-f", example, external=True, env={"UV_LOCKED": "1"})

    for example in glob("examples/templates/*/noxfile.py"):
        if _is_no_std() and example.startswith(
            "examples/templates/setuptools-rust-starter"
        ):
            continue
        _run(
            session,
            "nox",
            "-f",
            example,
            *extra_args,
            env={"UV_LOCKED": "1"},
            external=True,
        )


@nox.session(venv_backend="none")
def coverage(session: nox.Session) -> None:
    session.env.update(_get_coverage_env())
    _run_cargo(session, "llvm-cov", "clean", "--workspace")
    test(session)
    generate_coverage_report(session)


@nox.session(name="set-coverage-env", venv_backend="none")
def set_coverage_env(session: nox.Session) -> None:
    """For use in GitHub Actions to set coverage environment variables."""
    with open(os.environ["GITHUB_ENV"], "a") as env_file:
        for k, v in _get_coverage_env(*session.posargs).items():
            print(f"{k}={v}", file=env_file)


@nox.session(name="generate-coverage-report", venv_backend="none")
def generate_coverage_report(session: nox.Session) -> None:
    # default to `--html` report if no additional arguments provided (convenient for local use)
    posargs = ("--html",) if not session.posargs else tuple(session.posargs)

    _run_cargo(
        session,
        "llvm-cov",
        "--package=pyo3",
        "--package=pyo3-build-config",
        "--package=pyo3-macros-backend",
        "--package=pyo3-macros",
        "--package=pyo3-ffi",
        "--include-build-script",
        "report",
        *posargs,
    )


@nox.session(venv_backend="none")
def fmt(session: nox.Session):
    """Check formatting and lints."""
    for name in (
        "ruff",
        "rustfmt",
        "rumdl",
        "check-test-features",
        "typos",
    ):
        session.notify(name)


@nox.session(venv_backend="none")
def rustfmt(session: nox.Session):
    _run_cargo(session, "fmt", "--all", "--check")
    _run_cargo(session, "fmt", _FFI_CHECK, "--all", "--check")
    _format_ffi_extern(session, check=True)


@nox.session(name="ruff")
def ruff(session: nox.Session):
    _run(session, "uv", "run", "ruff", "format", ".", "--check")
    _run(session, "uv", "run", "ruff", "check", ".")


@nox.session(name="rumdl", venv_backend="none")
def rumdl(session: nox.Session):
    """Run rumdl to check markdown formatting in the guide.

    Can also run with uv directly, e.g. `uv run rumdl check guide`.
    """
    _run(
        session, "uv", "run", "rumdl", "check", "guide", *session.posargs, external=True
    )


@nox.session(name="typos", venv_backend="none")
def typos(session: nox.Session):
    _run(session, "uv", "run", "typos", *session.posargs, external=True)


@nox.session(name="zizmor", venv_backend="none")
def zizmor(session: nox.Session):
    _run(session, "uv", "run", "zizmor", *session.posargs, ".", external=True)


@nox.session(name="clippy", venv_backend="none")
def clippy(session: nox.Session) -> bool:
    if not (_clippy(session) and _clippy_additional_workspaces(session)):
        session.error("one or more jobs failed")


@nox.session(name="verify-nostd", venv_backend="none")
def verify_nostd(session: nox.Sesstion):
    manifest_path = "examples/templates/maturin-starter-nostd/Cargo.toml"
    args = [
        "cargo",
        "build",
        f"--manifest-path={manifest_path}",
        "--message-format=json-diagnostic-rendered-ansi",
    ]

    dylib_path: str | None = None
    is_github_actions = _is_github_actions()
    failed = False
    if is_github_actions:
        # Insert ::group:: at the start of nox's command line output
        print("::group::", end="", flush=True, file=sys.stderr)
    try:
        env = os.environ.copy()
        env["PYO3_WIP_NO_STD"] = "1"
        stdout = subprocess.Popen(
            args,
            stdout=subprocess.PIPE,
            env=env,
        ).stdout
        assert stdout is not None
        for line in io.TextIOWrapper(stdout).readlines():
            line = line.strip()
            if not line.startswith("{"):
                print(line)
                continue

            try:
                message = json.loads(line)
                reason: str = message["reason"]

                if reason == "compiler-message":
                    print(message["message"]["rendered"])

                elif reason == "compiler-artifact":
                    this_manifest_path: str = message["manifest_path"]
                    if not this_manifest_path.endswith(manifest_path):
                        continue
                    target_kinds: list[str] = message["target"]["kind"]
                    if not contains(target_kinds, "cdylib"):
                        continue
                    filenames: list[str] = message["filenames"]
                    if len(filenames) != 1:
                        session.error(
                            f"found multiple files for cdylib artifact: {filenames}",
                        )
                        return
                    dylib_path = filenames[0]

            except json.JSONDecodeError:
                print(line)

    except Exception:
        failed = True
        raise
    finally:
        if is_github_actions:
            print("::endgroup::", file=sys.stderr)
            # Defer the error message until after the group to make them easier
            # to find in the log
            if failed:
                command = " ".join(args)
                print(f"::error::`{command}` failed", file=sys.stderr)

    if dylib_path is None:
        session.error("could not find path to compiled dylib artifact")
        return

    _run_cargo(
        session, "run", "--manifest-path=pyo3-verify-nostd/Cargo.toml", "--", dylib_path
    )


def _clippy(
    session: nox.Session,
    *,
    env: dict[str, str] | None = None,
    implementation: Implementation | None = None,
    version: tuple[int, int] | None = None,
    free_threaded: bool = FREE_THREADED_BUILD,
) -> bool:
    success = True
    env = env or os.environ
    impl = implementation or platform.python_implementation()

    for feature_set in _get_feature_sets(version=version, free_threaded=free_threaded):
        supports_embedding = impl == "CPython" and (
            feature_set is None or "abi3t" not in feature_set
        )
        exclude = () if supports_embedding else ("--exclude=plugin_example",)

        try:
            _run_cargo(
                session,
                "clippy",
                "--no-default-features",
                *((f"--features={feature_set}",) if feature_set else ()),
                "--all-targets",
                "--workspace",
                *exclude,
                "--",
                "--deny=warnings",
                env=env,
            )
        except nox.command.CommandFailed:
            success = False
    return success


def _clippy_additional_workspaces(session: nox.Session) -> bool:
    # pyo3-benches and pyo3-ffi-check are in isolated workspaces so that their
    # dependencies do not interact with MSRV.

    success = True

    target = os.environ.get("CARGO_BUILD_TARGET")
    native = target is None or _get_rust_default_target() == target

    try:
        env = os.environ.copy()
        if not native:
            # in cross-compile we need a Python version for `pyo3-ffi` build script,
            # this is the simplest way to hack one in
            env.setdefault("PYO3_CROSS_PYTHON_VERSION", PY_VERSIONS[-1])
        _run_cargo(session, "clippy", _BENCHES, "--workspace", "--all-targets", env=env)
    except Exception:
        success = False

    # Run pyo3-ffi-check only on when not cross-compiling, because it needs to
    # have Python headers to feed to bindgen which gets messy when cross-compiling.
    if native:
        try:
            _run_cargo(session, "clippy", _FFI_CHECK, "--workspace", "--all-targets")
        except Exception:
            success = False
    return success


@nox.session(venv_backend="none")
def bench(session: nox.Session) -> bool:
    _run_cargo(session, "bench", _BENCHES, *session.posargs)


@nox.session
def codspeed(session: nox.Session) -> None:
    codspeed_rust(session)
    codspeed_python(session)


@nox.session(name="codspeed-rust", venv_backend="none")
def codspeed_rust(session: nox.Session) -> None:
    session.chdir(PYO3_DIR / "pyo3-benches")
    _run_cargo(session, "codspeed", "build", *session.posargs)
    _run_cargo(session, "codspeed", "run")


@nox.session(name="codspeed-python")
def codspeed_python(session: nox.Session) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--features")
    args = parser.parse_args(session.posargs)

    session.chdir(PYO3_DIR / "pytests")
    if args.features:
        session.env["MATURIN_PEP517_ARGS"] = f"--features={args.features}"
    # This build can use different Cargo features from the regular test session.
    uv_sync(session, groups=["test"], reinstall_package="pyo3-pytests")
    session.install("pytest-codspeed")
    _run(session, "pytest", "--codspeed", external=True)


@nox.session(name="clippy-all", venv_backend="none")
def clippy_all(session: nox.Session) -> None:
    success = True

    def _clippy_with_config(
        *,
        env: dict[str, str],
        implementation: Implementation,
        version: tuple[int, int] | None,
        free_threaded: bool,
    ) -> None:
        nonlocal success
        success &= _clippy(
            session,
            env=env,
            implementation=implementation,
            version=version,
            free_threaded=free_threaded,
        )

    _for_all_version_configs(session, _clippy_with_config)
    success &= _clippy_additional_workspaces(session)

    if not success:
        session.error("one or more jobs failed")


@nox.session(name="check-all", venv_backend="none")
def check_all(session: nox.Session) -> None:
    success = True

    def _check(
        *,
        env: dict[str, str],
        implementation: Implementation,
        version: tuple[int, int] | None,
        free_threaded: bool,
    ) -> None:
        nonlocal success
        impl = implementation or platform.python_implementation()
        for feature_set in _get_feature_sets(
            version=version, free_threaded=free_threaded
        ):
            supports_embedding = impl == "CPython" and (
                feature_set is None or "abi3t" not in feature_set
            )
            exclude = () if supports_embedding else ("--exclude=plugin_example",)
            try:
                _run_cargo(
                    session,
                    "check",
                    "--no-default-features",
                    *((f"--features={feature_set}",) if feature_set else ()),
                    "--all-targets",
                    "--workspace",
                    *exclude,
                    env=env,
                )
            except Exception:
                success = False

    _for_all_version_configs(session, _check)

    if not success:
        session.error("one or more jobs failed")


@nox.session(venv_backend="none")
def contributors(session: nox.Session) -> None:
    if len(session.posargs) < 1:
        raise Exception("base commit positional argument missing")

    base = session.posargs[0]
    page = 1

    head = "HEAD"
    if len(session.posargs) == 2:
        head = session.posargs[1]

    if len(session.posargs) > 2:
        raise Exception("too many arguments")

    authors = set()

    while True:
        url = (
            f"https://api.github.com/repos/PyO3/pyo3/compare/{base}...{head}"
            f"?page={page}&per_page=100"
        )
        try:
            with urlopen(url) as resp:
                body = json.load(resp)
                has_next = 'rel="next"' in resp.headers.get("Link", "")
        except HTTPError as e:
            with e:
                body = json.load(e)
            raise Exception(
                f"failed to retrieve commits: {e.code} {body['message']}"
            ) from e

        for commit in body["commits"]:
            try:
                authors.add(commit["author"]["login"])
            except KeyError:
                continue

        if has_next:
            page += 1
        else:
            break

    authors = sorted(authors, key=lambda author: author.lower())

    for author in authors:
        print(f"@{author}")


class EmscriptenInfo:
    def __init__(self):
        self.emscripten_dir = PYO3_DIR / "wasm" / "emscripten"
        self.builddir = PYO3_DIR / ".nox/emscripten"
        self.builddir.mkdir(exist_ok=True, parents=True)

        self.pyversion = sys.version.split()[0]
        self.pymajor, self.pyminor, self.pymicro = self.pyversion.split(".")
        self.pymicro, self.pydev = re.match(
            "([0-9]*)([^0-9].*)?", self.pymicro
        ).groups()
        if self.pydev is None:
            self.pydev = ""

        self.pymajorminor = f"{self.pymajor}.{self.pyminor}"
        self.pymajorminormicro = f"{self.pymajorminor}.{self.pymicro}"


@nox.session(name="build-emscripten", venv_backend="none")
def build_emscripten(session: nox.Session):
    info = EmscriptenInfo()
    _run(
        session,
        "make",
        "-C",
        str(info.emscripten_dir),
        f"PYTHON={sys.executable}",
        f"BUILDROOT={info.builddir}",
        f"PYMAJORMINORMICRO={info.pymajorminormicro}",
        f"PYPRERELEASE={info.pydev}",
        external=True,
    )


@nox.session(name="test-emscripten", venv_backend="none")
def test_emscripten(session: nox.Session):
    info = EmscriptenInfo()

    libdir = info.builddir / f"install/Python-{info.pyversion}/lib"
    pythonlibdir = libdir / f"python{info.pymajorminor}"

    target = "wasm32-unknown-emscripten"

    session.env["CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUNNER"] = "python " + str(
        info.emscripten_dir / "runner.py"
    )
    session.env["RUSTFLAGS"] = " ".join(
        [
            f"-L native={libdir}",
            "-C link-arg=--preload-file",
            f"-C link-arg={pythonlibdir}@/lib/python{info.pymajorminor}",
            f"-C link-arg=-lpython{info.pymajorminor}",
            "-C link-arg=-lexpat",
            "-C link-arg=-lffi",
            "-C link-arg=-lmpdec",
            "-C link-arg=-lhacl",
            "-C link-arg=-sUSE_SQLITE3",
            "-C link-arg=-sUSE_ZLIB",
            "-C link-arg=-sUSE_BZIP2",
            "-C link-arg=-sEXPORTED_FUNCTIONS=_main,__PyRuntime",
            "-C link-arg=-sALLOW_MEMORY_GROWTH=1",
            "-C link-arg=-sSTACK_SIZE=262144",
            # https://github.com/python/cpython/issues/156780
            "-C link-arg=-sMAIN_MODULE=2",
        ]
    )
    session.env["RUSTDOCFLAGS"] = " ".join(
        [session.env["RUSTFLAGS"], session.env.get("RUSTDOCFLAGS", "")]
    )
    session.env["CARGO_BUILD_TARGET"] = target
    session.env["PYO3_CROSS_LIB_DIR"] = pythonlibdir
    _run(session, "rustup", "target", "add", target, "--toolchain", "stable")

    emsdk_env = next(info.builddir.glob("**/emsdk-cache/**/emsdk_env.sh"))

    _run(
        session,
        "bash",
        "-c",
        # FIXME: remove `--lib --tests` once `sMAIN_MODULE=2` above is dropped (this breaks the build for the
        # `examples`; they are `cdylib` and have `sSIDE_MODULE` set).
        f"source {emsdk_env} && cargo test --lib --tests {' '.join(quote(arg) for arg in session.posargs)}",
    )


class WasiInfo:
    def __init__(self):
        self.wasi_dir = PYO3_DIR / "wasm" / "wasi"
        self.builddir = PYO3_DIR / ".nox/wasi"
        self.builddir.mkdir(exist_ok=True, parents=True)

        self.pyversion = sys.version.split()[0]
        self.pymajor, self.pyminor = self.pyversion.split(".")[:2]
        self.pymajorminor = f"{self.pymajor}.{self.pyminor}"

        # In CI the WASI SDK is installed by setup-wasi-sdk-action (sets WASI_SDK_PATH);
        # otherwise the Makefile downloads it into the build dir.
        wasi_sdk_env = os.environ.get("WASI_SDK_PATH")
        self.wasi_sdk = (
            Path(wasi_sdk_env) if wasi_sdk_env else self.builddir / "wasi-sdk"
        )
        self.cpython_dir = self.builddir / "build" / f"Python-{self.pyversion}"
        crossbuild_dir = self.cpython_dir / "cross-build" / "wasm32-wasip1"
        self.libdir = crossbuild_dir / "build" / f"lib.wasi-wasm32-{self.pymajorminor}"


def _make_wasm(session: nox.Session, info: WasiInfo, *targets: str):
    _run(
        session,
        "make",
        "-C",
        str(info.wasi_dir),
        *targets,
        f"PYTHON={sys.executable}",
        f"BUILDROOT={info.builddir}",
        f"PYMAJORMINORMICRO={info.pyversion}",
        external=True,
    )


@nox.session(name="prepare-wasm", venv_backend="none")
def prepare_wasm(session: nox.Session):
    import tomllib

    info = WasiInfo()
    _make_wasm(session, info, "prepare")

    with (info.cpython_dir / "Platforms/WASI/config.toml").open("rb") as config_file:
        wasi_sdk_version = tomllib.load(config_file)["targets"]["wasi-sdk"]

    session.log("CPython requires WASI SDK %s", wasi_sdk_version)
    if github_output := os.environ.get("GITHUB_OUTPUT"):
        with open(github_output, "a") as output_file:
            print(f"wasi-sdk-version={wasi_sdk_version}", file=output_file)


@nox.session(name="build-wasm", venv_backend="none")
def build_wasm(session: nox.Session):
    _make_wasm(session, WasiInfo())


@nox.session(name="test-wasm", venv_backend="none")
def test_wasm(session: nox.Session):
    info = WasiInfo()

    target = "wasm32-wasip1"

    # if wasmtime was installed by build-wasm, this is where it would be;
    # in CI it is installed by the wasmtime/setup action
    session.env["PATH"] = (
        f"{info.builddir / 'wasmtime'}{os.pathsep}{os.environ['PATH']}"
    )
    session.env["PYO3_CROSS_LIB_DIR"] = str(info.libdir)
    session.env["CARGO_BUILD_TARGET"] = target
    # The checkout is mounted at `/`; point the embedded interpreter at the stdlib and
    # the WASI build outputs.
    build_lib_dir = info.libdir.relative_to(info.cpython_dir).as_posix()
    session.env["CARGO_TARGET_WASM32_WASIP1_RUNNER"] = (
        f"wasmtime run --dir {info.cpython_dir}::/ --env PYTHONPATH=/Lib:/{build_lib_dir}"
    )
    session.env["RUSTFLAGS"] = " ".join(
        [
            f"-C link-arg=-L{info.wasi_sdk}/share/wasi-sysroot/lib/wasm32-wasi",
            "-C link-arg=-lwasi-emulated-signal",
            "-C link-arg=-lwasi-emulated-process-clocks",
            "-C link-arg=-lwasi-emulated-getpid",
            "-C link-arg=-lpthread",
            "-C link-arg=-lHacl_Hash_MD5",
            "-C link-arg=-lHacl_Hash_SHA1",
            "-C link-arg=-lHacl_Hash_SHA2",
            "-C link-arg=-lHacl_Hash_SHA3",
            "-C link-arg=-lHacl_Hash_BLAKE2",
            "-C link-arg=-lHacl_HMAC",
            "-C link-arg=-lexpat",
        ]
    )
    session.env["RUSTDOCFLAGS"] = " ".join(
        [session.env["RUSTFLAGS"], session.env.get("RUSTDOCFLAGS", "")]
    )
    _run(session, "rustup", "target", "add", target, "--toolchain", "stable")

    _run(session, "cargo", "test", *session.posargs, external=True)


@nox.session(name="test-cross-compilation-windows")
def test_cross_compilation_windows(session: nox.Session):
    session.install("cargo-xwin")

    env = os.environ.copy()
    env["XWIN_ARCH"] = "x86_64"

    # abi3
    _run_cargo(
        session,
        "build",
        "--manifest-path",
        "examples/templates/maturin-starter/Cargo.toml",
        "--features",
        "abi3",
        "--target",
        "x86_64-pc-windows-gnu",
        env=env,
    )
    _run_cargo(
        session,
        "xwin",
        "build",
        "--cross-compiler",
        "clang",
        "--manifest-path",
        "examples/templates/maturin-starter/Cargo.toml",
        "--features",
        "abi3",
        "--target",
        "x86_64-pc-windows-msvc",
        env=env,
    )

    # non-abi3
    env["PYO3_CROSS_PYTHON_VERSION"] = "3.13"
    _run_cargo(
        session,
        "build",
        "--manifest-path",
        "examples/templates/maturin-starter/Cargo.toml",
        "--target",
        "x86_64-pc-windows-gnu",
        env=env,
    )
    _run_cargo(
        session,
        "xwin",
        "build",
        "--cross-compiler",
        "clang",
        "--manifest-path",
        "examples/templates/maturin-starter/Cargo.toml",
        "--target",
        "x86_64-pc-windows-msvc",
        env=env,
    )


@nox.session(venv_backend="none")
def docs(session: nox.Session, nightly: bool = False, internal: bool = False) -> None:
    rustdoc_flags = ["-Dwarnings"]
    toolchain = None
    cargo_flags = []

    nightly = nightly or ("nightly" in session.posargs)
    internal = internal or ("internal" in session.posargs)

    if "open" in session.posargs:
        cargo_flags.append("--open")

    if nightly:
        rustdoc_flags.append("--cfg docsrs")
        toolchain = "nightly"
        cargo_flags.extend(["-Z", "unstable-options", "-Z", "rustdoc-scrape-examples"])

    if internal:
        rustdoc_flags.append("--Z unstable-options")
        rustdoc_flags.append("--document-hidden-items")
        rustdoc_flags.extend(("--html-after-content", ".netlify/internal_banner.html"))
        cargo_flags.append("--document-private-items")
    else:
        cargo_flags.extend(["--exclude=pyo3-macros", "--exclude=pyo3-macros-backend"])

    rustdoc_flags.append(session.env.get("RUSTDOCFLAGS", ""))
    session.env["RUSTDOCFLAGS"] = " ".join(rustdoc_flags)

    features = "full"

    shutil.rmtree(PYO3_DOCS_TARGET, ignore_errors=True)
    _run_cargo(
        session,
        "doc",
        "--lib",
        "--no-default-features",
        f"--features={features}",
        "--no-deps",
        "--workspace",
        *cargo_flags,
        toolchain=toolchain,
    )


@nox.session(name="build-guide", venv_backend="none")
def build_guide(session: nox.Session):
    shutil.rmtree(PYO3_GUIDE_TARGET, ignore_errors=True)
    _run(
        session,
        "mdbook",
        "build",
        "-d",
        str(PYO3_GUIDE_TARGET),
        "guide",
        *session.posargs,
        external=True,
    )
    for license in ("LICENSE-APACHE", "LICENSE-MIT"):
        target_file = PYO3_GUIDE_TARGET / license
        target_file.unlink(missing_ok=True)
        shutil.copy(PYO3_DIR / license, target_file)


@nox.session(name="build-netlify-site")
def build_netlify_site(session: nox.Session):
    # Remove netlify_build directory if it exists
    netlify_build = Path("netlify_build")
    if netlify_build.exists():
        shutil.rmtree(netlify_build)

    url = "https://github.com/PyO3/pyo3/archive/gh-pages.tar.gz"
    with urlopen(url) as response, tarfile.open(fileobj=response, mode="r|gz") as tar:
        tar.extractall()
    shutil.move("pyo3-gh-pages", "netlify_build")

    preview = "--preview" in session.posargs
    if preview:
        session.posargs.remove("--preview")

    session.install("towncrier")
    # Save a copy of the changelog to restore later
    changelog = (PYO3_DIR / "CHANGELOG.md").read_text()

    # Build the changelog
    session.run(
        "towncrier", "build", "--keep", "--version", "Unreleased", "--date", "TBC"
    )

    # Build the guide
    build_guide(session)
    PYO3_GUIDE_TARGET.rename("netlify_build/main")

    # Restore the original changelog
    (PYO3_DIR / "CHANGELOG.md").write_text(changelog)
    session.run("git", "restore", "--staged", "CHANGELOG.md", external=True)

    # Build the main branch docs
    docs(session)
    PYO3_DOCS_TARGET.rename("netlify_build/main/doc")

    # Build the internal docs
    docs(session, nightly=True, internal=True)
    (netlify_build / "internal").mkdir(parents=True, exist_ok=True)
    PYO3_DOCS_TARGET.rename("netlify_build/internal/doc")

    _build_netlify_redirects(preview)


def _build_netlify_redirects(preview: bool) -> None:
    current_version = os.environ.get("PYO3_VERSION")

    with ExitStack() as stack:
        redirects_file = stack.enter_context(open("netlify_build/_redirects", "w"))
        headers_file = stack.enter_context(open("netlify_build/_headers", "w"))
        for d in glob("netlify_build/v*"):
            version = d.removeprefix("netlify_build/v")
            redirects_file.write(
                f"/v{version}/doc/* https://docs.rs/pyo3/{version}/:splat\n"
            )

            # for versions other than the current version, set noindex
            if version != current_version:
                headers_file.write(f"/v{version}/*\n  X-Robots-Tag: noindex\n")
                continue

            # for the current version, index all files and set canonical links where possible
            for file in glob(f"{d}/**", recursive=True):
                file_path = file.removeprefix("netlify_build")
                url_path = _url_path_from_file_path(file_path)

                for path in _url_and_file_paths(url_path, file_path):
                    headers_file.write(
                        f'{path}\n  Link: <https://pyo3.rs{url_path}>; rel="canonical"\n'
                    )

        # main files should be indexed and canonical
        for file in glob("netlify_build/main/**", recursive=True):
            file_path = file.removeprefix("netlify_build")
            url_path = _url_path_from_file_path(file_path)

            for path in _url_and_file_paths(url_path, file_path):
                headers_file.write(
                    f'{path}\n  Link: <https://pyo3.rs{url_path}>; rel="canonical"\n'
                )

        # for internal docs, set noindex for all files
        headers_file.write("/internal/*\n  X-Robots-Tag: noindex\n")

        # Add latest redirect
        if current_version is not None:
            redirects_file.write(f"/latest/* /v{current_version}/:splat 302\n")

        # some backwards compatbiility redirects
        redirects_file.write(
            """\
/latest/building_and_distribution/* /latest/building-and-distribution/:splat 302
/latest/building_and_distribution/multiple_python_versions/* /latest/building-and-distribution/multiple-python-versions:splat 302
/latest/function/error_handling/* /latest/function/error-handling/:splat 302
/latest/getting_started/* /latest/getting-started/:splat 302
/latest/python_from_rust/* /latest/python-from-rust/:splat 302
/latest/python_typing_hints/* /latest/python-typing-hints/:splat 302
/latest/trait_bounds/* /latest/trait-bounds/:splat 302
"""
        )

        # Add landing page redirect
        if preview:
            redirects_file.write("/ /main/ 302\n")
        else:
            redirects_file.write(f"/ /v{current_version}/ 302\n")

        # Add main doc redirect
        redirects_file.write("/main/doc /main/doc/pyo3")


def _url_path_from_file_path(file_path: str) -> str:
    """Removes index.html and/or .html suffix to match the page URL on the final netlify site"""
    url_path = file_path
    if url_path.endswith("index.html"):
        url_path = url_path[: -len("index.html")]
    elif url_path.endswith(".html"):
        url_path = url_path[: -len(".html")]
    return url_path


def _url_and_file_paths(url_path: str, file_path: str) -> tuple[str, str]:
    """Returns all combinations of url and file paths with and without index.html suffix"""
    if url_path == file_path:
        return (url_path,)
    else:
        return (url_path, file_path)


@nox.session(name="check-guide")
def check_guide(session: nox.Session):
    # reuse other sessions, but with default args
    posargs = [*session.posargs]
    del session.posargs[:]
    build_guide(session)
    docs(session)
    session.posargs.extend(posargs)

    if toml is None:
        session.error("requires Python 3.11 or `toml` to be installed")
    pyo3_version = toml.loads((PYO3_DIR / "Cargo.toml").read_text())["package"][
        "version"
    ]

    remaps = {
        f"file://{PYO3_GUIDE_TARGET}/doc/": f"file://{PYO3_DOCS_TARGET}/",
        "https://docs.rs/pyo3/latest/pyo3/": f"file://{PYO3_DOCS_TARGET}/pyo3/",
        f"https://docs.rs/pyo3/v{pyo3_version}/": f"file://{PYO3_DOCS_TARGET}/",
        f"https://pyo3.rs/v{pyo3_version}/doc/": f"file://{PYO3_DOCS_TARGET}/",
        f"https://pyo3.rs/v{pyo3_version}": f"file://{PYO3_GUIDE_TARGET}",
        "https://pyo3.rs/main/doc$": f"file://{PYO3_DOCS_TARGET}/pyo3",
        "https://pyo3.rs/main/doc/": f"file://{PYO3_DOCS_TARGET}/",
        "https://pyo3.rs/main/": f"file://{PYO3_GUIDE_TARGET}/",
        "https://pyo3.rs/latest/doc/": f"file://{PYO3_DOCS_TARGET}/",
        "https://pyo3.rs/latest/": f"file://{PYO3_GUIDE_TARGET}/",
        # bypass fragments for edge cases
        # blob links
        "(https://github.com/[^/]+/[^/]+/blob/[^#]+)#[a-zA-Z0-9._-]*": "$1",
        # issue comments
        "(https://github.com/[^/]+/[^/]+/issues/[0-9]+)#issuecomment-[0-9]*": "$1",
        # rust docs
        "(https://docs.rs/[^#]+)#[a-zA-Z0-9._-]*": "$1",
    }

    excludes = [
        # The current release tag may not exist yet (e.g. on the release PR itself).
        rf"^https://github\.com/pyo3/pyo3/compare/[^/]+\.{{3}}v{re.escape(pyo3_version)}$",
        # exclude some old http links from copyright notices, known to fail
        "http://www.adobe.com/",
        "http://www.nhncorp.com/",
        # PR seems to be gone, possibly user deleted account?
        "https://github.com/PyO3/pyo3/pull/938",
        # This article returns HTTP 202 on GitHub Actions runners.
        (
            r"^https://towardsdatascience\.com/"
            r"nine-rules-for-writing-python-extensions-in-rust-d35ea3a4ec29/$"
        ),
    ]

    common_args = (
        *(f"--remap={key} {value}" for key, value in remaps.items()),
        *(f"--exclude={arg}" for arg in excludes),
        "--cache",
        "--max-cache-age=7d",
        "--cache-exclude-status=400..600",
        "--accept=200,429",
        *session.posargs,
    )

    try:
        # check all links in the guide
        _run(
            session,
            "lychee",
            "--include-fragments",
            str(PYO3_GUIDE_TARGET),
            f"--root-dir={PYO3_GUIDE_TARGET}",
            *common_args,
            external=True,
        )
        # check external links in the docs
        # (intra-doc links are checked by rustdoc)
        _run(
            session,
            "lychee",
            str(PYO3_DOCS_TARGET),
            # don't check intra-doc links, rustdoc already handled those
            f"--exclude=file://{PYO3_DOCS_TARGET}",
            *common_args,
            external=True,
        )
    except nox.command.CommandFailed:
        # on `main`, we ignore link check failures to allow the site to still be updated on push to main,
        # we want to run the link checker on main to populate the GitHub actions cache so PRs run more reliably.
        if os.environ.get("GITHUB_REF", "") != "refs/heads/main":
            raise


@nox.session(name="format-guide", venv_backend="none")
def format_guide(session: nox.Session):
    fence_line = "//! ```\n"

    for path in Path("guide").glob("**/*.md"):
        session.log("Working on %s", path)
        lines = iter(path.read_text().splitlines(True))
        new_lines = []

        for line in lines:
            new_lines.append(line)
            if not re.search("```rust(,.*)?$", line):
                continue

            # Found a code block fence, gobble up its lines and write to temp. file
            prefix = line[: line.index("```")]
            with tempfile.NamedTemporaryFile("w", delete=False) as file:
                tempname = file.name
                file.write(fence_line)
                for line in lines:
                    if line == prefix + "```\n":
                        break
                    file.write(("//! " + line[len(prefix) :]).rstrip() + "\n")
                file.write(fence_line)

            # Format it (needs nightly rustfmt for `format_code_in_doc_comments`)
            _run(
                session,
                "rustfmt",
                "+nightly",
                "--config",
                "format_code_in_doc_comments=true",
                "--config",
                "reorder_imports=false",
                tempname,
            )

            # Re-read the formatted file, add its lines, and delete it
            with open(tempname, "r") as file:
                for line in file:
                    if line == fence_line:
                        continue
                    new_lines.append((prefix + line[4:]).rstrip() + "\n")
            os.unlink(tempname)

            new_lines.append(prefix + "```\n")

        path.write_text("".join(new_lines))


def _format_ffi_extern(session: nox.Session, *, check: bool = False):
    """Format extern blocks inside extern_libpython! macros in pyo3-ffi.

    rustfmt cannot format inside macro invocations, so this temporarily
    replaces `extern_libpython!` with plain `extern "C"` blocks, runs rustfmt,
    and then restores the macro invocations.

    When check=True, errors out if any file would change (CI mode).
    """
    ffi_src = PYO3_DIR / "pyo3-ffi" / "src"
    # Pattern for default ABI: `extern_libpython! {`
    default_re = re.compile(r"^(\s*)extern_libpython!\s*\{", re.MULTILINE)
    # Pattern for explicit ABI: `extern_libpython! { "C-unwind" {`
    explicit_re = re.compile(
        r'^(\s*)extern_libpython!\s*\{\s*"([^"]+)"\s*\{', re.MULTILINE
    )
    # Use #[doc] attributes as sentinels instead of /* */ comments to avoid
    # rustfmt re-indenting them (rustfmt aligns block comments with nearby
    # trailing comments, but leaves #[doc] attributes in place).
    SENTINEL_DEFAULT = '#[doc = "__extern_libpython_default__"]'
    SENTINEL_EXPLICIT = '#[doc = "__extern_libpython_explicit__:'
    SENTINEL_EXPLICIT_CLOSE = "/* __extern_libpython_explicit_close__ */"

    def replace_explicit(m):
        indent = m.group(1)
        abi = m.group(2)
        return f'{indent}{SENTINEL_EXPLICIT}{abi}__"]\n{indent}extern "{abi}" {{'

    def replace_default(m):
        indent = m.group(1)
        return f'{indent}{SENTINEL_DEFAULT}\n{indent}extern "C" {{'

    # Pattern for the double closing brace of explicit ABI blocks:
    # `extern_libpython! { "abi" { ... }}` has two closing braces, but after
    # replacing the opening we only have one opening brace, so we need to
    # remove the extra closing brace before running rustfmt.
    explicit_close_re = re.compile(r"\}\}", re.MULTILINE)

    originals = {}
    files_to_format = []
    for path in sorted(ffi_src.rglob("*.rs")):
        if path.name == "macros.rs":
            continue
        content = path.read_text()
        if "extern_libpython!" not in content:
            continue

        # Replace explicit ABI first (more specific pattern)
        new_content = explicit_re.sub(replace_explicit, content)
        # Fix double closing braces for explicit ABI blocks: the explicit
        # pattern `extern_libpython! { "abi" { ... }}` has an outer `}` for
        # the macro invocation that must be removed after we replaced the
        # opening with a plain `extern "abi" {`.
        if SENTINEL_EXPLICIT in new_content:
            new_content = explicit_close_re.sub(
                f"}} {SENTINEL_EXPLICIT_CLOSE}", new_content
            )
        # Replace default ABI
        new_content = default_re.sub(replace_default, new_content)

        if new_content != content:
            originals[path] = content
            path.write_text(new_content, newline="\n")
            files_to_format.append(path)

    if not files_to_format:
        session.log("No extern_libpython! blocks found to format")
        return

    # Run rustfmt on the modified files
    try:
        _run(session, "rustfmt", *[str(f) for f in files_to_format])
    except Exception:
        # Restore originals on failure
        for path, content in originals.items():
            path.write_text(content, newline="\n")
        raise

    # Restore the macro invocations
    sentinel_default_re = re.compile(
        r'^(\s*)#\[doc = "__extern_libpython_default__"\]\n\s*extern "C" \{',
        re.MULTILINE,
    )
    sentinel_explicit_re = re.compile(
        r'^(\s*)#\[doc = "__extern_libpython_explicit__:([^_]+)__"\]\n\s*extern "[^"]*" \{',
        re.MULTILINE,
    )

    changed = []
    for path in files_to_format:
        content = path.read_text()

        content = sentinel_explicit_re.sub(
            lambda m: f'{m.group(1)}extern_libpython! {{ "{m.group(2)}" {{', content
        )
        # Restore the double closing brace for explicit ABI blocks
        content = content.replace(f"}} {SENTINEL_EXPLICIT_CLOSE}", "}}")
        content = sentinel_default_re.sub(
            lambda m: f"{m.group(1)}extern_libpython! {{", content
        )

        if check and content != originals[path]:
            changed.append(path)
            # Restore original so we don't leave dirty files in CI
            path.write_text(originals[path], newline="\n")
        else:
            path.write_text(content, newline="\n")

    if check and changed:
        session.error(
            "extern_libpython! blocks are not formatted:\n"
            + "\n".join(f"  {p}" for p in changed)
            + "\n\nRun `nox -s format-ffi-extern` to fix."
        )

    session.log(f"Formatted extern_libpython! blocks in {len(files_to_format)} files ✓")


@nox.session(name="format-ffi-extern", venv_backend="none")
def format_ffi_extern(session: nox.Session):
    _format_ffi_extern(session)


_INNER_CFG_RE = re.compile(r"^#!\[\s*cfg\s*\((.*)\)\s*\]\s*$")
_FEATURE_RE = re.compile(r'feature\s*=\s*"([^"]+)"')


def _read_inner_cfgs(path: Path) -> list[str]:
    """Return the bodies of leading `#![cfg(...)]` inner attributes."""
    cfgs: list[str] = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            stripped = line.strip()
            if stripped == "" or stripped.startswith("//"):
                continue
            if not stripped.startswith("#!["):
                break
            m = _INNER_CFG_RE.match(stripped)
            if m:
                cfgs.append(m.group(1).strip())
    return cfgs


@nox.session(name="check-test-features", venv_backend="none")
def check_test_features(session: nox.Session) -> None:
    if toml is None:
        session.error("requires Python 3.11 or `toml` to be installed")

    expected_tests = {}
    errors = []
    for path in sorted((PYO3_DIR / "tests").glob("test_*.rs")):
        features = set()
        for body in _read_inner_cfgs(path):
            feature = _FEATURE_RE.search(body)
            if not feature:
                continue

            if feature.group(0) != body:
                # To keep the this check simple, expect a single simple `cfg` per required feature
                errors.append(
                    f'{path}: please use simple `#![cfg(feature = "...")] for feature predicates, got `#![cfg({body})]`'
                )

            features.add(feature.group(1))

        if features:
            expected_tests[path.stem] = sorted(features)

    declared_tests = {
        test["name"]: test
        for test in toml.loads((PYO3_DIR / "Cargo.toml").read_text()).get("test", [])
    }
    all_test_names = sorted(expected_tests.keys() | declared_tests.keys())

    for test in all_test_names:
        declared = declared_tests.get(test, {})

        if (expected := expected_tests.get(test)) is None:
            if declared.get("harness", True):
                # `test_compile_error` (e.g.) has a custom `main`, this lint can't currently
                # handle that.
                errors.append(f"Remove [[test]] entry for {test!r} from Cargo.toml")
            continue

        declared_features = declared.get("required-features", [])

        if set(declared_features) != set(expected):
            errors.append(
                f"""- Update Cargo.toml for test {test}:

    [[test]]
    name = "{test}"
    required-features = [{", ".join(f'"{f}"' for f in expected)}]
                """
            )

    if errors:
        print("Errors found in test feature predicates:", file=sys.stderr)
        for error in errors:
            print("  " + error, file=sys.stderr)
        session.error()


@nox.session(name="address-sanitizer", venv_backend="none")
def address_sanitizer(session: nox.Session):
    _run_cargo(
        session,
        "test",
        "--release",
        "-Zbuild-std",
        f"--target={_get_rust_default_target()}",
        "--",
        "--test-threads=1",
        env={
            "RUSTFLAGS": "-Zsanitizer=address",
            "RUSTDOCFLAGS": "-Zsanitizer=address",
            "ASAN_OPTIONS": "detect_leaks=0",
        },
        toolchain="nightly",
    )


_IGNORE_CHANGELOG_PR_CATEGORIES = (
    "release",
    "docs",
    "ci",
    "internal",
    "refactor",
)


@nox.session(name="check-changelog")
def check_changelog(session: nox.Session):
    if not _is_github_actions():
        session.error("Can only check changelog on github actions")

    event_path = os.environ["GITHUB_EVENT_PATH"]

    with open(event_path) as event_file:
        event = json.load(event_file)

    for category in _IGNORE_CHANGELOG_PR_CATEGORIES:
        if event["pull_request"]["title"].startswith(f"{category}:"):
            session.skip(f"PR title starts with {category}")

    for label in event["pull_request"]["labels"]:
        if label["name"] == "CI-skip-changelog":
            session.skip("CI-skip-changelog label applied")

    issue_number = event["pull_request"]["number"]

    newsfragments = PYO3_DIR / "newsfragments"

    fragments = tuple(
        filter(
            Path.exists,
            (
                newsfragments / f"{issue_number}.{change_type}.md"
                for change_type in ("packaging", "added", "changed", "removed", "fixed")
            ),
        )
    )

    if not fragments:
        session.error(
            "Changelog entry not found, please add one (or more) to the `newsfragments` directory.\n"
            "Alternatively, start the PR title with `docs:`, `refactor:`, or `internal:` if applicable.\n"
            "See https://github.com/PyO3/pyo3/blob/main/Contributing.md#documenting-changes for more information."
        )

    print("Found newsfragments:")
    for fragment in fragments:
        print(fragment.name)


@nox.session(name="use-msrv-lockfile", venv_backend="none")
def use_msrv_lockfile(session: nox.Session):
    shutil.copyfile(PYO3_DIR / "Cargo.msrv.lock", PYO3_DIR / "Cargo.lock")


@nox.session(name="update-msrv-lockfiles", venv_backend="none")
def update_msrv_lockfiles(session: nox.Session):
    lockfile = PYO3_DIR / "Cargo.lock"
    snapshot = PYO3_DIR / "Cargo.msrv.lock"
    original = lockfile.read_bytes() if lockfile.exists() else None
    env = {"CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS": "fallback"}
    try:
        if snapshot.exists():
            shutil.copyfile(snapshot, lockfile)
        else:
            lockfile.unlink(missing_ok=True)
        _run_cargo(session, "update", env=env, locked=False)
        # inventory 0.3.26 emits unexpected_cfgs at call sites on Rust < 1.98.
        _run_cargo(
            session,
            "update",
            "-p",
            "inventory",
            "--precise",
            "0.3.25",
            env=env,
            locked=False,
        )
        shutil.copyfile(lockfile, snapshot)
    finally:
        if original is None:
            lockfile.unlink(missing_ok=True)
        else:
            lockfile.write_bytes(original)


@nox.session(name="ffi-check")
def ffi_check(session: nox.Session):
    env = os.environ.copy()
    if sys.platform == "win32" and sys.implementation.name == "graalpy":
        import __graalpython__

        # GraalPy's `python-native.dll` is in a separate directory to the regular `libdir`
        env["PATH"] = os.pathsep.join((__graalpython__.capi_home, env.get("PATH", "")))

    # on windows, missing symbols are reported best at link time against a
    # proper import library, so running with raw dylib disabled gets the best
    # feedback. Exercise both paths.
    no_raw_dylib_env = {**env, "PYO3_USE_RAW_DYLIB": "0"}
    raw_dylib_env = {**env, "PYO3_USE_RAW_DYLIB": "1"}
    if sys.platform == "win32":
        # only relevant to run this on windows; the env var is ignored on
        # other platforms
        _run_cargo(session, "run", _FFI_CHECK, env=no_raw_dylib_env)
    _run_cargo(session, "run", _FFI_CHECK, env=raw_dylib_env)
    _check_raw_dylib_macro(session)


@nox.session(name="test-version-limits")
def test_version_limits(session: nox.Session):
    env = os.environ.copy()
    with _config_file() as config_file:
        env["PYO3_CONFIG_FILE"] = config_file.name

        # Oldest-support Python version - 1 should error
        assert "3.7" not in PY_VERSIONS
        config_file.set("CPython", "3.7")
        _run_cargo(session, "check", env=env, expect_error=True)

        # We allow building with our max version + 1, to support
        # development work
        assert "3.16" not in PY_VERSIONS
        config_file.set("CPython", "3.16")
        _run_cargo(session, "check", env=env)

        # We do not allow allow building with max version + 2
        assert "3.17" not in PY_VERSIONS
        config_file.set("CPython", "3.17")
        _run_cargo(session, "check", env=env, expect_error=True)

        # ... but should build with PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1
        env["PYO3_USE_ABI3_FORWARD_COMPATIBILITY"] = "1"
        _run_cargo(session, "check", env=env)
        del env["PYO3_USE_ABI3_FORWARD_COMPATIBILITY"]

        # and PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY=1
        env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"] = "1"
        _run_cargo(session, "check", env=env)
        del env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"]

        # max version + 2 should build if abi3 is explicitly requested
        _run_cargo(session, "check", "--features=pyo3/abi3", env=env)

        # max_version + 1 also should build with forward compatibility
        config_file.set("CPython", "3.16")
        env["PYO3_USE_ABI3_FORWARD_COMPATIBILITY"] = "1"
        _run_cargo(session, "check", env=env)
        del env["PYO3_USE_ABI3_FORWARD_COMPATIBILITY"]

        # including the other spelling for the environment variable
        env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"] = "1"
        _run_cargo(session, "check", env=env)
        del env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"]

        # or if abi3 is explicitly requested
        _run_cargo(session, "check", "--features=pyo3/abi3", env=env)

        # we only support 3.12 PyPy
        assert "3.11" not in PYPY_VERSIONS
        config_file.set("PyPy", "3.11")
        _run_cargo(session, "check", env=env, expect_error=True)

        # 3.13t is no longer supported
        config_file.set("CPython", "3.13t")
        _run_cargo(session, "check", env=env, expect_error=True)

        # 3.14t is PyO3's minimum version of free-threaded Python
        config_file.set("CPython", "3.14t")
        _run_cargo(session, "check", env=env)

        # 3.15t is PyO3's maximum version of free-threaded Python
        config_file.set("CPython", "3.15t")
        _run_cargo(session, "check", env=env)

        # 3.16t should build with abi3t forward compatibility
        config_file.set("CPython", "3.16t")
        env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"] = "1"
        _run_cargo(session, "check", env=env)
        del env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"]

        # 3.17t isn't supported
        config_file.set("CPython", "3.17t")
        _run_cargo(session, "check", env=env, expect_error=True)

        # Setting PYO3_USE_ABI3T_FORWARD_COMPATIBILITY=1 succeeds
        env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"] = "1"
        _run_cargo(session, "check", env=env)
        del env["PYO3_USE_STABLE_ABI_FORWARD_COMPATIBILITY"]

        # 3.17t CPython should build if abi3t is explicitly requested
        _run_cargo(session, "check", "--features=pyo3/abi3t", env=env)

        # abi3t builds should succeed on Python versions that do not support abi3t
        config_file.set("CPython", "3.14")
        _run_cargo(session, "check", "--features=pyo3/abi3t", env=env)

        # the build should also succeed if both abi3 and abi3t features are enabled
        config_file.set("CPython", "3.14")
        _run_cargo(session, "check", "--features=pyo3/abi3t,pyo3/abi3", env=env)

    # attempt to build with latest version and check that abi3 version
    # configured matches the feature
    max_minor_version = max(int(v.split(".")[1]) for v in ABI3_PY_VERSIONS)
    with tempfile.TemporaryFile() as stderr:
        env = os.environ.copy()
        env["PYO3_PRINT_CONFIG"] = "1"  # get diagnostics from the build
        env["PYO3_NO_PYTHON"] = "1"  # isolate the build from local Python
        _run_cargo(
            session,
            "check",
            f"--features=pyo3/abi3-py3{max_minor_version}",
            env=env,
            stderr=stderr,
            expect_error=True,
        )
        stderr.seek(0)
        stderr = stderr.read().decode()
    # NB if this assertion fails with something like
    # "An abi3-py3* feature must be specified when compiling without a Python
    # interpreter."
    #
    # then `STABLE_ABI_MAX_MINOR` in `pyo3-build-config/src/impl_.rs` is probably outdated.
    assert f"version=3.{max_minor_version}" in stderr, (
        f"Expected to see version=3.{max_minor_version}, got: \n\n{stderr}"
    )


def _check_raw_dylib_macro(session: nox.Session):
    """Check that extern_libpython! macro covers all supported Python DLL names."""
    min_version, max_version = _parse_supported_interpreter_version("cpython")
    min_minor = int(min_version.split(".")[1])
    max_minor = int(max_version.split(".")[1])

    # Build the set of DLL names that default_lib_name_windows can produce
    expected_dlls = {"python3", "python3_d"}
    for minor in range(min_minor, max_minor + 2):  # allow prerelease of next version
        expected_dlls.add(f"python3{minor}")
        expected_dlls.add(f"python3{minor}_d")
        if minor >= 13:
            expected_dlls.add(f"python3{minor}t")
            expected_dlls.add(f"python3{minor}t_d")
        if minor >= 15:
            expected_dlls.add("python3t")
            expected_dlls.add("python3t_d")

    # PyPy DLL names (libpypy3.X-c.dll)
    pypy_min, pypy_max = _parse_supported_interpreter_version("pypy")
    pypy_min_minor = int(pypy_min.split(".")[1])
    pypy_max_minor = int(pypy_max.split(".")[1])
    for minor in range(
        pypy_min_minor,
        pypy_max_minor + 2,  # allow prerelease of next version
    ):
        expected_dlls.add(f"libpypy3.{minor}-c")

    # GraalPy DLL (python-native.dll)
    expected_dlls.add("python-native")

    # Parse the DLL name list in the extern_libpython!(@impl ...) invocation
    lib_rs = (PYO3_DIR / "pyo3-ffi" / "src" / "impl_" / "macros.rs").read_text()
    found_dlls = set(re.findall(r'"((?:python(?!XY)|libpypy)[^"]+)"', lib_rs))

    missing = expected_dlls - found_dlls
    extra = found_dlls - expected_dlls
    errors = []
    if missing:
        errors.append(
            f"Missing DLL names in extern_libpython! macro: {sorted(missing)}"
        )
    if extra:
        errors.append(f"Extra DLL names in extern_libpython! macro: {sorted(extra)}")
    if errors:
        session.error(
            "\n".join(errors)
            + "\n\nUpdate the extern_libpython! macro in pyo3-ffi/src/impl_/macros.rs"
            + " to match supported Python versions in pyo3-ffi/Cargo.toml"
        )
    session.log(
        f"extern_libpython! macro covers all {len(expected_dlls)} expected DLL names ✓"
    )

    private_fn_allowlist = set(re.findall(r"\[\s*(_Py[A-Za-z0-9_]*)\s*\]", lib_rs))
    required_private_fns = _raw_dylib_x86_private_functions()

    missing = required_private_fns - private_fn_allowlist
    extra = private_fn_allowlist - required_private_fns
    errors = []
    if missing:
        errors.append(
            "Missing x86 raw-dylib workaround entries for CPython private functions: "
            f"{sorted(missing)}"
        )
    if extra:
        errors.append(
            "Unexpected x86 raw-dylib workaround entries for non-CPython/private functions: "
            f"{sorted(extra)}"
        )
    if errors:
        session.error(
            "\n".join(errors)
            + "\n\nUpdate extern_libpython_maybe_private_fn! in pyo3-ffi/src/impl_/macros.rs"
            + " to match the CPython `_Py*` function imports declared via extern_libpython!."
        )
    session.log(
        "extern_libpython_maybe_private_fn! covers all required x86 CPython"
        f" private function imports ({len(required_private_fns)}) ✓"
    )


def _raw_dylib_x86_private_functions() -> set[str]:
    ffi_src = PYO3_DIR / "pyo3-ffi" / "src"
    private_fns = set()
    for path in ffi_src.rglob("*.rs"):
        for block in _iter_extern_libpython_blocks(path.read_text()):
            attrs: list[str] = []
            for line in block.splitlines():
                stripped = line.strip()
                if stripped.startswith("#["):
                    attrs.append(stripped)
                    continue

                match = re.search(r"\bfn\s+(_Py[A-Za-z0-9_]*)\b", stripped)
                if match:
                    if not any(
                        _cfg_attr_is_non_cpython_only(attr)
                        for attr in attrs
                        if attr.startswith("#[cfg(")
                    ):
                        private_fns.add(match.group(1))
                    attrs = []
                    continue

                if stripped and not stripped.startswith("//"):
                    attrs = []

    return private_fns


def _iter_extern_libpython_blocks(source: str) -> Iterator[str]:
    cursor = 0
    while True:
        start = source.find("extern_libpython!", cursor)
        if start == -1:
            return

        block_start = source.find("{", start)
        if block_start == -1:
            return

        depth = 0
        for idx in range(block_start, len(source)):
            if source[idx] == "{":
                depth += 1
            elif source[idx] == "}":
                depth -= 1
                if depth == 0:
                    yield source[block_start + 1 : idx]
                    cursor = idx + 1
                    break
        else:
            return


def _cfg_attr_is_non_cpython_only(attr: str) -> bool:
    """Check if a #[cfg()] attribute targets only non-CPython implementations.

    Functions behind #[cfg(PyPy)] or #[cfg(GraalPy)] are linked against the
    PyPy/GraalPy runtime, not the CPython DLL, so they don't need the x86
    raw-dylib underscore workaround.
    """
    match = re.fullmatch(r"#\[cfg\((.*)\)\]", attr)
    if match is None:
        return False

    return bool(
        re.fullmatch(
            r"\s*(?:any\()?\s*(?:PyPy|GraalPy)\s*(?:,\s*(?:PyPy|GraalPy)\s*)*\)?\s*",
            match.group(1),
        )
    )


_REQUIRED_FOR_NO_STD = {
    "hashbrown",
    "parking_lot",
}


@nox.session(name="check-feature-powerset", venv_backend="none")
def check_feature_powerset(session: nox.Session):
    if toml is None:
        session.error("requires Python 3.11 or `toml` to be installed")

    cargo_toml = toml.loads((PYO3_DIR / "Cargo.toml").read_text())

    # free-threaded builds do not support ABI3 (yet)
    EXPECTED_ABI3_FEATURES = {
        f"abi3-py3{ver.split('.')[1]}" for ver in ABI3_PY_VERSIONS
    }

    EXPECTED_ABI3T_FEATURES = {
        f"abi3t-py3{ver.split('.')[1].strip('t')}" for ver in ABI3T_PY_VERSIONS
    }

    EXCLUDED_FROM_FULL = {
        "nightly",
        "extension-module",
        "full",
        "default",
        "auto-initialize",
        "generate-import-lib",
        "multiple-pymethods",  # Because it's not supported on wasm
    }

    features = cargo_toml["features"]

    full_feature = set(features["full"])
    abi3_features = {
        feature
        for feature in features
        if feature.startswith("abi3") and not feature.startswith("abi3t")
    }
    abi3_version_features = abi3_features - {"abi3"}

    abi3t_features = {feature for feature in features if feature.startswith("abi3t")}
    abi3t_version_features = abi3t_features - {"abi3t"}

    unexpected_stable_abi_features = (
        abi3_version_features - EXPECTED_ABI3_FEATURES - EXPECTED_ABI3T_FEATURES
    )
    if unexpected_stable_abi_features:
        session.error(
            f"unexpected `abi3` or `abi3t` features found in Cargo.toml: {unexpected_stable_abi_features}"
        )

    missing_abi3_features = EXPECTED_ABI3_FEATURES - abi3_version_features
    if missing_abi3_features:
        session.error(f"missing `abi3` features in Cargo.toml: {missing_abi3_features}")

    missing_abi3t_features = EXPECTED_ABI3T_FEATURES - abi3t_version_features
    if missing_abi3t_features:
        session.error(
            f"missing `abi3t` features in Cargo.toml: {missing_abi3t_features}"
        )

    expected_full_feature = (
        features.keys() - EXCLUDED_FROM_FULL - abi3_features - abi3t_features
    )

    uncovered_features = expected_full_feature - full_feature
    if uncovered_features:
        session.error(
            f"some features missing from `full` meta feature: {uncovered_features}"
        )

    experimental_features = {
        feature for feature in features if feature.startswith("experimental-")
    }
    full_without_experimental = full_feature - experimental_features

    if len(experimental_features) >= 2:
        # justification: we always assume that feature within these groups are
        # mutually exclusive to simplify CI
        features_to_group = [
            full_without_experimental,
            experimental_features,
        ]
    elif len(experimental_features) == 1:
        # no need to make an experimental features group
        features_to_group = [full_without_experimental]
    else:
        session.error("no experimental features exist; please simplify the noxfile")

    features_to_skip = [
        *(EXCLUDED_FROM_FULL),
        *abi3_version_features,
        *abi3t_version_features,
    ]
    if _is_no_std():
        features_to_skip.extend(_REQUIRED_FOR_NO_STD)

    # deny warnings
    env = os.environ.copy()
    rust_flags = env.get("RUSTFLAGS", "")
    env["RUSTFLAGS"] = f"{rust_flags} -Dwarnings"

    subcommand = "hack"
    if "minimal-versions" in session.posargs:
        subcommand = "minimal-versions"

    comma_join = ",".join
    for abi_name in ["abi3", "abi3t"]:
        args = [
            session,
            subcommand,
            "--feature-powerset",
            '--optional-deps=""',
            f'--skip="{comma_join(features_to_skip + [abi_name])}"',
            *(f"--group-features={comma_join(group)}" for group in features_to_group),
            "check",
            "--all-targets",
        ]
        if not _is_no_std():
            args.append(f"--features={comma_join(_REQUIRED_FOR_NO_STD)}")
        _run_cargo(*args, env=env)


@nox.session(name="update-ui-tests", venv_backend="none")
def update_ui_tests(session: nox.Session):
    env = os.environ.copy()
    env["UI_TEST"] = "bless"
    command = ["test", "--test", "test_compile_error", "--no-default-features"]
    _run_cargo(session, *command, "--features=macros", env=env)
    _run_cargo(session, *command, "--features=full", env=env)
    _run_cargo(session, *command, "--features=abi3,full", env=env)

    env["PYO3_WIP_NO_STD"] = "1"
    _run_cargo(
        session,
        *command,
        f"--features=macros,{','.join(_REQUIRED_FOR_NO_STD)}",
        env=env,
    )


# We set the Python version here because PyO3 stub generation is version-sensitive
# This version number should be kept in sync with the one of the pytests mypy, pyrefly and ty jobs
@nox.session(name="test-introspection", python="3.15")
def test_introspection(session: nox.Session):
    with tempfile.TemporaryDirectory() as stub_dir:
        uv_sync(
            session, groups=["test"], packages=["pyo3-pytests"], no_install_project=True
        )
        session.install("maturin")
        session.install("ruff")
        options = []
        target = os.environ.get("CARGO_BUILD_TARGET")
        if target is not None:
            options += ("--target", target)
        profile = os.environ.get("CARGO_BUILD_PROFILE")
        if profile == "release":
            options.append("--release")
        _run(
            session,
            "maturin",
            "develop",
            "-m",
            "./pytests/Cargo.toml",
            "--features",
            "experimental-async,experimental-inspect",
            *options,
        )
        lib_file = session.run(
            "python",
            "-c",
            "import pyo3_pytests; print(pyo3_pytests.pyo3_pytests.__file__)",
            silent=True,
        ).strip()
        for variant_lib_file in _introspection_library_variants(
            session, Path(lib_file), Path(stub_dir)
        ):
            _check_introspection_stubs(
                session, variant_lib_file, Path(stub_dir) / variant_lib_file.stem
            )
        # The stubs only match a module built with the features used above, so this test
        # is skipped by the regular `pytests` session and runs here instead.
        _run(session, "pytest", "pytests/tests/test_stubs.py")


@nox.session(name="test-introspection-wasm")
def test_introspection_wasm(session: nox.Session):
    """Checks the introspection of the pytests module built for Pyodide (requires emcc)"""
    if shutil.which("emcc") is None:
        session.error("emcc not found, please install and activate emsdk")
    session.install("ruff")
    target = "wasm32-unknown-emscripten"
    release = os.environ.get("CARGO_BUILD_PROFILE") == "release"
    _run(session, "rustup", "target", "add", target, external=True)
    python_version = session.run(
        "python",
        "-c",
        "import sys; print('{}.{}'.format(*sys.version_info))",
        silent=True,
    ).strip()
    _run_cargo(
        session,
        "build",
        "-p",
        "pyo3-pytests",
        "--features",
        "experimental-async,experimental-inspect",
        "--target",
        target,
        *(("--release",) if release else ()),
        env={
            "PYO3_CROSS_PYTHON_VERSION": python_version,
            "PYO3_BUILD_EXTENSION_MODULE": "1",
        },
    )
    target_dir = json.loads(
        _get_output("cargo", "metadata", "--format-version=1", "--no-deps")
    )["target_directory"]
    lib_file = (
        Path(target_dir)
        / target
        / ("release" if release else "debug")
        / "pyo3_pytests.wasm"
    )
    with tempfile.TemporaryDirectory() as stub_dir:
        _check_introspection_stubs(session, lib_file, Path(stub_dir))


def _check_introspection_stubs(
    session: nox.Session, lib_file: Path, stub_dir: Path
) -> None:
    _run_cargo(
        session,
        "run",
        "-p",
        "pyo3-introspection",
        "--",
        str(lib_file),
        "pyo3_pytests",
        str(stub_dir),
    )
    _run(session, "ruff", "format", str(stub_dir))
    _ensure_directory_equals(stub_dir, Path("pytests/stubs"))


def _introspection_library_variants(
    session: nox.Session, lib_file: Path, work_dir: Path
) -> list[Path]:
    """Returns the built library and copies of it post-processed like release wheels can be."""
    variants = [lib_file]

    def variant(name: str, *command: str) -> None:
        output = work_dir / f"{name}{lib_file.suffix}"
        shutil.copy(lib_file, output)
        session.run(*command, str(output), external=True)
        variants.append(output)

    if sys.platform == "linux":
        # Removes .symtab: the introspection symbols are only left in .dynsym
        variant("stripped", "strip", "--strip-all")
    elif sys.platform == "darwin":
        variant("stripped", "strip", "-x")
        # Universal2 wheels contain a fat Mach-O binary
        fat_file = work_dir / f"fat{lib_file.suffix}"
        session.run(
            "lipo", "-create", str(lib_file), "-output", str(fat_file), external=True
        )
        variants.append(fat_file)
    return variants


def _ensure_directory_equals(expected_dir: Path, actual_dir: Path):
    # Assert all expected files are in actual and are equals
    for expected_file_path in expected_dir.rglob("*"):
        file_path = expected_file_path.relative_to(expected_dir)
        actual_file_path = actual_dir / file_path
        assert actual_file_path.exists(), f"File {file_path} does not exist"
        expected_file_content = expected_file_path.read_text()
        actual_file_content = actual_file_path.read_text()
        diff = "\n".join(
            unified_diff(
                expected_file_content.split("\n"),
                actual_file_content.split("\n"),
                fromfile="expected",
                tofile="actual",
            )
        )
        assert not diff, f"Content is different in {file_path}:\n{diff}"
    # Assert all actual files are expected
    for actual_file_path in actual_dir.rglob("*"):
        file_path = actual_file_path.relative_to(actual_dir)
        expected_file_path = expected_dir / file_path
        assert expected_file_path.exists(), (
            f"File {file_path} exist even if not expected"
        )


@lru_cache
def _get_rust_info() -> tuple[str, ...]:
    output = _get_output("rustc", "-vV")

    return tuple(output.splitlines())


def get_rust_version() -> tuple[int, int, int, list[str]]:
    for line in _get_rust_info():
        if line.startswith(_RELEASE_LINE_START):
            version = line[len(_RELEASE_LINE_START) :].strip()
            # e.g. 1.67.0-beta.2
            (version_number, *extra) = version.split("-", maxsplit=1)
            return (*map(int, version_number.split(".")), extra)


def is_rust_nightly() -> bool:
    for line in _get_rust_info():
        if line.startswith(_RELEASE_LINE_START):
            return line.strip().endswith("-nightly")
    return False


def _get_rust_default_target() -> str:
    for line in _get_rust_info():
        if line.startswith(_HOST_LINE_START):
            return line[len(_HOST_LINE_START) :].strip()


@lru_cache
def _get_feature_sets(
    *,
    version: tuple[int, int] | None = None,
    free_threaded: bool = FREE_THREADED_BUILD,
) -> tuple[str | None, ...]:
    """Returns feature sets to use for Rust jobs"""
    if version is None:
        version = sys.version_info[:2]

    cargo_target = os.getenv("CARGO_BUILD_TARGET", "")

    required = ",".join(_REQUIRED_FOR_NO_STD) if _is_no_std() else ""

    features = "full"

    if "wasm32-wasip1" not in cargo_target:
        # multiple-pymethods not supported on wasm
        features += ",multiple-pymethods"

    if is_rust_nightly():
        features += ",nightly"

    if free_threaded:
        if version >= (3, 15):
            return (
                required,
                f"abi3t,{required}",
                f"{features},{required}",
                f"abi3t,{features},{required}",
            )
        else:
            return (required, f"{features},{required}")

    # do fewer abi3t builds?
    if version >= (3, 15):
        return (
            required,
            f"abi3,{required}",
            f"abi3t,{required}",
            f"{features},{required}",
            f"abi3,{features},{required}",
            f"abi3t,{features},{required}",
        )
    return (
        required,
        f"abi3,{required}",
        f"{features},{required}",
        f"abi3,{features},{required}",
    )


_RELEASE_LINE_START = "release: "
_HOST_LINE_START = "host: "


def _get_coverage_env(*flags: str) -> dict[str, str]:
    llvm_cov_execution_env = os.environ.copy()
    # prevent llvm-cov from hanging asking to install llvm-tools-preview
    # (allow user to override this, if they wish, e.g. in CI)
    llvm_cov_execution_env.setdefault("CARGO_LLVM_COV_SETUP", "no")
    output = _get_output(
        "cargo", "llvm-cov", "show-env", *flags, env=llvm_cov_execution_env
    )

    env = {}
    for line in output.strip().splitlines():
        (key, value) = line.split("=", maxsplit=1)
        # Strip single or double quotes from the variable value
        # - quote used by llvm-cov differs between Windows and Linux
        if value and value[0] in ("'", '"'):
            value = value[1:-1]
        env[key] = value

    # Ensure that examples/ and pytests/ all build to the correct target directory to collect
    # coverage artifacts.
    env["CARGO_TARGET_DIR"] = env["CARGO_LLVM_COV_TARGET_DIR"]

    return env


def _run(session: nox.Session, *args: str, **kwargs: Any) -> None:
    """Wrapper for _run(session, which creates nice groups on GitHub Actions."""
    is_github_actions = _is_github_actions()
    failed = False
    if is_github_actions:
        # Insert ::group:: at the start of nox's command line output
        print("::group::", end="", flush=True, file=sys.stderr)
    try:
        session.run(*args, **kwargs)
    except nox.command.CommandFailed:
        failed = True
        raise
    finally:
        if is_github_actions:
            print("::endgroup::", file=sys.stderr)
            # Defer the error message until after the group to make them easier
            # to find in the log
            if failed:
                command = " ".join(args)
                print(f"::error::`{command}` failed", file=sys.stderr)


def _run_cargo(
    session: nox.Session,
    *args: str,
    expect_error: bool = False,
    toolchain: str | None = None,
    locked: bool = True,
    **kwargs: Any,
) -> None:
    if expect_error:
        if "success_codes" in kwargs:
            raise ValueError("expect_error overrides success_codes")
        kwargs["success_codes"] = [101]

    toolchain_arg = (f"+{toolchain}",) if toolchain else ()
    locked_arg = ("--locked",) if locked else ()

    _run(session, "cargo", *toolchain_arg, *locked_arg, *args, **kwargs, external=True)


def _run_cargo_test(
    session: nox.Session,
    *,
    package: str | None = None,
    features: str | None = None,
    env: dict[str, str] | None = None,
    extra_flags: list[str] | None = None,
) -> None:
    command = []
    if "careful" in session.posargs:
        # do explicit setup so failures in setup can be seen
        _run_cargo(session, "careful", "setup")
        command.append("careful")

    command.extend(("test", "--no-fail-fast"))

    if "release" in session.posargs:
        command.append("--release")
    if package:
        command.append(f"--package={package}")
    if features:
        command.append(f"--features={features}")
    if extra_flags:
        command.extend(extra_flags)

    test_env = dict(env or {})
    if features and "abi3t" in features and sys.platform == "win32":
        # On the GIL-enabled CPython MSI installation, python3t.dll (the abi3t forwarder) lives
        # in <base_prefix>\abi3t-compat\, not next to python.exe. The interpreter
        # finds it there when importing a .pyd, but our test binaries link it
        # directly and the loader only searches PATH.
        abi3t_compat = Path(sys.base_prefix) / "abi3t-compat"
        if abi3t_compat.is_dir():
            path = test_env.get("PATH", os.environ.get("PATH", ""))
            test_env["PATH"] = os.pathsep.join((str(abi3t_compat), path))

    _run_cargo(session, *command, env=test_env)


class Job(Protocol):
    def __call__(
        self,
        *,
        env: dict[str, str],
        implementation: Implementation,
        version: tuple[int, int],
        free_threaded: bool,
    ) -> None: ...


def _for_all_version_configs(session: nox.Session, job: Job) -> None:
    env = os.environ.copy()
    with _config_file() as config_file:
        env["PYO3_CONFIG_FILE"] = config_file.name

        def _job_with_config(implementation, version):
            session.log(f"{implementation} {version}")
            config_file.set(implementation, version)
            major_minor = tuple[int, int](map(int, version.strip("t").split(".")))
            free_threaded = version.endswith("t")
            job(
                env=env,
                implementation=implementation,
                version=major_minor,
                free_threaded=free_threaded,
            )

        for version in PY_VERSIONS:
            _job_with_config("CPython", version)

        for version in PYPY_VERSIONS:
            _job_with_config("PyPy", version)

        for version in GRAALPY_VERSIONS:
            _job_with_config("GraalVM", version)


class _ConfigFile:
    def __init__(self, config_file) -> None:
        self._config_file = config_file

    def set(
        self, implementation: str, version: str, build_flags: Iterable[str] = ()
    ) -> None:
        """Set the contents of this config file to the given implementation and version."""
        if version.endswith("t"):
            # Free threaded versions pass the support in config file through a flag
            version = version[:-1]
            build_flags = (*build_flags, "Py_GIL_DISABLED")

        self._config_file.seek(0)
        self._config_file.truncate(0)
        self._config_file.write(
            f"""\
implementation={implementation}
version={version}
build_flags={",".join(build_flags)}
suppress_build_script_link_lines=true
"""
        )
        self._config_file.flush()

    @property
    def name(self) -> str:
        return self._config_file.name


@contextmanager
def _config_file() -> Iterator[_ConfigFile]:
    """Creates a temporary config file which can be repeatedly set to different values."""
    with tempfile.NamedTemporaryFile("r+") as config:
        yield _ConfigFile(config)


def _is_github_actions() -> bool:
    return "GITHUB_ACTIONS" in os.environ


_BENCHES = "--manifest-path=pyo3-benches/Cargo.toml"
_FFI_CHECK = "--manifest-path=pyo3-ffi-check/Cargo.toml"
