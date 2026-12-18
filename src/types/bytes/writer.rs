// TODO https://github.com/PyO3/pyo3/issues/5487
#![allow(clippy::undocumented_unsafe_blocks)]

//! Helper for making a [`PyBytes`], see [`PyBytesWriter`] for details.

#[cfg(feature = "experimental-inspect")]
use crate::PyTypeInfo;
#[cfg(feature = "experimental-inspect")]
use crate::inspect::PyStaticExpr;
#[allow(unused_imports, reason = "conditionally used")]
use crate::platform::prelude::*;
use crate::{Bound, IntoPyObject, PyErr, PyResult, Python, types::PyBytes};
#[cfg(not(Py_LIMITED_API))]
use crate::{
    err,
    ffi::{
        self,
        compat::{
            PyBytesWriter_Create, PyBytesWriter_Discard, PyBytesWriter_Finish,
            PyBytesWriter_GetData, PyBytesWriter_GetSize, PyBytesWriter_Resize,
        },
    },
    ffi_ptr_ext::FfiPtrExt,
    py_result_ext::PyResultExt,
};
use core::borrow::{Borrow, BorrowMut};
use core::ops::{Index, IndexMut};
use core::slice::SliceIndex;
#[cfg(not(Py_LIMITED_API))]
use core::{mem::ManuallyDrop, ptr::NonNull};

/// Type used to create a [`PyBytes`], used in [`PyBytes::new_with_writer`].
pub struct PyBytesWriter<'py> {
    python: Python<'py>,
    #[cfg(not(Py_LIMITED_API))]
    writer: NonNull<ffi::compat::PyBytesWriter>,
    #[cfg(Py_LIMITED_API)]
    buffer: Vec<u8>,
}

impl<'py> PyBytesWriter<'py> {
    /// Create a new `PyBytesWriter` with the specified initial capacity.
    #[inline]
    #[cfg_attr(Py_LIMITED_API, allow(clippy::unnecessary_wraps))]
    pub(super) fn with_capacity(py: Python<'py>, capacity: usize) -> PyResult<Self> {
        cfg_select! {
            not(Py_LIMITED_API) => NonNull::new(unsafe { PyBytesWriter_Create(capacity as _) }).map_or_else(
                || Err(PyErr::fetch(py)),
                |writer| {
                    let mut writer = PyBytesWriter { python: py, writer };
                    if capacity > 0 {
                        // SAFETY: By setting the length to 0, we ensure no bytes are considered uninitialized.
                        unsafe { writer.set_len(0)? };
                    }
                    Ok(writer)
                },
            ),
            Py_LIMITED_API => Ok(PyBytesWriter {
                python: py,
                buffer: Vec::with_capacity(capacity),
            })
        }
    }

    /// Returns true if [`PyBytesWriter::len`] is 0.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Get the current length of the internal buffer.
    #[inline]
    pub fn len(&self) -> usize {
        cfg_select! {
            not(Py_LIMITED_API) => unsafe {
                PyBytesWriter_GetSize(self.writer.as_ptr()) as _
            },
            Py_LIMITED_API => self.buffer.len()
        }
    }

    #[inline]
    #[cfg(not(Py_LIMITED_API))]
    fn as_mut_ptr(&mut self) -> *mut u8 {
        unsafe { PyBytesWriter_GetData(self.writer.as_ptr()) as _ }
    }

    /// Set the length of the internal buffer to `new_len`. The new bytes are uninitialized.
    ///
    /// On error the writer is left unchanged (CPython doesn't document this so it might change
    /// in future).
    ///
    /// # Safety
    ///
    /// On success, the caller must ensure the new bytes are initialized. This will also make all
    /// pointers returned by `as_mut_ptr` invalid, so the caller must not hold any references to the buffer
    /// across this call.
    #[inline]
    #[cfg(not(Py_LIMITED_API))]
    unsafe fn set_len(&mut self, new_len: usize) -> PyResult<()> {
        unsafe {
            err::error_on_negative(
                self.python,
                PyBytesWriter_Resize(self.writer.as_ptr(), new_len as _),
            )
        }
    }

    /// Writes the `bytes` into `self`.
    #[allow(clippy::unnecessary_wraps)]
    pub fn write_bytes(&mut self, bytes: &[u8]) -> PyResult<()> {
        cfg_select! {
            Py_LIMITED_API => self.buffer.extend_from_slice(bytes),

            _ => {
                let len = bytes.len();
                let pos = self.len();

                // SAFETY: We write the new uninitialized bytes below.
                unsafe { self.set_len(pos + len)? }

                // SAFETY: We have ensured enough capacity above.
                unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), self.as_mut_ptr().add(pos), len) };
            }
        }

        Ok(())
    }
}

impl<'py> TryFrom<PyBytesWriter<'py>> for Bound<'py, PyBytes> {
    type Error = PyErr;

    #[inline]
    fn try_from(value: PyBytesWriter<'py>) -> Result<Self, Self::Error> {
        let py = value.python;
        cfg_select! {
            // SAFETY:
            //  - we no longer use `value` after this call
            //  - `PyBytesWriter_Finish` will return a new reference to a bytes object on success
            not(Py_LIMITED_API) => unsafe {
                PyBytesWriter_Finish(ManuallyDrop::new(value).writer.as_ptr())
                    .assume_owned_or_err(py)
                    .cast_into_unchecked()
            },
            Py_LIMITED_API => Ok(PyBytes::new(py, &value.buffer))
        }
    }
}

impl<'py> IntoPyObject<'py> for PyBytesWriter<'py> {
    type Target = PyBytes;
    type Output = Bound<'py, PyBytes>;
    type Error = PyErr;

    #[cfg(feature = "experimental-inspect")]
    const OUTPUT_TYPE: PyStaticExpr = PyBytes::TYPE_HINT;

    #[inline]
    fn into_pyobject(self, _py: Python<'py>) -> Result<Self::Output, Self::Error> {
        self.try_into()
    }
}

#[cfg(not(Py_LIMITED_API))]
impl<'py> Drop for PyBytesWriter<'py> {
    #[inline]
    fn drop(&mut self) {
        unsafe { PyBytesWriter_Discard(self.writer.as_ptr()) }
    }
}

#[cfg(all(wip_feature_std, not(Py_LIMITED_API)))]
impl std::io::Write for PyBytesWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.write_all(buf)?;
        Ok(buf.len())
    }

    fn write_vectored(&mut self, bufs: &[std::io::IoSlice<'_>]) -> std::io::Result<usize> {
        let len = bufs.iter().map(|b| b.len()).sum();
        let pos = self.len();

        // SAFETY: We write the new uninitialized bytes below.
        unsafe { self.set_len(self.len() + len)? }

        // SAFETY: We ensured enough capacity above and the ptr will be valid because we will not be
        // resizing the buffer until we have written all the data.
        let mut ptr = unsafe { self.as_mut_ptr().add(pos) };

        for buf in bufs {
            // SAFETY: We have ensured enough capacity above.
            unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), ptr, buf.len()) };

            // SAFETY: We just wrote buf.len() bytes
            ptr = unsafe { ptr.add(buf.len()) };
        }
        Ok(len)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        self.write_bytes(buf)?;
        Ok(())
    }
}

impl AsRef<[u8]> for PyBytesWriter<'_> {
    #[inline]
    fn as_ref(&self) -> &[u8] {
        cfg_select! {
            not(Py_LIMITED_API) => unsafe {
                core::slice::from_raw_parts(
                    PyBytesWriter_GetData(self.writer.as_ptr()) as _,
                    PyBytesWriter_GetSize(self.writer.as_ptr()) as _,
                )
            },
            Py_LIMITED_API => self.buffer.as_slice()
        }
    }
}

impl Borrow<[u8]> for PyBytesWriter<'_> {
    #[inline]
    fn borrow(&self) -> &[u8] {
        self.as_ref()
    }
}

impl AsMut<[u8]> for PyBytesWriter<'_> {
    #[inline]
    fn as_mut(&mut self) -> &mut [u8] {
        cfg_select! {
            not(Py_LIMITED_API) => unsafe {
                core::slice::from_raw_parts_mut(
                    PyBytesWriter_GetData(self.writer.as_ptr()) as _,
                    PyBytesWriter_GetSize(self.writer.as_ptr()) as _,
                )
            },
            Py_LIMITED_API => self.buffer.as_mut_slice()
        }
    }
}

impl BorrowMut<[u8]> for PyBytesWriter<'_> {
    fn borrow_mut(&mut self) -> &mut [u8] {
        self.as_mut()
    }
}

impl<I> Index<I> for PyBytesWriter<'_>
where
    I: SliceIndex<[u8]>,
{
    type Output = <I as SliceIndex<[u8]>>::Output;

    #[inline]
    fn index(&self, index: I) -> &Self::Output {
        &self.as_ref()[index]
    }
}

impl<I> IndexMut<I> for PyBytesWriter<'_>
where
    I: SliceIndex<[u8]>,
{
    #[inline]
    fn index_mut(&mut self, index: I) -> &mut Self::Output {
        &mut self.as_mut()[index]
    }
}

#[cfg(all(wip_feature_std, Py_LIMITED_API))]
impl std::io::Write for PyBytesWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buffer.write(buf)
    }

    fn write_vectored(&mut self, bufs: &[std::io::IoSlice<'_>]) -> std::io::Result<usize> {
        self.buffer.write_vectored(bufs)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.buffer.flush()
    }

    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        self.buffer.write_all(buf)
    }

    fn write_fmt(&mut self, args: core::fmt::Arguments<'_>) -> std::io::Result<()> {
        self.buffer.write_fmt(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(wip_feature_std)]
    use crate::types::PyBytesMethods;
    #[cfg(wip_feature_std)]
    use std::io::{IoSlice, Write};

    #[test]
    fn new_byteswriter_is_empty() {
        Python::attach(|py| {
            let writer = PyBytesWriter::with_capacity(py, 0).unwrap();
            assert!(writer.is_empty());
        });
    }

    #[test]
    #[cfg(not(any(Py_LIMITED_API, PyPy, GraalPy)))]
    fn failed_growth_preserves_contents() {
        Python::attach(|py| {
            for prefix in [b"hello".as_slice(), &[b'A'; 1024]] {
                let mut writer = PyBytesWriter::with_capacity(py, 0).unwrap();
                writer.write_bytes(prefix).unwrap();

                // SAFETY: This call will fail so the bytes are still initialized
                let err = unsafe { writer.set_len(ffi::PY_SSIZE_T_MAX as usize) }.unwrap_err();
                assert!(err.is_instance_of::<crate::exceptions::PyOverflowError>(py));
                assert_eq!(writer.len(), prefix.len());

                let bytes: Bound<'_, PyBytes> = writer.try_into().unwrap();
                assert_eq!(crate::types::PyBytesMethods::as_bytes(&bytes), prefix);
            }
        });
    }

    #[test]
    #[cfg(not(Py_LIMITED_API))]
    fn finish_with_size_rejects_size_past_end() {
        Python::attach(|py| {
            for capacity in [0, 1024] {
                let mut writer = PyBytesWriter::with_capacity(py, capacity).unwrap();
                writer.write_bytes(b"abc").unwrap();
                // SAFETY: Shrinking does not introduce uninitialized bytes.
                unsafe { writer.set_len(2).unwrap() };

                let writer = ManuallyDrop::new(writer);
                // SAFETY: Finish consumes the writer, including on error.
                let err = unsafe {
                    ffi::compat::PyBytesWriter_FinishWithSize(writer.writer.as_ptr(), 3)
                        .assume_owned_or_err(py)
                }
                .unwrap_err();
                assert!(err.is_instance_of::<crate::exceptions::PyValueError>(py));
            }
        });
    }

    #[test]
    #[cfg_attr(not(wip_feature_std), ignore)]
    fn test_io_write() {
        #[cfg(wip_feature_std)]
        Python::attach(|py| {
            let buf = b"hallo world!";
            let mut writer = PyBytesWriter::with_capacity(py, 0).unwrap();
            assert_eq!(writer.write(buf).unwrap(), 12);
            assert_eq!(b"hallo", &writer[..5]);
            assert_eq!(b'!', writer[11]);
            let bytes: Bound<'_, PyBytes> = writer.try_into().unwrap();
            assert_eq!(bytes.as_bytes(), buf);
        })
    }

    #[test]
    #[cfg_attr(not(wip_feature_std), ignore)]
    fn test_pre_allocated() {
        #[cfg(wip_feature_std)]
        Python::attach(|py| {
            let buf = b"hallo world";
            let mut writer = PyBytesWriter::with_capacity(py, buf.len()).unwrap();
            assert_eq!(writer.len(), 0, "Writer position should be zero");
            assert_eq!(writer.write(buf).unwrap(), 11);
            let bytes: Bound<'_, PyBytes> = writer.try_into().unwrap();
            assert_eq!(bytes.as_bytes(), buf);
        })
    }

    #[test]
    #[cfg_attr(not(wip_feature_std), ignore)]
    fn test_io_write_vectored() {
        #[cfg(wip_feature_std)]
        Python::attach(|py| {
            let bufs = [IoSlice::new(b"hallo "), IoSlice::new(b"world")];
            let mut writer = PyBytesWriter::with_capacity(py, 0).unwrap();
            assert_eq!(writer.write_vectored(&bufs).unwrap(), 11);
            let bytes: Bound<'_, PyBytes> = writer.try_into().unwrap();
            assert_eq!(bytes.as_bytes(), b"hallo world");
        })
    }

    #[test]
    #[cfg_attr(not(wip_feature_std), ignore)]
    fn test_io_write_vectored_large() {
        #[cfg(wip_feature_std)]
        Python::attach(|py| {
            let large_data = vec![b'\n'; 1024]; // 1 KB
            let bufs = [
                IoSlice::new(b"hallo"),
                IoSlice::new(&large_data),
                IoSlice::new(b"world"),
            ];
            let mut writer = PyBytesWriter::with_capacity(py, 0).unwrap();
            assert_eq!(writer.write_vectored(&bufs).unwrap(), 1034);
            let bytes: Bound<'_, PyBytes> = writer.try_into().unwrap();
            assert!(bytes.as_bytes().starts_with(b"hallo\n"));
            assert!(bytes.as_bytes().ends_with(b"world"));
            assert_eq!(bytes.as_bytes().len(), 1034);
        })
    }

    #[test]
    #[cfg_attr(not(wip_feature_std), ignore)]
    fn test_large_data() {
        #[cfg(wip_feature_std)]
        Python::attach(|py| {
            let mut writer = PyBytesWriter::with_capacity(py, 0).unwrap();
            let large_data = vec![0; 1024]; // 1 KB
            writer.write_all(&large_data).unwrap();
            let bytes: Bound<'_, PyBytes> = writer.try_into().unwrap();
            assert_eq!(bytes.as_bytes(), large_data.as_slice());
        })
    }
}
