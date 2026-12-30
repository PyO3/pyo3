use pyo3_ffi::*;

mod id;
mod module;
#[cfg(not(all(Py_LIMITED_API, Py_GIL_DISABLED)))]
use crate::module::MODULE_DEF;
#[cfg(Py_3_15)]
use crate::module::SEQUENTIAL_SLOTS;

/// `PyImport_AppendInittab` still takes a `PyInit` function on Python 3.15.
///
/// # Safety
/// Must be called by Python during module initialization.
#[cfg(not(all(Py_LIMITED_API, Py_GIL_DISABLED)))]
#[allow(non_snake_case, reason = "must be named `PyInit_<your_module>`")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PyInit_sequential() -> *mut PyObject {
    unsafe { PyModuleDef_Init(&raw mut MODULE_DEF) }
}

/// # Safety
/// The returned slots are for Python's module loader and must not be modified.
#[cfg(Py_3_15)]
#[allow(non_snake_case, reason = "must be named `PyModExport_<your_module>`")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PyModExport_sequential() -> *mut PySlot {
    (&raw mut SEQUENTIAL_SLOTS).cast()
}
