/// Register a Criterion benchmark target with a distinct CodSpeed group for each stable ABI.
#[macro_export]
macro_rules! benchmark_main {
    ($($target:path),+ $(,)?) => {
        ::core::cfg_select! {
            // Keep the original group name for full-API builds to preserve benchmark history.
            not(Py_LIMITED_API) => {
                ::codspeed_criterion_compat::criterion_group!(benches, $($target),+);
                ::codspeed_criterion_compat::criterion_main!(benches);
            }
            Py_GIL_DISABLED => {
                ::codspeed_criterion_compat::criterion_group!(benches_abi3t, $($target),+);
                ::codspeed_criterion_compat::criterion_main!(benches_abi3t);
            }
            _ => {
                ::codspeed_criterion_compat::criterion_group!(benches_abi3, $($target),+);
                ::codspeed_criterion_compat::criterion_main!(benches_abi3);
            }
        }
    };
}
