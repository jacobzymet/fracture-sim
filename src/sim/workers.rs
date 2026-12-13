//! Share one small pool between scene preparation and Rapier. The window,
//! input, replay controls and all graphics API calls stay on the main thread.
use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::OnceLock;

static POOL: OnceLock<ThreadPool> = OnceLock::new();

pub(super) fn run<R: Send>(task: impl FnOnce() -> R + Send) -> R {
    let pool = POOL.get_or_init(|| {
        // Many jobs still share one connected contact island. Wide pools
        // measured worse frame times for those and for small scenes.
        let n = std::thread::available_parallelism().map_or(1, usize::from);
        ThreadPoolBuilder::new()
            .num_threads(n.min(2))
            .thread_name(|i| format!("fracture-sim-{i}"))
            .build()
            .expect("could not start simulation workers")
    });
    pool.install(task)
}
