fn main() {
    println!("cargo:rustc-check-cfg=cfg(codspeed)");
    pyo3_build_config::use_pyo3_cfgs();
    pyo3_build_config::add_libpython_rpath_link_args();
}
