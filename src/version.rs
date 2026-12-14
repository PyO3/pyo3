/// Represents the major, minor, and patch (if any) versions of this interpreter.
///
/// This struct is usually created with [`Python::version_info`].
///
/// # Examples
///
/// ```rust
/// # use pyo3::Python;
/// // PyO3 supports Python 3.9 and up.
/// assert!(Python::version_info() >= (3, 9));
/// assert!(Python::version_info() >= (3, 9, 0));
/// ```
///
/// [`Python::version_info`]: crate::marker::Python::version_info
#[derive(Debug, Copy, Clone)]
pub struct PythonVersionInfo {
    /// Python major version (e.g. `3`).
    pub major: u8,
    /// Python minor version (e.g. `11`).
    pub minor: u8,
    /// Python patch version (e.g. `0`).
    pub patch: u8,
    /// Python version kind (e.g. `Final`).
    pub kind: PythonVersionKind,
    /// Python version suffix, if applicable (e.g. `a0`).
    #[deprecated(since = "0.31.0", note = "Use `kind` instead.")]
    pub suffix: Option<&'static str>,
}

impl PythonVersionInfo {
    /// Parses a hard-coded Python interpreter version string (e.g. 3.9.0a4+).
    pub(crate) fn from_str(
        version_number_str: &'static str,
    ) -> Result<PythonVersionInfo, &'static str> {
        fn split_and_parse_number(version_part: &str) -> (u8, Option<&str>) {
            match version_part.find(|c: char| !c.is_ascii_digit()) {
                None => (version_part.parse().unwrap(), None),
                Some(version_part_suffix_start) => {
                    let (version_part, version_part_suffix) =
                        version_part.split_at(version_part_suffix_start);
                    (version_part.parse().unwrap(), Some(version_part_suffix))
                }
            }
        }

        let mut parts = version_number_str.splitn(3, '.');
        let major_str = parts.next().ok_or("Python major version missing")?;
        let minor_str = parts.next().ok_or("Python minor version missing")?;
        let patch_str = parts.next();

        let major = major_str
            .parse()
            .map_err(|_| "Python major version not an integer")?;
        let (minor, suffix) = split_and_parse_number(minor_str);
        let (patch, suffix) = if suffix.is_some() {
            assert!(patch_str.is_none());
            (0, suffix)
        } else {
            patch_str.map(split_and_parse_number).unwrap_or_default()
        };

        let release_kind = suffix.unwrap_or_default().split('+').next().unwrap();
        let kind = PythonVersionKind::from_release_str(release_kind)?;

        #[allow(deprecated)]
        Ok(PythonVersionInfo {
            major,
            minor,
            patch,
            kind,
            suffix,
        })
    }
}

impl PartialEq<(u8, u8)> for PythonVersionInfo {
    fn eq(&self, other: &(u8, u8)) -> bool {
        self.major == other.0 && self.minor == other.1
    }
}

impl PartialEq<(u8, u8, u8)> for PythonVersionInfo {
    fn eq(&self, other: &(u8, u8, u8)) -> bool {
        self.major == other.0 && self.minor == other.1 && self.patch == other.2
    }
}

impl PartialEq<(u8, u8, u8, PythonVersionKind)> for PythonVersionInfo {
    fn eq(&self, other: &(u8, u8, u8, PythonVersionKind)) -> bool {
        self.major == other.0
            && self.minor == other.1
            && self.patch == other.2
            && self.kind == other.3
    }
}

impl PartialOrd<(u8, u8)> for PythonVersionInfo {
    fn partial_cmp(&self, other: &(u8, u8)) -> Option<core::cmp::Ordering> {
        (self.major, self.minor).partial_cmp(other)
    }
}

impl PartialOrd<(u8, u8, u8)> for PythonVersionInfo {
    fn partial_cmp(&self, other: &(u8, u8, u8)) -> Option<core::cmp::Ordering> {
        (self.major, self.minor, self.patch).partial_cmp(other)
    }
}

impl PartialOrd<(u8, u8, u8, PythonVersionKind)> for PythonVersionInfo {
    fn partial_cmp(&self, other: &(u8, u8, u8, PythonVersionKind)) -> Option<core::cmp::Ordering> {
        (self.major, self.minor, self.patch, self.kind).partial_cmp(other)
    }
}

/// Represents the release level of Python (alpha, beta, candidate, final).
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Default, Copy, Clone)]
pub enum PythonVersionKind {
    /// Alpha release of Python.
    Alpha(u8),
    /// Beta release of Python.
    Beta(u8),
    /// Release candidate of Python. This is the last stage before final release.
    Candidate(u8),
    /// Final release of Python. This is the most common case.
    #[default]
    Final,
}

impl PythonVersionKind {
    fn from_release_str(release: &str) -> Result<Self, &'static str> {
        let (level, serial) = match release.find(|c: char| !c.is_ascii_alphabetic()) {
            None => (release, 0),
            Some(serial_start) => {
                let (level, serial) = release.split_at(serial_start);
                (
                    level,
                    serial
                        .parse()
                        .map_err(|_| "Invalid Python version release")?,
                )
            }
        };
        match level {
            "a" => Ok(PythonVersionKind::Alpha(serial)),
            "b" => Ok(PythonVersionKind::Beta(serial)),
            "rc" => Ok(PythonVersionKind::Candidate(serial)),
            "" => Ok(PythonVersionKind::Final),
            _ => Err("Invalid Python version release"),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::Python;
    use PythonVersionKind::*;

    #[test]
    fn test_python_version_info() {
        let version = Python::version_info();
        assert!(version >= (3, 9));
        assert!(version >= (3, 9, 0));
        #[cfg(Py_3_10)]
        assert!(version >= (3, 10));
        #[cfg(Py_3_10)]
        assert!(version >= (3, 10, 0));
        #[cfg(Py_3_11)]
        assert!(version >= (3, 11));
        #[cfg(Py_3_11)]
        assert!(version >= (3, 11, 0));
        #[cfg(Py_3_12)]
        assert!(version >= (3, 12));
        #[cfg(Py_3_12)]
        assert!(version >= (3, 12, 0));
        #[cfg(Py_3_13)]
        assert!(version >= (3, 13));
        #[cfg(Py_3_13)]
        assert!(version >= (3, 13, 0));
        #[cfg(Py_3_14)]
        assert!(version >= (3, 14));
        #[cfg(Py_3_14)]
        assert!(version >= (3, 14, 0));
    }

    #[test]
    fn test_python_version_info_parse() {
        assert!(PythonVersionInfo::from_str("3.5.0a1").unwrap() >= (3, 5, 0));
        assert!(PythonVersionInfo::from_str("3.5+").unwrap() >= (3, 5, 0));
        assert_eq!(PythonVersionInfo::from_str("3.5+").unwrap(), (3, 5, 0));
        assert_ne!(PythonVersionInfo::from_str("3.5+").unwrap(), (3, 5, 1));
        assert!(PythonVersionInfo::from_str("3.5.2a1+").unwrap() < (3, 5, 3));
        assert_eq!(PythonVersionInfo::from_str("3.5.2a1+").unwrap(), (3, 5, 2));
        assert_eq!(PythonVersionInfo::from_str("3.5.2a1+").unwrap(), (3, 5));
        assert_eq!(PythonVersionInfo::from_str("3.5+").unwrap(), (3, 5));
        assert!(PythonVersionInfo::from_str("3.5.2a1+").unwrap() < (3, 6));
        assert!(PythonVersionInfo::from_str("3.5.2a1+").unwrap() > (3, 4));
        assert!(PythonVersionInfo::from_str("3.11.3+chromium.29").unwrap() >= (3, 11, 3));

        for (version, kind) in [
            ("3.5.0a1", Alpha(1)),
            ("3.5a1", Alpha(1)),
            ("3.5.2a1+", Alpha(1)),
            ("3.5.2b2", Beta(2)),
            ("3.5.2rc3+vendor", Candidate(3)),
            ("3.5.2", Final),
            ("3.5+", Final),
            ("3.5+vendor", Final),
            ("3.11.3+chromium.29", Final),
        ] {
            let parsed = PythonVersionInfo::from_str(version).unwrap();
            assert_eq!(parsed.kind, kind);
        }
        assert!(PythonVersionInfo::from_str("3.5.2invalid").is_err());
    }

    #[test]
    fn test_version_kind_order() {
        assert!((3, 14, 0, Final) > (3, 14, 0, Candidate(1)));
        assert!((3, 14, 0, Candidate(1)) > (3, 14, 0, Beta(1)));
        assert!((3, 14, 0, Beta(1)) > (3, 14, 0, Alpha(1)));
        assert!((3, 14, 0, Candidate(2)) > (3, 14, 0, Candidate(1)));
    }
}
