use pyo3::prelude::*;
use pyo3::types::PyDict;

#[cfg(feature = "experimental-inspect")]
mod annotations;
mod awaitable;
mod buf_and_str;
mod comparisons;
mod consts;
#[cfg(not(Py_LIMITED_API))]
mod datetime;
mod dict_iter;
mod enums;
mod exception;
mod misc;
mod objstore;
mod othermod;
#[cfg(wip_feature_std)]
mod path;
mod pyclasses;
mod pyfunctions;
mod sequence;
mod subclassing;

#[path = "../../examples/recipes/decorator/src/lib.rs"]
mod decorator;
#[path = "../../examples/recipes/getitem/src/lib.rs"]
mod getitem;
#[path = "../../examples/recipes/word-count/src/lib.rs"]
mod word_count;

#[doc = include_str!("../MODULE_DOC.md")]
#[pymodule]
mod pyo3_pytests {
    use super::*;

    #[cfg(any(not(Py_LIMITED_API), Py_3_11))]
    #[pymodule_export]
    use buf_and_str::buf_and_str;

    #[cfg(not(Py_LIMITED_API))]
    #[pymodule_export]
    use datetime::datetime;

    #[cfg(wip_feature_std)]
    #[pymodule_export]
    use path::path;

    #[cfg(not(wip_feature_std))]
    #[pymodule_export]
    use path;

    #[pymodule_export]
    use {
        awaitable::awaitable, comparisons::comparisons, consts::consts, decorator::decorator,
        dict_iter::dict_iter, enums::enums, exception::exception, getitem::getitem, misc::misc,
        objstore::objstore, othermod::othermod, pyclasses::pyclasses, pyfunctions::pyfunctions,
        sequence::sequence, subclassing::subclassing, word_count::word_count,
    };

    #[cfg(feature = "experimental-inspect")]
    #[pymodule_export]
    use annotations::annotations;

    #[pymodule_export]
    const NO_STD: bool = cfg!(not(wip_feature_std));

    #[pymodule_export]
    const STABLE_ABI: Option<&str> = if !cfg!(Py_LIMITED_API) {
        None
    } else if cfg!(Py_GIL_DISABLED) {
        Some("abi3t")
    } else {
        Some("abi3")
    };

    // Inserting to sys.modules allows importing submodules nicely from Python
    // e.g. import pyo3_pytests.buf_and_str as bas
    #[pymodule_init]
    fn init(m: &Bound<'_, PyModule>) -> PyResult<()> {
        let sys = PyModule::import(m.py(), "sys")?;
        let sys_modules = sys.getattr("modules")?.cast_into::<PyDict>()?;
        #[cfg(feature = "experimental-inspect")]
        sys_modules.set_item("pyo3_pytests.annotations", m.getattr("annotations")?)?;
        sys_modules.set_item("pyo3_pytests.awaitable", m.getattr("awaitable")?)?;
        #[cfg(any(not(Py_LIMITED_API), Py_3_11))]
        sys_modules.set_item("pyo3_pytests.buf_and_str", m.getattr("buf_and_str")?)?;
        sys_modules.set_item("pyo3_pytests.comparisons", m.getattr("comparisons")?)?;
        sys_modules.set_item("pyo3_pytests.consts", m.getattr("consts")?)?;
        #[cfg(not(Py_LIMITED_API))]
        sys_modules.set_item("pyo3_pytests.datetime", m.getattr("datetime")?)?;
        sys_modules.set_item("pyo3_pytests.decorator", m.getattr("decorator")?)?;
        sys_modules.set_item("pyo3_pytests.dict_iter", m.getattr("dict_iter")?)?;
        sys_modules.set_item("pyo3_pytests.enums", m.getattr("enums")?)?;
        sys_modules.set_item("pyo3_pytests.exception", m.getattr("exception")?)?;
        sys_modules.set_item("pyo3_pytests.getitem", m.getattr("getitem")?)?;
        sys_modules.set_item("pyo3_pytests.misc", m.getattr("misc")?)?;
        sys_modules.set_item("pyo3_pytests.objstore", m.getattr("objstore")?)?;
        sys_modules.set_item("pyo3_pytests.othermod", m.getattr("othermod")?)?;
        sys_modules.set_item("pyo3_pytests.path", m.getattr("path")?)?;
        sys_modules.set_item("pyo3_pytests.pyclasses", m.getattr("pyclasses")?)?;
        sys_modules.set_item("pyo3_pytests.pyfunctions", m.getattr("pyfunctions")?)?;
        sys_modules.set_item("pyo3_pytests.sequence", m.getattr("sequence")?)?;
        sys_modules.set_item("pyo3_pytests.subclassing", m.getattr("subclassing")?)?;
        sys_modules.set_item("pyo3_pytests.word_count", m.getattr("word_count")?)?;

        Ok(())
    }
}

#[cfg(not(wip_feature_std))]
#[pymodule]
mod path {}
