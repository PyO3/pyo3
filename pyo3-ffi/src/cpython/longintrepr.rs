//! The parts of `cpython/longintrepr.h` which hold for the 30 bit digits that are the default on
//! 64 bit platforms, in the order of that header on Python 3.15.

use crate::PyLongObject;
use crate::object::PyObject;
use crate::pyport::Py_ssize_t;
use core::ffi::c_int;

type digit = u32;
// skipped sdigit
// skipped twodigits
// skipped stwodigits
// skipped PyLong_SHIFT
// skipped _PyLong_DECIMAL_SHIFT
// skipped _PyLong_DECIMAL_BASE
// skipped PyLong_BASE
// skipped PyLong_MASK

#[repr(C)]
struct _PyLongValue {
    lv_tag: usize,
    ob_digit: [digit; 1],
}

/// `PyLongObject` is opaque in the rest of the bindings, this is what it points to.
#[repr(C)]
struct _longobject {
    ob_base: PyObject,
    long_value: _PyLongValue,
}

// skipped _PyLong_New
// skipped _PyLong_Copy
// skipped _PyLong_FromDigits

const _PyLong_SIGN_MASK: usize = 3;
const _PyLong_NON_SIZE_BITS: usize = 3;

/// Whether `op` is an int which is held in a single digit, and so can be read with
/// [`PyUnstable_Long_CompactValue`].
///
/// `op` has to be a `PyLongObject`, no type check is performed.
#[inline]
pub unsafe fn PyUnstable_Long_IsCompact(op: *const PyLongObject) -> c_int {
    let lv_tag = (*op.cast::<_longobject>()).long_value.lv_tag;
    (lv_tag < (2 << _PyLong_NON_SIZE_BITS)).into()
}

/// The value of an int for which [`PyUnstable_Long_IsCompact`] is true.
#[inline]
pub unsafe fn PyUnstable_Long_CompactValue(op: *const PyLongObject) -> Py_ssize_t {
    debug_assert!(PyUnstable_Long_IsCompact(op) != 0);
    let long_value = &raw const (*op.cast::<_longobject>()).long_value;
    let sign = 1 - ((*long_value).lv_tag & _PyLong_SIGN_MASK) as Py_ssize_t;
    sign * (*long_value).ob_digit[0] as Py_ssize_t
}
