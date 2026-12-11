introspection: `__new__` is annotated with the returned type instead of `typing.Self` when `#[new]` returns an existing object such as `Py<Self>` or any other value that is not a new instance
