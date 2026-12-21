// TODO https://github.com/PyO3/pyo3/issues/5487
#![allow(clippy::undocumented_unsafe_blocks)]
#![cfg(feature = "macros")]
#![cfg(any(not(Py_LIMITED_API), Py_3_11))]

use pyo3::{buffer::PyBuffer, exceptions::PyBufferError, ffi, prelude::*};
use std::{
    ffi::{c_int, c_void},
    ptr,
};

#[macro_use]
mod test_utils;

enum TestGetBufferError {
    NullShape,
    NullStrides,
    IncorrectItemSize,
    IncorrectFormat,
    IncorrectAlignment,
}

#[pyclass]
struct TestBufferErrors {
    buf: Vec<u32>,
    error: Option<TestGetBufferError>,
}

#[pymethods]
impl TestBufferErrors {
    unsafe fn __getbuffer__(
        slf: PyRefMut<'_, Self>,
        view: *mut ffi::Py_buffer,
        flags: c_int,
    ) -> PyResult<()> {
        if view.is_null() {
            return Err(PyBufferError::new_err("View is null"));
        }

        if (flags & ffi::PyBUF_WRITABLE) == ffi::PyBUF_WRITABLE {
            return Err(PyBufferError::new_err("Object is not writable"));
        }

        let bytes = &slf.buf;

        unsafe {
            (*view).buf = bytes.as_ptr() as *mut c_void;
            (*view).len = bytes.len() as isize;
            (*view).readonly = 1;
            (*view).itemsize = std::mem::size_of::<u32>() as isize;

            let msg = c"I";
            (*view).format = msg.as_ptr() as *mut _;

            (*view).ndim = 1;
            (*view).shape = &mut (*view).len;

            (*view).strides = &mut (*view).itemsize;

            (*view).suboffsets = ptr::null_mut();
            (*view).internal = ptr::null_mut();

            if let Some(err) = &slf.error {
                use TestGetBufferError::*;
                match err {
                    NullShape => {
                        (*view).shape = std::ptr::null_mut();
                    }
                    NullStrides => {
                        (*view).strides = std::ptr::null_mut();
                    }
                    IncorrectItemSize => {
                        (*view).itemsize += 1;
                    }
                    IncorrectFormat => {
                        (*view).format = c"B".as_ptr() as _;
                    }
                    IncorrectAlignment => (*view).buf = (*view).buf.add(1),
                }
            }

            (*view).obj = slf.into_ptr();
        }

        Ok(())
    }
}

#[test]
fn test_get_buffer_errors() {
    Python::attach(|py| {
        let instance = Py::new(
            py,
            TestBufferErrors {
                buf: vec![0, 1, 2, 3],
                error: None,
            },
        )
        .unwrap();

        assert!(PyBuffer::<u32>::get(instance.bind(py)).is_ok());

        instance.borrow_mut(py).error = Some(TestGetBufferError::NullShape);
        assert_eq!(
            PyBuffer::<u32>::get(instance.bind(py))
                .unwrap_err()
                .to_string(),
            "BufferError: shape is null"
        );

        instance.borrow_mut(py).error = Some(TestGetBufferError::NullStrides);
        assert_eq!(
            PyBuffer::<u32>::get(instance.bind(py))
                .unwrap_err()
                .to_string(),
            "BufferError: strides is null"
        );

        instance.borrow_mut(py).error = Some(TestGetBufferError::IncorrectItemSize);
        assert_eq!(
            PyBuffer::<u32>::get(instance.bind(py))
                .unwrap_err()
                .to_string(),
            "BufferError: buffer contents are not compatible with u32"
        );

        instance.borrow_mut(py).error = Some(TestGetBufferError::IncorrectFormat);
        assert_eq!(
            PyBuffer::<u32>::get(instance.bind(py))
                .unwrap_err()
                .to_string(),
            "BufferError: buffer contents are not compatible with u32"
        );

        instance.borrow_mut(py).error = Some(TestGetBufferError::IncorrectAlignment);
        assert_eq!(
            PyBuffer::<u32>::get(instance.bind(py))
                .unwrap_err()
                .to_string(),
            "BufferError: buffer contents are insufficiently aligned for u32"
        );
    });
}

#[test]
fn test_get_ptr_empty_indices() {
    Python::attach(|py| {
        let object = py.eval(c"bytearray(b'abcd')", None, None).unwrap();
        let buffer = PyBuffer::<u8>::get(&object).unwrap();
        let base = buffer.buf_ptr();

        assert_eq!(buffer.get_ptr(&[]), base);
        assert_eq!(unsafe { *buffer.get_ptr(&[]).cast::<u8>() }, b'a');
        assert_eq!(
            buffer.get_ptr(&[2]),
            base.cast::<u8>().wrapping_add(2).cast()
        );
        assert_eq!(unsafe { *buffer.get_ptr(&[2]).cast::<u8>() }, b'c');
    });
}

#[test]
fn test_get_ptr_partial_indices() {
    Python::attach(|py| {
        let object = py
            .eval(
                c"memoryview(bytearray(b'abcdefghijklmnopqrstuvwx')).cast('B', [2, 3, 4])",
                None,
                None,
            )
            .unwrap();
        let buffer = PyBuffer::<u8>::get(&object).unwrap();
        let base = buffer.buf_ptr();

        assert_eq!(buffer.shape(), [2, 3, 4]);
        assert_eq!(buffer.get_ptr(&[]), base);
        assert_eq!(
            buffer.get_ptr(&[1]),
            base.cast::<u8>().wrapping_add(12).cast()
        );
        assert_eq!(
            buffer.get_ptr(&[1, 2]),
            base.cast::<u8>().wrapping_add(20).cast()
        );
        assert_eq!(unsafe { *buffer.get_ptr(&[1, 2]).cast::<u8>() }, b'u');
        assert_eq!(
            buffer.get_ptr(&[1, 2, 3]),
            base.cast::<u8>().wrapping_add(23).cast()
        );
        assert_eq!(unsafe { *buffer.get_ptr(&[1, 2, 3]).cast::<u8>() }, b'x');
    });
}

#[test]
#[should_panic(expected = "expected at most 1 indices, got 2")]
fn test_get_ptr_rejects_too_many_indices() {
    Python::attach(|py| {
        let object = py.eval(c"memoryview(b'abcd')", None, None).unwrap();
        let buffer = PyBuffer::<u8>::get(&object).unwrap();
        let _ = buffer.get_ptr(&[0, 0]);
    });
}

#[test]
#[should_panic(expected = "index 4 out of bounds for dimension 0 with size 4")]
fn test_get_ptr_rejects_out_of_bounds_index() {
    Python::attach(|py| {
        let object = py.eval(c"memoryview(b'abcd')", None, None).unwrap();
        let buffer = PyBuffer::<u8>::get(&object).unwrap();
        let _ = buffer.get_ptr(&[4]);
    });
}
