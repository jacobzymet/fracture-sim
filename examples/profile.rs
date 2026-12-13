//! A repeatable headless cost breakdown. Does not create a context or claim FPS.
use physics_destruction_sim::{
    grid::Scene,
    sim::{Burst, Detail, Sandbox},
};
use std::{hint::black_box, time::Instant};

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--stress") {
        stress();
        return;
    }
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

// Keep display, texture work, screenshots and validation outside the timer.
// First five rows are ordinary Fine scenes, then a deliberately busy session.
fn stress() {
    println!("Fine detail, CPU only. Times in milliseconds, not rendered frames.");
    println!("scene,inputs,ticks,setup,edits,p50_tick,p95_tick,elapsed,peak_awake,lightweight,accounted_tiles");
    for (scene, repeat) in [
        (Scene::Wall, false),
        (Scene::Spire, false),
        (Scene::Balance, false),
        (Scene::Skyline, false),
        (Scene::Atrium, false),
        (Scene::Wall, true),
        (Scene::Balance, true),
    ] {
        let start = Instant::now();
        let mut game = Sandbox::with_detail(scene, Detail::Fine);
        let setup = ms(start);
        let steps = if repeat { 420 } else { 270 };
        let mut times = Vec::with_capacity(steps);
        let mut edits = 0.;
        let mut peak = 0;
        let run = Instant::now();
        for i in 0..steps {
            if repeat && i < 120 && i % 6 == 0 {
                game.example_with_burst(Burst::ALL[i / 6 % 4]);
            } else if !repeat && i == 0 {
                game.example_launch();
            }
            let before = game.stats.broken;
            let start = Instant::now();
            game.advance();
            let elapsed = ms(start);
            if before != game.stats.broken {
                edits += elapsed;
            }
            times.push(elapsed);
            peak = peak.max(game.stats.active);
        }
        let elapsed = ms(run);
        game.validate();
        let mut visible: usize = game.grid.render_boxes().iter().map(|b| b.count()).sum();
        game.for_rubble(|b, _, _| visible += b.count());
        assert_eq!(visible, game.stats.total);
        assert_eq!(game.stats.launches, if repeat { 20 } else { 1 });
        assert!(game.stats.broken > 0);
        times.sort_by(f64::total_cmp);
        println!(
            "{},{},{steps},{setup:.3},{edits:.3},{:.3},{:.3},{elapsed:.3},{peak},{},{visible}",
            scene.id(),
            game.stats.launches,
            times[steps / 2],
            times[steps * 95 / 100],
            game.stats.carried
        );
    }
}
