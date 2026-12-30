use crate::object::*;
use core::ffi::c_int;

extern_libpython! {
    pub fn PyTraceBack_Here(arg1: *mut crate::PyFrameObject) -> c_int;
    pub fn PyTraceBack_Print(arg1: *mut PyObject, arg2: *mut PyObject) -> c_int;

    #[cfg(not(RustPython))]
    pub static mut PyTraceBack_Type: PyTypeObject;

    #[cfg(RustPython)]
    pub fn PyTraceBack_Check(op: *mut PyObject) -> c_int;
}

#[inline]
#[cfg(not(RustPython))]
pub unsafe fn PyTraceBack_Check(op: *mut PyObject) -> c_int {
    Py_IS_TYPE(op, &raw mut PyTraceBack_Type)
}
