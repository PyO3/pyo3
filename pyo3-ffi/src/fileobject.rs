use crate::object::PyObject;
use core::ffi::{c_char, c_int};

pub const PY_STDIOTEXTMODE: &str = "b";

extern_libpython! {
    #[cfg_attr(all(PyPy, not(Py_3_12)), link_name = "PyPyFile_FromFd")]
    pub fn PyFile_FromFd(
        arg1: c_int,
        arg2: *const c_char,
        arg3: *const c_char,
        arg4: c_int,
        arg5: *const c_char,
        arg6: *const c_char,
        arg7: *const c_char,
        arg8: c_int,
    ) -> *mut PyObject;
    #[cfg_attr(all(PyPy, not(Py_3_12)), link_name = "PyPyFile_GetLine")]
    pub fn PyFile_GetLine(arg1: *mut PyObject, arg2: c_int) -> *mut PyObject;
    #[cfg_attr(all(PyPy, not(Py_3_12)), link_name = "PyPyFile_WriteObject")]
    pub fn PyFile_WriteObject(arg1: *mut PyObject, arg2: *mut PyObject, arg3: c_int) -> c_int;
    #[cfg_attr(all(PyPy, not(Py_3_12)), link_name = "PyPyFile_WriteString")]
    pub fn PyFile_WriteString(arg1: *const c_char, arg2: *mut PyObject) -> c_int;
    #[cfg_attr(all(PyPy, not(Py_3_12)), link_name = "PyPyObject_AsFileDescriptor")]
    pub fn PyObject_AsFileDescriptor(arg1: *mut PyObject) -> c_int;
}

extern_libpython! {
    #[cfg(not(Py_3_16))]
    #[deprecated(note = "Python 3.12")]
    pub static mut Py_FileSystemDefaultEncoding: *const c_char;
    #[cfg(all(not(Py_3_16), not(GraalPy)))]
    #[deprecated(note = "Python 3.12")]
    pub static mut Py_FileSystemDefaultEncodeErrors: *const c_char;
    #[cfg(all(not(Py_3_16), not(GraalPy)))]
    #[deprecated(note = "Python 3.12")]
    pub static mut Py_HasFileSystemDefaultEncoding: c_int;
    // skipped 3.12-deprecated Py_UTF8Mode
}

// skipped _PyIsSelectable_fd
