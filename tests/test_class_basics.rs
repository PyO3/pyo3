#![cfg(feature = "macros")]

#[cfg(not(target_arch = "wasm32"))]
use pyo3::PyClass;
use pyo3::prelude::*;
use pyo3::py_run;
use pyo3::types::PyType;

mod test_utils;

#[pyclass]
struct EmptyClass {}

#[test]
fn empty_class() {
    Python::attach(|py| {
        let typeobj = py.get_type::<EmptyClass>();
        // By default, don't allow creating instances from python.
        assert!(typeobj.call((), None).is_err());

        py_assert!(py, typeobj, "typeobj.__name__ == 'EmptyClass'");
    });
}

#[pyclass]
struct UnitClass;

#[test]
fn unit_class() {
    Python::attach(|py| {
        let typeobj = py.get_type::<UnitClass>();
        // By default, don't allow creating instances from python.
        assert!(typeobj.call((), None).is_err());

        py_assert!(py, typeobj, "typeobj.__name__ == 'UnitClass'");
    });
}

/// Line1
///Line2
///  Line3
// this is not doc string
#[pyclass]
struct ClassWithDocs {
    /// Property field
    #[pyo3(get, set)]
    value: i32,

    /// Read-only property field
    #[pyo3(get)]
    readonly: i32,

    /// Write-only property field
    #[pyo3(set)]
    writeonly: i32,
}

#[test]
fn class_with_docstr() {
    Python::attach(|py| {
        let typeobj = py.get_type::<ClassWithDocs>();
        py_run!(
            py,
            typeobj,
            "assert typeobj.__doc__ == 'Line1\\nLine2\\n Line3'"
        );
        py_run!(
            py,
            typeobj,
            "assert typeobj.value.__doc__ == 'Property field'"
        );
        py_run!(
            py,
            typeobj,
            "assert typeobj.readonly.__doc__ == 'Read-only property field'"
        );
        py_run!(
            py,
            typeobj,
            "assert typeobj.writeonly.__doc__ == 'Write-only property field'"
        );
    });
}

#[pyclass(name = "CustomName")]
struct EmptyClass2 {}

#[pymethods]
impl EmptyClass2 {
    #[pyo3(name = "custom_fn")]
    fn bar(&self) {}

    #[staticmethod]
    #[pyo3(name = "custom_static")]
    fn bar_static() {}

    #[getter]
    #[pyo3(name = "custom_getter")]
    fn foo(&self) -> i32 {
        5
    }
}

#[test]
fn custom_names() {
    Python::attach(|py| {
        let typeobj = py.get_type::<EmptyClass2>();
        py_assert!(py, typeobj, "typeobj.__name__ == 'CustomName'");
        py_assert!(py, typeobj, "typeobj.custom_fn.__name__ == 'custom_fn'");
        py_assert!(
            py,
            typeobj,
            "typeobj.custom_static.__name__ == 'custom_static'"
        );
        py_assert!(
            py,
            typeobj,
            "typeobj.custom_getter.__name__ == 'custom_getter'"
        );
        py_assert!(py, typeobj, "not hasattr(typeobj, 'bar')");
        py_assert!(py, typeobj, "not hasattr(typeobj, 'bar_static')");
        py_assert!(py, typeobj, "not hasattr(typeobj, 'foo')");
    });
}

#[pyclass(name = "loop")]
struct ClassRustKeywords {
    #[pyo3(name = "unsafe", get, set)]
    unsafe_variable: usize,
}

#[pymethods]
impl ClassRustKeywords {
    #[pyo3(name = "struct")]
    fn struct_method(&self) {}

    #[staticmethod]
    #[pyo3(name = "type")]
    fn type_method() {}
}

#[test]
fn keyword_names() {
    Python::attach(|py| {
        let typeobj = py.get_type::<ClassRustKeywords>();
        py_assert!(py, typeobj, "typeobj.__name__ == 'loop'");
        py_assert!(py, typeobj, "typeobj.struct.__name__ == 'struct'");
        py_assert!(py, typeobj, "typeobj.type.__name__ == 'type'");
        py_assert!(py, typeobj, "typeobj.unsafe.__name__ == 'unsafe'");
        py_assert!(py, typeobj, "not hasattr(typeobj, 'unsafe_variable')");
        py_assert!(py, typeobj, "not hasattr(typeobj, 'struct_method')");
        py_assert!(py, typeobj, "not hasattr(typeobj, 'type_method')");
    });
}

#[pyclass]
struct RawIdents {
    #[pyo3(get, set)]
    r#type: i64,
}

#[pymethods]
impl RawIdents {
    fn r#fn(&self) {}
}

#[test]
fn test_raw_idents() {
    Python::attach(|py| {
        let typeobj = py.get_type::<RawIdents>();
        py_assert!(py, typeobj, "not hasattr(typeobj, 'r#fn')");
        py_assert!(py, typeobj, "hasattr(typeobj, 'fn')");
        py_assert!(py, typeobj, "hasattr(typeobj, 'type')");
    });
}

#[pyclass]
struct EmptyClassInModule {}

// Ignored because heap types do not show up as being in builtins, instead they
// raise AttributeError:
// https://github.com/python/cpython/blob/v3.11.1/Objects/typeobject.c#L541-L570
#[test]
#[ignore]
fn empty_class_in_module() {
    Python::attach(|py| {
        let module = PyModule::new(py, "test_module.nested").unwrap();
        module.add_class::<EmptyClassInModule>().unwrap();

        let ty = module.getattr("EmptyClassInModule").unwrap();
        assert_eq!(
            ty.getattr("__name__").unwrap().extract::<String>().unwrap(),
            "EmptyClassInModule"
        );

        let module: String = ty.getattr("__module__").unwrap().extract().unwrap();

        // Rationale: The class can be added to many modules, but will only be initialized once.
        // We currently have no way of determining a canonical module, so builtins is better
        // than using whatever calls init first.
        assert_eq!(module, "builtins");
    });
}

#[pyclass]
struct ClassWithObjectField {
    // It used to be that PyObject was not supported with (get, set)
    // - this test is just ensuring it compiles.
    #[pyo3(get, set)]
    value: Py<PyAny>,
}

#[pymethods]
impl ClassWithObjectField {
    #[new]
    fn new(value: Py<PyAny>) -> ClassWithObjectField {
        Self { value }
    }
}

#[test]
fn class_with_object_field() {
    Python::attach(|py| {
        let ty = py.get_type::<ClassWithObjectField>();
        py_assert!(py, ty, "ty(5).value == 5");
        py_assert!(py, ty, "ty(None).value == None");
    });
}

#[cfg(wip_feature_std)]
#[pyclass(frozen, eq, hash)]
#[derive(PartialEq, Hash)]
struct ClassWithHash {
    value: usize,
}

#[test]
#[cfg(wip_feature_std)]
fn class_with_hash() {
    Python::attach(|py| {
        use pyo3::types::IntoPyDict;
        let class = ClassWithHash { value: 42 };
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            class.hash(&mut hasher);
            hasher.finish() as isize
        };

        let env = [
            ("obj", Py::new(py, class).unwrap().into_any()),
            ("hsh", hash.into_pyobject(py).unwrap().into_any().unbind()),
        ]
        .into_py_dict(py)
        .unwrap();

        py_assert!(py, *env, "hash(obj) == hsh");
    });
}

#[expect(deprecated, reason = "unsendable is deprecated")]
mod test_unsendable {
    use super::*;
    #[pyclass(unsendable, subclass)]
    struct UnsendableBase {
        value: std::rc::Rc<usize>,
    }

    #[pymethods]
    impl UnsendableBase {
        #[new]
        fn new(value: usize) -> UnsendableBase {
            Self {
                value: std::rc::Rc::new(value),
            }
        }

        #[getter]
        fn value(&self) -> usize {
            *self.value
        }
    }

    #[pyclass(extends=UnsendableBase)]
    struct UnsendableChild {}

    #[pymethods]
    impl UnsendableChild {
        #[new]
        fn new(value: usize) -> PyClassInitializer<Self> {
            PyClassInitializer::from(UnsendableBase::new(value)).add_subclass(UnsendableChild {})
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn test_unsendable<T: PyClass + 'static>(py: Python<'_>) -> PyResult<()> {
        let obj: Py<T> = PyType::new::<T>(py).call1((5,))?.extract()?;

        // Accessing the value inside this thread should not panic
        let caught_panic =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> PyResult<_> {
                assert_eq!(obj.getattr(py, "value")?.extract::<usize>(py)?, 5);
                Ok(())
            }))
            .is_err();

        assert!(!caught_panic);

        // Nesting with `py.detach()` is necessary, rather than separate
        // `Python::attach()` calls for the creation above and drop below,
        // because if the `Python::attach` calls
        // are at top level they own (and so delete) the Python thread state.
        //
        // ... and then on free-threaded Python, once the thread state is
        // torn down it's possible for the object's allocation to be
        // marked as owned by a different thread. This will then cause
        // the decref to be treated as non-local, which may defer it until a
        // later refcount merge on that other thread.
        py.detach(|| {
            let caught_panic = std::thread::scope(|s| {
                s.spawn(|| {
                    // This access must panic
                    Python::attach(|py| {
                        let _ = obj.borrow(py);
                    });
                })
                .join()
            });

            panic!(
                "{}",
                caught_panic.unwrap_err().downcast_ref::<String>().unwrap()
            );
        });

        Ok(())
    }

    /// If a class is marked as `unsendable`, it panics when accessed by another thread.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    #[should_panic(expected = "UnsendableBase is unsendable, but sent to another thread")]
    fn panic_unsendable_base() {
        Python::attach(test_unsendable::<UnsendableBase>).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    #[should_panic(expected = "UnsendableBase is unsendable, but sent to another thread")]
    fn panic_unsendable_child() {
        Python::attach(test_unsendable::<UnsendableChild>).unwrap();
    }
}

fn get_length(obj: &Bound<'_, PyAny>) -> PyResult<usize> {
    let length = obj.len()?;

    Ok(length)
}

fn is_even(obj: &Bound<'_, PyAny>) -> PyResult<bool> {
    obj.extract::<i32>().map(|i| i % 2 == 0)
}

#[pyclass]
struct ClassWithFromPyWithMethods {}

#[pymethods]
impl ClassWithFromPyWithMethods {
    fn instance_method(&self, #[pyo3(from_py_with = get_length)] argument: usize) -> usize {
        argument
    }
    #[classmethod]
    fn classmethod(
        _cls: &Bound<'_, PyType>,
        #[pyo3(from_py_with = Bound::<'_, PyAny>::len)] argument: usize,
    ) -> usize {
        argument
    }

    #[staticmethod]
    fn staticmethod(#[pyo3(from_py_with = get_length)] argument: usize) -> usize {
        argument
    }

    fn __contains__(&self, #[pyo3(from_py_with = is_even)] obj: bool) -> bool {
        obj
    }
}

#[test]
fn test_pymethods_from_py_with() {
    Python::attach(|py| {
        let instance = Py::new(py, ClassWithFromPyWithMethods {}).unwrap();

        py_run!(
            py,
            instance,
            r#"
        arg = {1: 1, 2: 3}

        assert instance.instance_method(arg) == 2
        assert instance.classmethod(arg) == 2
        assert instance.staticmethod(arg) == 2

        assert 42 in instance
        assert 73 not in instance
        "#
        );
    })
}

#[pyclass]
struct TupleClass(#[pyo3(get, set, name = "value")] i32);

#[test]
fn test_tuple_struct_class() {
    Python::attach(|py| {
        let typeobj = py.get_type::<TupleClass>();
        assert!(typeobj.call((), None).is_err());

        py_assert!(py, typeobj, "typeobj.__name__ == 'TupleClass'");

        let instance = Py::new(py, TupleClass(5)).unwrap();
        py_run!(
            py,
            instance,
            r#"
        assert instance.value == 5;
        instance.value = 1234;
        assert instance.value == 1234;
        "#
        );

        assert_eq!(instance.borrow(py).0, 1234);
    });
}

#[pyclass(dict, subclass)]
struct DunderDictSupport {
    // Make sure that dict_offset runs with non-zero sized Self
    _pad: [u8; 32],
}

#[test]
fn dunder_dict_support() {
    Python::attach(|py| {
        let inst = Py::new(
            py,
            DunderDictSupport {
                _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
            },
        )
        .unwrap();
        py_run!(
            py,
            inst,
            r#"
        inst.a = 1
        assert inst.a == 1
    "#
        );
    });
}

#[test]
fn access_dunder_dict() {
    Python::attach(|py| {
        let inst = Py::new(
            py,
            DunderDictSupport {
                _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
            },
        )
        .unwrap();
        py_run!(
            py,
            inst,
            r#"
        inst.a = 1
        assert inst.__dict__ == {'a': 1}
    "#
        );
    });
}

#[test]
fn dunder_dict_is_released() {
    Python::attach(|py| {
        let inst = Py::new(
            py,
            DunderDictSupport {
                _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
            },
        )
        .unwrap();

        inst.setattr(py, "a", 1).unwrap();

        let dict = inst.bind(py).getattr("__dict__").unwrap();
        let get_refcnt = || {
            // SAFETY: `dict` holds a valid reference while its reference count is read.
            unsafe { pyo3::ffi::Py_REFCNT(dict.as_ptr()) }
        };
        let refcnt = get_refcnt();

        drop(inst);

        assert_eq!(get_refcnt(), refcnt - 1);
        py_assert!(py, dict, "dict == {'a': 1}");
    });
}

// The `__dict__` slot must hold exactly what CPython's `tp_new` left there: CPython 3.11
// and 3.12 eagerly create the instance dict in `object.__new__` for types with a nonzero
// `tp_dictoffset`, and the pyclass contents initialization must preserve it rather than
// clobber it. All other versions create the dict lazily on first access.
#[cfg(all(not(Py_LIMITED_API), not(PyPy), not(GraalPy)))]
#[test]
fn instance_dict_slot_is_not_clobbered() {
    Python::attach(|py| {
        let inst = Py::new(
            py,
            DunderDictSupport {
                _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
            },
        )
        .unwrap();

        // Read the `__dict__` slot directly (see `_PyObject_GetDictPtr`), *without*
        // going through `__dict__`.
        // SAFETY: `inst` is a valid object whose type has a positive `tp_dictoffset`.
        let read_slot = || unsafe {
            let offset = (*pyo3::ffi::Py_TYPE(inst.as_ptr())).tp_dictoffset;
            assert!(offset > 0);
            *inst
                .as_ptr()
                .cast::<u8>()
                .offset(offset)
                .cast::<*mut pyo3::ffi::PyObject>()
        };

        let slot_dict = read_slot();
        if cfg!(all(Py_3_11, not(Py_3_13))) {
            // `object.__new__` created the dict; it must survive pyclass initialization.
            assert!(
                !slot_dict.is_null(),
                "the eagerly created __dict__ was clobbered during pyclass initialization"
            );
            // The slot holds the only reference to it.
            // SAFETY: previous assert guarantees it's a valid PyObject
            assert_eq!(unsafe { pyo3::ffi::Py_REFCNT(slot_dict) }, 1);
        } else {
            // No eager creation on these versions; the slot starts out empty.
            assert!(slot_dict.is_null());
        }

        // Whichever way the dict comes into existence, `__dict__` must be the dict
        // stored in the slot.
        let dict_attr = inst.bind(py).getattr("__dict__").unwrap();
        assert_eq!(read_slot(), dict_attr.as_ptr());
    });
}

// If the base class has dict support, child class also has dict
#[pyclass(extends=DunderDictSupport)]
struct InheritDict {
    _value: usize,
}

#[test]
fn inherited_dict() {
    Python::attach(|py| {
        let initializer = PyClassInitializer::from(DunderDictSupport {
            _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
        })
        .add_subclass(InheritDict { _value: 0 });
        let inst = Py::new(py, initializer).unwrap();
        py_run!(
            py,
            inst,
            r#"
        inst.a = 1
        assert inst.a == 1
    "#
        );
    });
}

#[pyclass(weakref, dict)]
struct WeakRefDunderDictSupport {
    // Make sure that weaklist_offset runs with non-zero sized Self
    _pad: [u8; 32],
}

#[test]
fn weakref_dunder_dict_support() {
    Python::attach(|py| {
        let inst = Py::new(
            py,
            WeakRefDunderDictSupport {
                _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
            },
        )
        .unwrap();
        py_run!(
            py,
            inst,
            "import weakref; assert weakref.ref(inst)() is inst; inst.a = 1; assert inst.a == 1"
        );
    });
}

#[pyclass(weakref, subclass)]
struct WeakRefSupport {
    _pad: [u8; 32],
}

#[test]
fn weakref_support() {
    Python::attach(|py| {
        let inst = Py::new(
            py,
            WeakRefSupport {
                _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
            },
        )
        .unwrap();
        py_run!(
            py,
            inst,
            "import weakref; assert weakref.ref(inst)() is inst"
        );
    });
}

// If the base class has weakref support, child class also has weakref.
#[pyclass(extends=WeakRefSupport)]
struct InheritWeakRef {
    _value: usize,
}

#[test]
fn inherited_weakref() {
    Python::attach(|py| {
        let initializer = PyClassInitializer::from(WeakRefSupport {
            _pad: *b"DEADBEEFDEADBEEFDEADBEEFDEADBEEF",
        })
        .add_subclass(InheritWeakRef { _value: 0 });
        let inst = Py::new(py, initializer).unwrap();
        py_run!(
            py,
            inst,
            "import weakref; assert weakref.ref(inst)() is inst"
        );
    });
}

#[test]
fn access_frozen_class_without_gil() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[pyclass(frozen)]
    struct FrozenCounter {
        value: AtomicUsize,
    }

    let py_counter: Py<FrozenCounter> = Python::attach(|py| {
        let counter = FrozenCounter {
            value: AtomicUsize::new(0),
        };

        let cell = Bound::new(py, counter).unwrap();

        cell.get().value.fetch_add(1, Ordering::Relaxed);

        cell.into()
    });

    assert_eq!(py_counter.get().value.load(Ordering::Relaxed), 1);

    Python::attach(move |_py| drop(py_counter));
}

#[test]
#[expect(deprecated, reason = "unsendable is deprecated")]
#[cfg_attr(target_arch = "wasm32", ignore)]
fn drop_unsendable_elsewhere() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::thread::spawn;
    use test_utils::UnraisableCapture;

    #[pyclass(unsendable)]
    struct Unsendable {
        dropped: Arc<AtomicBool>,
    }

    impl Drop for Unsendable {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    Python::attach(|py| {
        let (err, object) = UnraisableCapture::enter(py, |capture| {
            let dropped = Arc::new(AtomicBool::new(false));

            let unsendable = Py::new(
                py,
                Unsendable {
                    dropped: dropped.clone(),
                },
            )
            .unwrap();

            py.detach(|| {
                spawn(move || {
                    Python::attach(move |py| {
                        drop(unsendable);
                        // On the free-threaded build, dropping an object on its non-origin thread
                        // will not immediately drop it because the refcounts need to be merged.
                        //
                        // Force GC to ensure the drop happens now on the wrong thread.
                        py.run(c"import gc; gc.collect()", None, None).unwrap();
                    });
                })
                .join()
                .unwrap();
            });

            assert!(!dropped.load(Ordering::SeqCst));

            capture.take_capture().unwrap()
        });

        assert_eq!(
            err.to_string(),
            "RuntimeError: test_class_basics::drop_unsendable_elsewhere::Unsendable is unsendable, but is being dropped on another thread"
        );
        assert!(object.is_none());
    });
}

#[test]
#[expect(deprecated, reason = "unsendable is deprecated")]
fn test_unsendable_dict() {
    #[pyclass(dict, unsendable)]
    struct UnsendableDictClass {}

    #[pymethods]
    impl UnsendableDictClass {
        #[new]
        fn new() -> Self {
            UnsendableDictClass {}
        }
    }

    Python::attach(|py| {
        let inst = Py::new(py, UnsendableDictClass {}).unwrap();
        py_run!(py, inst, "assert inst.__dict__ == {}");
    });
}

#[test]
#[expect(deprecated, reason = "unsendable is deprecated")]
fn test_unsendable_dict_with_weakref() {
    #[pyclass(dict, unsendable, weakref)]
    struct UnsendableDictClassWithWeakRef {}

    #[pymethods]
    impl UnsendableDictClassWithWeakRef {
        #[new]
        fn new() -> Self {
            Self {}
        }
    }

    Python::attach(|py| {
        let inst = Py::new(py, UnsendableDictClassWithWeakRef {}).unwrap();
        py_run!(py, inst, "assert inst.__dict__ == {}");
        py_run!(
            py,
            inst,
            "import weakref; assert weakref.ref(inst)() is inst; inst.a = 1; assert inst.a == 1"
        );
    });
}

#[pyclass(generic)]
struct ClassWithRuntimeParametrization {
    #[pyo3(get, set)]
    value: Py<PyAny>,
}

#[pymethods]
impl ClassWithRuntimeParametrization {
    #[new]
    fn new(value: Py<PyAny>) -> ClassWithRuntimeParametrization {
        Self { value }
    }
}

#[test]
fn test_runtime_parametrization() {
    Python::attach(|py| {
        let ty = py.get_type::<ClassWithRuntimeParametrization>();
        py_assert!(py, ty, "ty[int] == ty.__class_getitem__((int,))");
        py_run!(
            py,
            ty,
            "import types;
            assert ty.__class_getitem__((int,)) == types.GenericAlias(ty, (int,))"
        );
    });
}
