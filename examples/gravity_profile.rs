//! A repeatable benchmark for passive tabletop time steps. No renderer.
use physics_destruction_sim::sim::gravity::{Arrangement, Table};
use std::time::Instant;

fn main() {
    let repeats: usize = std::env::args()
        .nth(1)
        .map_or(8, |s| s.parse().expect("repeat count"));
    let trials = [
        Arrangement::Spiral,
        Arrangement::Balance,
        Arrangement::Cascade,
    ];
    for layout in trials {
        let mut samples = Vec::with_capacity(repeats * 384);
        for _ in 0..repeats {
            let mut table = Table::new(layout);
            for tick in 0..416 {
                let when = Instant::now();
                table.advance();
                let micros = when.elapsed().as_secs_f64() * 1e6;
                if tick >= 32 && table.tick() == tick + 1 {
                    samples.push(micros);
                }
            }
        }
        samples.sort_unstable_by(f64::total_cmp);
        let index = |p: f64| ((samples.len() - 1) as f64 * p).round() as usize;
        println!(
            "{:?}, {}, {:.1}, {:.1}",
            layout,
            samples.len(),
            samples[index(0.50)],
            samples[index(0.95)]
        );
    }
}
