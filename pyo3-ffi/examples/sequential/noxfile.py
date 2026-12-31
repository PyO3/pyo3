import sys

import nox


@nox.session
def python(session):
    if sys.version_info < (3, 12):
        session.skip("Python 3.12+ is required")
    session.env["MATURIN_PEP517_ARGS"] = "--profile=dev"
    session.run_install(
        "uv",
        "sync",
        "--no-default-groups",
        "--extra=dev",
        external=True,
        env={
            "UV_PROJECT_ENVIRONMENT": session.virtualenv.location,
            "UV_PYTHON": session.virtualenv.location,
        },
    )
    session.run("pytest")
