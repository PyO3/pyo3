import sys
import sysconfig

import pytest

FREE_THREADED_BUILD = bool(sysconfig.get_config_var("Py_GIL_DISABLED"))

gil_enabled_at_start = True
if FREE_THREADED_BUILD:
    gil_enabled_at_start = sys._is_gil_enabled()


class _AbiTestIds:
    def __init__(self, abi):
        self.abi = abi

    @pytest.hookimpl(trylast=True)
    def pytest_generate_tests(self, metafunc):
        metafunc.parametrize((), [pytest.param(id=self.abi)])


def pytest_configure(config):
    if not config.getoption("--codspeed", default=False):
        return

    from pyo3_pytests import STABLE_ABI

    if STABLE_ABI is not None:
        # Register globally to include the example tests outside pytests/.
        config.pluginmanager.register(_AbiTestIds(STABLE_ABI))


def pytest_terminal_summary(terminalreporter, exitstatus, config):
    if FREE_THREADED_BUILD and not gil_enabled_at_start and sys._is_gil_enabled():
        tr = terminalreporter
        tr.ensure_newline()
        tr.section("GIL re-enabled", sep="=", red=True, bold=True)
        tr.line("The GIL was re-enabled at runtime during the tests.")
        tr.line("")
        tr.line("Please ensure all new modules declare support for running")
        tr.line("without the GIL. Any new tests that intentionally imports ")
        tr.line("code that re-enables the GIL should do so in a subprocess.")
        pytest.exit("GIL re-enabled during tests", returncode=1)
