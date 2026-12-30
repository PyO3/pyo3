use crate::object::*;
use core::ffi::{c_double, c_int};

#[cfg(not(RustPython))]
extern_libpython! {
    pub static mut PyComplex_Type: PyTypeObject;
}

#[inline]
#[cfg(not(RustPython))]
pub unsafe fn PyComplex_Check(op: *mut PyObject) -> c_int {
    PyObject_TypeCheck(op, &raw mut PyComplex_Type)
}

#[inline]
#[cfg(not(RustPython))]
pub unsafe fn PyComplex_CheckExact(op: *mut PyObject) -> c_int {
    Py_IS_TYPE(op, &raw mut PyComplex_Type)
}

extern_libpython! {
    #[cfg(RustPython)]
    pub fn PyComplex_Check(op: *mut PyObject) -> c_int;
    #[cfg(RustPython)]
    pub fn PyComplex_CheckExact(op: *mut PyObject) -> c_int;

    // skipped non-limited PyComplex_FromCComplex
    pub fn PyComplex_FromDoubles(real: c_double, imag: c_double) -> *mut PyObject;

    pub fn PyComplex_RealAsDouble(op: *mut PyObject) -> c_double;
    pub fn PyComplex_ImagAsDouble(op: *mut PyObject) -> c_double;
}
