use physics_destruction_sim::grid::Scene;

fn main() {
    // Preset validation is useful without a display or GPU.
    for scene in Scene::ALL {
        let grid = scene.build();
        let boxes = grid.anchored_boxes();
        let blocks: usize = boxes.iter().map(|b| b.count()).sum();
        assert_eq!(blocks, grid.count());
        println!(
            "{}: {blocks} blocks, {} collider boxes",
            scene.name(),
            boxes.len()
        );
    }
}
