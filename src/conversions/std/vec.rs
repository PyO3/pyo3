use crate::inspect::{PyStaticExpr, type_hint_identifier, type_hint_subscript};
use crate::platform::prelude::*;
#[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
use crate::sync::critical_section::with_critical_section;
#[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
use crate::types::{PyList, PyListMethods};
use crate::{
    Borrowed, CastError, PyResult, PyTypeInfo,
    conversion::{FromPyObject, FromPyObjectOwned, FromPyObjectSequence, IntoPyObject},
    exceptions::PyTypeError,
    ffi,
    types::{PyAnyMethods, PySequence, PyString, PyTuple, PyTupleMethods},
};
use crate::{Bound, PyAny, PyErr, Python};

impl<'py, T> IntoPyObject<'py> for Vec<T>
where
    T: IntoPyObject<'py>,
{
    type Target = PyAny;
    type Output = Bound<'py, Self::Target>;
    type Error = PyErr;

    const OUTPUT_TYPE: PyStaticExpr = T::SEQUENCE_OUTPUT_TYPE;

    /// Turns [`Vec<u8>`] into [`PyBytes`], all other `T`s will be turned into a [`PyList`]
    ///
    /// [`PyBytes`]: crate::types::PyBytes
    /// [`PyList`]: crate::types::PyList
    #[inline]
    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        T::owned_sequence_into_pyobject(self, py, crate::conversion::private::Token)
    }
}

impl<'a, 'py, T> IntoPyObject<'py> for &'a Vec<T>
where
    &'a T: IntoPyObject<'py>,
{
    type Target = PyAny;
    type Output = Bound<'py, Self::Target>;
    type Error = PyErr;

    const OUTPUT_TYPE: PyStaticExpr = <&[T]>::OUTPUT_TYPE;

    #[inline]
    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        // NB: we could actually not cast to `PyAny`, which would be nice for
        // `&Vec<u8>`, but that'd be inconsistent with the `IntoPyObject` impl
        // above which always returns a `PyAny` for `Vec<T>`.
        self.as_slice().into_pyobject(py).map(Bound::into_any)
    }
}

impl<'py, T> FromPyObject<'_, 'py> for Vec<T>
where
    T: FromPyObjectOwned<'py>,
{
    type Error = PyErr;

    // `SupportsGetItem` is the closest static approximation of `PySequence_Check`, and unlike
    // `collections.abc.Sequence` it also accepts e.g. NumPy arrays. Type checkers therefore also
    // accept `dict` and `str`, which extraction rejects at runtime.
    const INPUT_TYPE: PyStaticExpr = type_hint_subscript!(
        type_hint_identifier!("_typeshed", "SupportsGetItem"),
        type_hint_identifier!("builtins", "int"),
        T::INPUT_TYPE
    );

    fn extract(obj: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
        if let Some(extractor) = T::sequence_extractor(obj, crate::conversion::private::Token) {
            return Ok(extractor.to_vec());
        }

        extract_sequence(obj)
    }
}

fn extract_sequence<'py, T>(obj: Borrowed<'_, 'py, PyAny>) -> PyResult<Vec<T>>
where
    T: FromPyObjectOwned<'py>,
{
    #[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
    if obj.is_exact_instance_of::<PyList>() {
        // SAFETY: `is_exact_instance_of::<PyList>()` guarantees `obj` is an exact `list`.
        let list = unsafe { obj.cast_unchecked::<PyList>() };
        return with_critical_section(&list, || {
            let mut v = Vec::with_capacity(list.len());
            let mut idx = 0;
            while idx < list.len() {
                // SAFETY: `idx < list.len()` and either the GIL or the list's critical section
                // is held. `get_item_unchecked` increments the item's refcount before `extract`
                // runs so re-entrant list mutation cannot invalidate it.
                let item = unsafe { list.get_item_unchecked(idx) };
                idx += 1;
                v.push(item.extract::<T>().map_err(Into::into)?);
            }
            Ok(v)
        });
    }

    if obj.is_exact_instance_of::<PyTuple>() {
        // SAFETY: `is_exact_instance_of::<PyTuple>()` guarantees `obj` is an exact `tuple`.
        let tuple = unsafe { obj.cast_unchecked::<PyTuple>() };
        let mut v = Vec::with_capacity(tuple.len());
        for item in tuple.iter_borrowed() {
            v.push(item.extract::<T>().map_err(Into::into)?);
        }
        return Ok(v);
    }

    if obj.is_instance_of::<PyString>() {
        return Err(PyTypeError::new_err("Can't extract `str` to `Vec`"));
    }

    // Types that pass `PySequence_Check` usually implement enough of the sequence protocol
    // to support this function and if not, we will only fail extraction safely.
    // SAFETY: passing valid pointer to python API
    if unsafe { ffi::PySequence_Check(obj.as_ptr()) } == 0 {
        return Err(CastError::new(obj, PySequence::type_object(obj.py()).into_any()).into());
    }

    let mut v = Vec::with_capacity(obj.len().unwrap_or(0));
    for item in obj.try_iter()? {
        v.push(item?.extract::<T>().map_err(Into::into)?);
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use crate::Python;
    use crate::conversion::IntoPyObject;
    use crate::platform::prelude::*;
    use crate::types::{PyAnyMethods, PyBytes, PyBytesMethods, PyList};

    #[test]
    fn test_vec_intopyobject_impl() {
        Python::attach(|py| {
            let bytes: Vec<u8> = b"foobar".to_vec();
            let obj = bytes.clone().into_pyobject(py).unwrap();
            assert!(obj.is_instance_of::<PyBytes>());
            let obj = obj.cast_into::<PyBytes>().unwrap();
            assert_eq!(obj.as_bytes(), &bytes);

            let nums: Vec<u16> = vec![0, 1, 2, 3];
            let obj = nums.into_pyobject(py).unwrap();
            assert!(obj.is_instance_of::<PyList>());
        });
    }

    #[test]
    fn test_vec_reference_intopyobject_impl() {
        Python::attach(|py| {
            let bytes: Vec<u8> = b"foobar".to_vec();
            let obj = (&bytes).into_pyobject(py).unwrap();
            assert!(obj.is_instance_of::<PyBytes>());
            let obj = obj.cast_into::<PyBytes>().unwrap();
            assert_eq!(obj.as_bytes(), &bytes);

            let nums: Vec<u16> = vec![0, 1, 2, 3];
            let obj = (&nums).into_pyobject(py).unwrap();
            assert!(obj.is_instance_of::<PyList>());
        });
    }

    #[test]
    fn test_strings_cannot_be_extracted_to_vec() {
        Python::attach(|py| {
            let v = "London Calling";
            let ob = v.into_pyobject(py).unwrap();

            assert!(ob.extract::<Vec<String>>().is_err());
            assert!(ob.extract::<Vec<char>>().is_err());
        });
    }

    #[test]
    fn test_extract_bytes_to_vec() {
        Python::attach(|py| {
            let v: Vec<u8> = PyBytes::new(py, b"abc").extract().unwrap();
            assert_eq!(v, b"abc");
        });
    }

    #[test]
    fn test_extract_tuple_to_vec() {
        Python::attach(|py| {
            let v: Vec<i32> = py.eval(c"(1, 2)", None, None).unwrap().extract().unwrap();
            assert_eq!(v, [1, 2]);
        });
    }

    #[test]
    fn test_extract_range_to_vec() {
        Python::attach(|py| {
            let v: Vec<i32> = py
                .eval(c"range(1, 5)", None, None)
                .unwrap()
                .extract()
                .unwrap();
            assert_eq!(v, [1, 2, 3, 4]);
        });
    }

    #[test]
    fn test_extract_bytearray_to_vec() {
        Python::attach(|py| {
            let v: Vec<u8> = py
                .eval(c"bytearray(b'abc')", None, None)
                .unwrap()
                .extract()
                .unwrap();
            assert_eq!(v, b"abc");
        });
    }

    #[test]
    fn test_extract_list_and_tuple_to_vec_empty_and_errors() {
        Python::attach(|py| {
            assert_eq!(
                PyList::empty(py).extract::<Vec<i64>>().unwrap(),
                Vec::<i64>::new()
            );
            assert_eq!(
                crate::types::PyTuple::empty(py)
                    .extract::<Vec<i64>>()
                    .unwrap(),
                Vec::<i64>::new()
            );

            let bytes_list = PyList::new(py, [1u8, 2, 3]).unwrap();
            assert_eq!(bytes_list.extract::<Vec<u8>>().unwrap(), [1, 2, 3]);
            let bytes_tuple = crate::types::PyTuple::new(py, [4u8, 5, 6]).unwrap();
            assert_eq!(bytes_tuple.extract::<Vec<u8>>().unwrap(), [4, 5, 6]);

            let bad_list = py.eval(c"[1, 'bad', 3]", None, None).unwrap();
            assert!(bad_list.extract::<Vec<i64>>().is_err());
            let bad_tuple = py.eval(c"(1, 'bad', 3)", None, None).unwrap();
            assert!(bad_tuple.extract::<Vec<i64>>().is_err());
        });
    }

    #[test]
    fn test_extract_list_and_tuple_subclasses_use_overridden_iter() {
        use crate::types::{PyDict, PyDictMethods};

        Python::attach(|py| {
            let locals = PyDict::new(py);
            py.run(
                c"
class SubList(list):
    def __iter__(self):
        return iter([10, 20, 30])

class SubTuple(tuple):
    def __iter__(self):
        return iter([40, 50])

class SubStr(str):
    pass

sub_list = SubList([1, 2])
sub_tuple = SubTuple((3, 4))
sub_str = SubStr('abc')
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
                    .extract::<Vec<i64>>()
                    .unwrap(),
                [10, 20, 30]
            );
            assert_eq!(
                locals
                    .get_item("sub_tuple")
                    .unwrap()
                    .unwrap()
                    .extract::<Vec<i64>>()
                    .unwrap(),
                [40, 50]
            );
            assert!(
                locals
                    .get_item("sub_str")
                    .unwrap()
                    .unwrap()
                    .extract::<Vec<String>>()
                    .is_err()
            );
        });
    }

    #[test]
    fn test_extract_list_to_vec_handles_reentrant_mutation() {
        use crate::types::{PyDict, PyDictMethods};

        Python::attach(|py| {
            let locals = PyDict::new(py);
            py.run(
                c"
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
                    .get_item("clear_list")
                    .unwrap()
                    .unwrap()
                    .extract::<Vec<i64>>()
                    .unwrap(),
                [1]
            );
            assert_eq!(
                locals
                    .get_item("append_list")
                    .unwrap()
                    .unwrap()
                    .extract::<Vec<i64>>()
                    .unwrap(),
                [7, 99]
            );
        });
    }

    #[test]
    fn test_extract_tuple_to_vec_borrows_elements_without_refcnt_bump() {
        use crate::{Borrowed, FromPyObject, PyAny, PyErr, PyResult, types::PyTuple};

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

            let extracted: Vec<InspectRefcnt> = tuple.extract().unwrap();
            assert_eq!(extracted.len(), 1);
            assert_eq!(
                extracted[0].0, before,
                "tuple extraction should borrow elements without incrementing refcounts"
            );
        });
    }

    #[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
    #[test]
    fn test_extract_list_to_vec_skips_list_iterator_allocation() {
        use crate::{Borrowed, FromPyObject, PyAny, PyErr, PyResult, types::PyListMethods};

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

            let extracted: Vec<InspectRefcnt> = list.extract().unwrap();
            list.del_item(0).unwrap();

            assert_eq!(extracted.len(), 1);
            assert_eq!(
                extracted[0].0,
                before + 1,
                "list extraction should own only the element reference, not an extra list_iterator reference"
            );
        });
    }
}
