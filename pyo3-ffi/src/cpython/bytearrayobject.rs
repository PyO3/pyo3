#[cfg(not(any(PyPy, GraalPy)))]
use crate::PyByteArray_Check;
#[cfg(all(Py_GIL_DISABLED, not(any(PyPy, GraalPy))))]
use crate::cpython::pyatomic::_Py_atomic_load_ssize_relaxed;
use crate::object::*;
use crate::pyport::Py_ssize_t;
use core::ffi::c_char;

#[cfg(not(any(PyPy, GraalPy, Py_LIMITED_API)))]
#[repr(C)]
pub struct PyByteArrayObject {
    pub ob_base: PyVarObject,
    pub ob_alloc: Py_ssize_t,
    pub ob_bytes: *mut c_char,
    pub ob_start: *mut c_char,
    pub ob_exports: Py_ssize_t,
    #[cfg(Py_3_15)]
    pub ob_bytes_object: *mut PyObject,
}

#[cfg(any(PyPy, GraalPy))]
opaque_struct!(pub PyByteArrayObject);

extern_libpython! {
    #[cfg(not(any(Py_3_15, PyPy, GraalPy)))]
    static mut _PyByteArray_empty_string: [c_char; 1];
}

#[inline]
#[cfg(not(any(PyPy, GraalPy)))]
pub(crate) unsafe fn _PyByteArray_CAST(op: *mut PyObject) -> *mut PyByteArrayObject {
    debug_assert_eq!(PyByteArray_Check(op), 1);
    op.cast()
}

#[inline]
pub unsafe fn PyByteArray_AS_STRING(op: *mut PyObject) -> *mut c_char {
    #[cfg(not(any(PyPy, GraalPy)))]
    {
        let byte_array = _PyByteArray_CAST(op);
        #[cfg(not(Py_3_15))]
        if Py_SIZE(byte_array.cast()) == 0 {
            return (&raw mut _PyByteArray_empty_string).cast();
        }
        (*byte_array).ob_start
    }
    #[cfg(any(PyPy, GraalPy))]
    return crate::PyByteArray_AsString(op);
}

#[inline]
pub unsafe fn PyByteArray_GET_SIZE(op: *mut PyObject) -> Py_ssize_t {
    #[cfg(not(any(PyPy, GraalPy)))]
    {
        let byte_array = _PyByteArray_CAST(op);
        #[cfg(Py_GIL_DISABLED)]
        {
            _Py_atomic_load_ssize_relaxed(
                &raw const (*_PyVarObject_CAST(byte_array.cast())).ob_size,
            )
        }
        #[cfg(not(Py_GIL_DISABLED))]
        {
            Py_SIZE(byte_array.cast())
        }
    }
    #[cfg(any(PyPy, GraalPy))]
    return crate::PyByteArray_Size(op);
}
