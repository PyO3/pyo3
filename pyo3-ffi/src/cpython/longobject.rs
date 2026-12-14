#[cfg(not(Py_3_13))]
use crate::longobject::*;
use crate::object::*;

use core::ffi::c_int;

#[cfg(not(Py_3_13))]
use core::ffi::c_uchar;

#[cfg(not(Py_3_13))]
use libc::size_t;

// skipped _PyLong_CAST

extern_libpython! {
    #[cfg(Py_3_13)]
    pub fn PyLong_FromUnicodeObject(u: *mut PyObject, base: c_int) -> *mut PyObject;


    #[cfg(Py_3_14)]
    pub fn PyLong_IsPositive(obj: *mut PyObject) -> c_int;
    #[cfg(Py_3_14)]
    pub fn PyLong_IsNegative(obj: *mut PyObject) -> c_int;
    #[cfg(Py_3_14)]
    pub fn PyLong_IsZero(obj: *mut PyObject) -> c_int;

    // skipped PyLong_GetSign
    // skipped _PyLong_Sign
    // skipped non-limited _PyLong_NumBits

    #[cfg(not(Py_3_13))]
    #[cfg_attr(PyPy, link_name = "_PyPyLong_FromByteArray")]
    #[doc(hidden)] // used in PyO3's older bytes conversions, but not otherwise public API
    pub fn _PyLong_FromByteArray(
        bytes: *const c_uchar,
        n: size_t,
        little_endian: c_int,
        is_signed: c_int,
    ) -> *mut PyObject;

    #[cfg(not(Py_3_13))]
    #[doc(hidden)] // used in PyO3's older bytes conversions, but not otherwise public API
    #[cfg_attr(PyPy, link_name = "_PyPyLong_AsByteArrayO")]
    pub fn _PyLong_AsByteArray(
        v: *mut PyLongObject,
        bytes: *mut c_uchar,
        n: size_t,
        little_endian: c_int,
        is_signed: c_int,
    ) -> c_int;

    // skipped _PyLong_GCD
}

/// The layout of `PyLongObject` since Python 3.12, with the 30 bit digits which are the default
/// on 64 bit platforms.
#[cfg(all(
    Py_3_12,
    target_pointer_width = "64",
    not(any(PyPy, GraalPy, RustPython))
))]
#[repr(C)]
struct PyLongObjectLayout {
    ob_base: PyObject,
    lv_tag: usize,
    ob_digit: [u32; 1],
}

#[cfg(all(
    Py_3_12,
    target_pointer_width = "64",
    not(any(PyPy, GraalPy, RustPython))
))]
const _PyLong_SIGN_MASK: usize = 3;
#[cfg(all(
    Py_3_12,
    target_pointer_width = "64",
    not(any(PyPy, GraalPy, RustPython))
))]
const _PyLong_NON_SIZE_BITS: usize = 3;

/// Whether `op` is an int which is held in a single digit, and so can be read with
/// [`PyUnstable_Long_CompactValue`].
///
/// `op` has to be a `PyLongObject`, no type check is performed.
#[cfg(all(
    Py_3_12,
    target_pointer_width = "64",
    not(any(PyPy, GraalPy, RustPython))
))]
#[inline]
pub unsafe fn PyUnstable_Long_IsCompact(op: *const crate::PyLongObject) -> c_int {
    let lv_tag = (*op.cast::<PyLongObjectLayout>()).lv_tag;
    (lv_tag < (2 << _PyLong_NON_SIZE_BITS)).into()
}

/// The value of an int for which [`PyUnstable_Long_IsCompact`] is true.
#[cfg(all(
    Py_3_12,
    target_pointer_width = "64",
    not(any(PyPy, GraalPy, RustPython))
))]
#[inline]
pub unsafe fn PyUnstable_Long_CompactValue(op: *const crate::PyLongObject) -> crate::Py_ssize_t {
    debug_assert!(PyUnstable_Long_IsCompact(op) != 0);
    let layout = op.cast::<PyLongObjectLayout>();
    let sign = 1 - ((*layout).lv_tag & _PyLong_SIGN_MASK) as crate::Py_ssize_t;
    sign * (*layout).ob_digit[0] as crate::Py_ssize_t
}
