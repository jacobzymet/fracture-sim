//! A repeatable headless cost breakdown. Does not create a context or claim FPS.
use physics_destruction_sim::{
    grid::Scene,
    sim::{Detail, Sandbox},
};
use std::{hint::black_box, time::Instant};

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn main() {
    println!("One built-in example per scene. Milliseconds; CPU only, no GPU or display.");
    println!("Scene, blocks, collision boxes, draw boxes, setup ms, grouped mesh ms, idle 135 ticks ms, hit tick ms, hit mesh ms, all 135 ticks ms, p95 tick ms, peak awake, fractured, unsupported, secondary splits");
    for detail in [Detail::Standard, Detail::Fine] {
        println!("Detail: {detail:?}");
        for scene in Scene::ALL {
            let start = Instant::now();
            let mut sim = Sandbox::with_detail(scene, detail);
            let setup = ms(start);
            let collisions = sim.grid.anchored_boxes().len();
            let start = Instant::now();
            let instances = black_box(sim.grid.render_boxes()).len();
            let mesh = ms(start);
            let start = Instant::now();
            for _ in 0..135 {
                black_box(&mut sim).advance();
            }
            let idle = ms(start);
            sim.example_launch();
            let mut ticks = [0.; 135];
            let mut peak = 0;
            let mut fracture = 0.;
            let mut regroup = 0.;
            for duration in &mut ticks {
                let broken = sim.stats.broken;
                let start = Instant::now();
                sim.advance();
                *duration = ms(start);
                if sim.stats.broken != broken {
                    fracture += *duration;
                    let start = Instant::now();
                    black_box(sim.grid.render_boxes());
                    regroup += ms(start);
                }
                peak = peak.max(sim.stats.active);
            }
            sim.validate();
            assert!(sim.stats.broken > 0);
            ticks.sort_by(f64::total_cmp);
            println!(
                "{}, {}, {}, {}, {:.2}, {:.2}, {:.4}, {:.2}, {:.2}, {:.2}, {:.3}, {}, {}, {}, {}",
                scene.id(),
                sim.stats.total,
                collisions,
                instances,
                setup,
                mesh,
                idle,
                fracture,
                regroup,
                ticks.iter().sum::<f64>(),
                ticks[128],
                peak,
                sim.stats.broken,
                sim.stats.unsupported,
                sim.stats.splits
            );
        }
    }
}
