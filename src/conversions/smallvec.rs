#![cfg(feature = "smallvec")]

//!  Conversions to and from [smallvec](https://docs.rs/smallvec/).
//!
//! # Setup
//!
//! To use this feature, add this to your **`Cargo.toml`**:
//!
//! ```toml
//! [dependencies]
//! # change * to the latest versions
//! smallvec = "*"
#![doc = concat!("pyo3 = { version = \"", env!("CARGO_PKG_VERSION"),  "\", features = [\"smallvec\"] }")]
//! ```
//!
//! Note that you must use compatible versions of smallvec and PyO3.
//! The required smallvec version may vary based on the version of PyO3.
use crate::conversion::{FromPyObjectOwned, IntoPyObject};
use crate::exceptions::PyTypeError;
use crate::inspect::{PyStaticExpr, type_hint_identifier, type_hint_subscript};
#[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
use crate::sync::critical_section::with_critical_section;
use crate::types::any::PyAnyMethods;
#[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
use crate::types::{PyList, PyListMethods};
use crate::types::{PySequence, PyString, PyTuple, PyTupleMethods};
use crate::{
    Borrowed, Bound, FromPyObject, PyAny, PyErr, PyResult, PyTypeInfo, Python, err::CastError, ffi,
};
use smallvec::{Array, SmallVec};

impl<'py, A> IntoPyObject<'py> for SmallVec<A>
where
    A: Array,
    A::Item: IntoPyObject<'py>,
{
    type Target = PyAny;
    type Output = Bound<'py, Self::Target>;
    type Error = PyErr;

    const OUTPUT_TYPE: PyStaticExpr = A::Item::SEQUENCE_OUTPUT_TYPE;

    /// Turns [`SmallVec<u8>`] into [`PyBytes`], all other `T`s will be turned into a [`PyList`]
    ///
    /// [`PyBytes`]: crate::types::PyBytes
    /// [`PyList`]: crate::types::PyList
    #[inline]
    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        <A::Item>::owned_sequence_into_pyobject(self, py, crate::conversion::private::Token)
    }
}

impl<'a, 'py, A> IntoPyObject<'py> for &'a SmallVec<A>
where
    A: Array,
    &'a A::Item: IntoPyObject<'py>,
{
    type Target = PyAny;
    type Output = Bound<'py, Self::Target>;
    type Error = PyErr;

    const OUTPUT_TYPE: PyStaticExpr = <&[A::Item]>::OUTPUT_TYPE;

    #[inline]
    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        self.as_slice().into_pyobject(py)
    }
}

impl<'py, A> FromPyObject<'_, 'py> for SmallVec<A>
where
    A: Array,
    A::Item: FromPyObjectOwned<'py>,
{
    type Error = PyErr;

    const INPUT_TYPE: PyStaticExpr = type_hint_subscript!(
        type_hint_identifier!("_typeshed", "SupportsGetItem"),
        type_hint_identifier!("builtins", "int"),
        A::Item::INPUT_TYPE
    );

    fn extract(obj: Borrowed<'_, 'py, PyAny>) -> Result<Self, Self::Error> {
        extract_sequence(obj)
    }
}

fn extract_sequence<'py, A>(obj: Borrowed<'_, 'py, PyAny>) -> PyResult<SmallVec<A>>
where
    A: Array,
    A::Item: FromPyObjectOwned<'py>,
{
    #[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
    if obj.is_exact_instance_of::<PyList>() {
        // SAFETY: `is_exact_instance_of::<PyList>()` guarantees `obj` is an exact `list`.
        let list = unsafe { obj.cast_unchecked::<PyList>() };
        return with_critical_section(&list, || {
            let mut sv = SmallVec::with_capacity(list.len());
            let mut idx = 0;
            while idx < list.len() {
                // SAFETY: `idx < list.len()` and either the GIL or the list's critical section
                // is held. `get_item_unchecked` increments the item's refcount before `extract`
                // runs so re-entrant list mutation cannot invalidate it.
                let item = unsafe { list.get_item_unchecked(idx) };
                idx += 1;
                sv.push(item.extract::<A::Item>().map_err(Into::into)?);
            }
            Ok(sv)
        });
    }

    if obj.is_exact_instance_of::<PyTuple>() {
        // SAFETY: `is_exact_instance_of::<PyTuple>()` guarantees `obj` is an exact `tuple`.
        let tuple = unsafe { obj.cast_unchecked::<PyTuple>() };
        let mut sv = SmallVec::with_capacity(tuple.len());
        for item in tuple.iter_borrowed() {
            sv.push(item.extract::<A::Item>().map_err(Into::into)?);
        }
        return Ok(sv);
    }

    if obj.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err("Can't extract `str` to `SmallVec`"));
    }

    // Types that pass `PySequence_Check` usually implement enough of the sequence protocol
    // to support this function and if not, we will only fail extraction safely.
    // SAFETY: passing valid pointer to python API
    if unsafe { ffi::PySequence_Check(obj.as_ptr()) } == 0 {
        return Err(CastError::new(obj, PySequence::type_object(obj.py()).into_any()).into());
    }

    let mut sv = SmallVec::with_capacity(obj.len().unwrap_or(0));
    for item in obj.try_iter()? {
        sv.push(item?.extract::<A::Item>().map_err(Into::into)?);
    }
    Ok(sv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::prelude::*;
    use crate::types::{PyBytes, PyBytesMethods, PyDict, PyList};

    #[test]
    fn test_smallvec_from_py_object() {
        Python::attach(|py| {
            let l = PyList::new(py, [1, 2, 3, 4, 5]).unwrap();
            let sv: SmallVec<[u64; 8]> = l.extract().unwrap();
            assert_eq!(sv.as_slice(), [1, 2, 3, 4, 5]);
        });
    }

    #[test]
    fn test_smallvec_from_py_object_fails() {
        Python::attach(|py| {
            let dict = PyDict::new(py);
            let sv: PyResult<SmallVec<[u64; 8]>> = dict.extract();
            assert_eq!(
                sv.unwrap_err().to_string(),
                "TypeError: 'dict' object is not an instance of 'Sequence'"
            );
        });
    }

    #[test]
    fn test_smallvec_into_pyobject() {
        Python::attach(|py| {
            let sv: SmallVec<[u64; 8]> = [1, 2, 3, 4, 5].iter().cloned().collect();
            let hso = sv.into_pyobject(py).unwrap();
            let l = PyList::new(py, [1, 2, 3, 4, 5]).unwrap();
            assert!(l.eq(hso).unwrap());
        });
    }

    #[test]
    fn test_smallvec_intopyobject_impl() {
        Python::attach(|py| {
            let bytes: SmallVec<[u8; 8]> = [1, 2, 3, 4, 5].iter().cloned().collect();
            let obj = bytes.clone().into_pyobject(py).unwrap();
            assert!(obj.is_instance_of::<PyBytes>());
            let obj = obj.cast_into::<PyBytes>().unwrap();
            assert_eq!(obj.as_bytes(), &*bytes);

            let nums: SmallVec<[u16; 8]> = [1, 2, 3, 4, 5].iter().cloned().collect();
            let obj = nums.into_pyobject(py).unwrap();
            assert!(obj.is_instance_of::<PyList>());
        });
    }

    #[test]
    fn test_smallvec_extract_tuple_subclasses_and_mutation() {
        use crate::types::{PyDictMethods, PyTuple};

        Python::attach(|py| {
            let tuple = PyTuple::new(py, [1u64, 2, 3, 4]).unwrap();
            let sv: SmallVec<[u64; 8]> = tuple.extract().unwrap();
            assert_eq!(sv.as_slice(), [1, 2, 3, 4]);

            let locals = PyDict::new(py);
            py.run(
                c"
class SubList(list):
    def __iter__(self):
        return iter([10, 20])

class SubTuple(tuple):
    def __iter__(self):
        return iter([30, 40])

class ClearingInt:
    def __init__(self, target):
        self.target = target
    def __index__(self):
        self.target.clear()
        return 1

class AppendingInt:
    def __init__(self, target):
        self.target = target
        self.appended = False
    def __index__(self):
        if not self.appended:
            self.appended = True
            self.target.append(99)
        return 7

sub_list = SubList([1, 2])
sub_tuple = SubTuple((3, 4))
clear_list = []
clear_list.extend([ClearingInt(clear_list), 2, 3])
append_list = []
append_list.append(AppendingInt(append_list))
",
                None,
                Some(&locals),
            )
            .unwrap();

            assert_eq!(
                locals
                    .get_item("sub_list")
                    .unwrap()
                    .unwrap()
                    .extract::<SmallVec<[i64; 4]>>()
                    .unwrap()
                    .as_slice(),
                [10, 20]
            );
            assert_eq!(
                locals
                    .get_item("sub_tuple")
                    .unwrap()
                    .unwrap()
                    .extract::<SmallVec<[i64; 4]>>()
                    .unwrap()
                    .as_slice(),
                [30, 40]
            );
            assert_eq!(
                locals
                    .get_item("clear_list")
                    .unwrap()
                    .unwrap()
                    .extract::<SmallVec<[i64; 4]>>()
                    .unwrap()
                    .as_slice(),
                [1]
            );
            assert_eq!(
                locals
                    .get_item("append_list")
                    .unwrap()
                    .unwrap()
                    .extract::<SmallVec<[i64; 4]>>()
                    .unwrap()
                    .as_slice(),
                [7, 99]
            );
            assert!(
                py.eval(c"'abc'", None, None)
                    .unwrap()
                    .extract::<SmallVec<[char; 4]>>()
                    .is_err()
            );
        });
    }

    #[test]
    fn test_smallvec_extract_tuple_borrows_elements_without_refcnt_bump() {
        use crate::types::PyTuple;

        struct InspectRefcnt(isize);

        impl<'py> FromPyObject<'_, 'py> for InspectRefcnt {
            type Error = PyErr;

            fn extract(obj: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
                Ok(Self(obj._get_refcnt()))
            }
        }

        Python::attach(|py| {
            let elem = py.eval(c"object()", None, None).unwrap();
            let tuple = PyTuple::new(py, [&elem]).unwrap();
            let before = elem._get_refcnt();

            let extracted: SmallVec<[InspectRefcnt; 2]> = tuple.extract().unwrap();
            assert_eq!(extracted.len(), 1);
            assert_eq!(
                extracted[0].0, before,
                "tuple SmallVec extraction should borrow elements without incrementing refcounts"
            );
        });
    }

    #[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
    #[test]
    fn test_smallvec_extract_list_skips_list_iterator_allocation() {
        use crate::types::PyListMethods;

        struct InspectRefcnt(isize);

        impl<'py> FromPyObject<'_, 'py> for InspectRefcnt {
            type Error = PyErr;

            fn extract(obj: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
                Ok(Self(obj._get_refcnt()))
            }
        }

        Python::attach(|py| {
            let list = PyList::empty(py);
            list.append(&list).unwrap();
            let before = list._get_refcnt();

            let extracted: SmallVec<[InspectRefcnt; 2]> = list.extract().unwrap();
            list.del_item(0).unwrap();

            assert_eq!(extracted.len(), 1);
            assert_eq!(
                extracted[0].0,
                before + 1,
                "list SmallVec extraction should own only the element reference, not an extra list_iterator reference"
            );
        });
    }
}
