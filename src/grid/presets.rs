//! Fictional block sets. Dimensions are counts of cells, not physical units.
use super::Grid;
use glam::ivec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Atrium,
    Span,
    Wall,
    District,
    Tower,
    Spire,
    Skybridges,
    Skyline,
    Aqueduct,
    Hangar,
    Rotunda,
    Balance,
}

impl Scene {
    pub const ALL: [Self; 12] = [
        Self::Atrium,
        Self::Span,
        Self::Wall,
        Self::District,
        Self::Tower,
        Self::Spire,
        Self::Skybridges,
        Self::Skyline,
        Self::Aqueduct,
        Self::Hangar,
        Self::Rotunda,
        Self::Balance,
    ];

    pub fn name(self) -> &'static str {
        self.meta().0
    }
    pub fn id(self) -> &'static str {
        self.meta().1
    }

    fn meta(self) -> (&'static str, &'static str) {
        match self {
            Self::Atrium => ("Atrium", "atrium"),
            Self::Span => ("Viaduct", "viaduct"),
            Self::Wall => ("Screen wall", "wall"),
            Self::District => ("Terraces", "terraces"),
            Self::Tower => ("North tower", "tower"),
            Self::Spire => ("The spire", "spire"),
            Self::Skybridges => ("Skybridges", "skybridges"),
            Self::Skyline => ("City Skyline", "skyline"),
            Self::Aqueduct => ("Aqueduct", "aqueduct"),
            Self::Hangar => ("Vaulted hall", "hall"),
            Self::Rotunda => ("Rotunda", "rotunda"),
            Self::Balance => ("Balance", "balance"),
        }
    }

    pub fn parse(arg: &str) -> Option<Self> {
        let index = arg.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        Self::ALL
            .into_iter()
            .enumerate()
            .find(|&(i, scene)| index == Some(i) || arg.eq_ignore_ascii_case(scene.id()))
            .map(|(_, s)| s)
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|&s| s == self)
            .expect("scene in catalogue")
    }

    pub fn offset(self, delta: isize) -> Self {
        let n = Self::ALL.len() as isize;
        Self::ALL[(self.index() as isize + delta.rem_euclid(n)).rem_euclid(n) as usize]
    }

    pub fn build(self) -> Grid {
        match self {
            Self::Tower => {
                let mut g = Grid::new(ivec3(67, 258, 40), 12);
                tower(&mut g, [33, 20], [7, 4], 31, Facade::Fins);
                g
            }
            Self::Spire => {
                let mut g = Grid::new(ivec3(76, 305, 76), 12);
                tower(&mut g, [38, 38], [8, 8], 36, Facade::Setbacks);
                g
            }
            Self::Skybridges => skybridges(),
            Self::Skyline => skyline(),
            Self::Aqueduct => aqueduct(),
            Self::Hangar => hall(),
            Self::Rotunda => rotunda(),
            Self::Balance => balance(),
            Self::Atrium => frame(5, 3, 4, false),
            Self::District => frame(9, 6, 8, true),
            Self::Span => {
                let mut g = Grid::new(ivec3(116, 29, 17), 12);
                for x in (3..=108).step_by(21) {
                    g.fill([x, 0, 2], [5, 3, 13], 2);
                    for z in [3, 10] {
                        g.fill([x, 3, z], [5, 17, 4], 1);
                    }
                    g.fill([x - 1, 17, 2], [7, 3, 13], 1);
                    g.fill([x - 3, 20, 1], [11, 2, 15], 2);
                }
                g.fill([0, 22, 0], [116, 3, 17], 1);
                g.fill([0, 25, 0], [116, 1, 17], 2);
                for z in [0, 16] {
                    for x in (0..116).step_by(5) {
                        g.fill([x, 26, z], [1, 2, 1], 1);
                    }
                    g.fill([0, 28, z], [116, 1, 1], 1);
                }
                g
            }
            Self::Wall => {
                let mut g = Grid::new(ivec3(59, 30, 11), 8);
                g.fill([0, 0, 3], [59, 29, 4], 1);
                for x in (0..=56).step_by(14) {
                    g.fill([x, 0, 0], [3, 5, 11], 2);
                    g.fill([x, 5, 1], [3, 23, 9], 1);
                }
                g.fill([0, 28, 2], [59, 2, 6], 2);
                g
            }
        }
    }
}

// Each storey has open bays, corner piers and a recessed edge beam.
fn frame(bays: i32, depth: i32, floors: i32, stepped: bool) -> Grid {
    let width = 13 * bays + 6;
    let length = 13 * depth + 6;
    let mut g = Grid::new(ivec3(width, floors * 11 + 2, length), 11);
    for floor in 0..floors {
        let y = floor * 11;
        let cut = if stepped { floor / 2 } else { 0 };
        let front = if stepped { floor / 3 } else { 0 };
        let left = cut * 13;
        let run = width - left;
        let reach = length - front * 13;
        for i in cut..=bays {
            for j in 0..=depth - front {
                g.fill([i * 13 + 1, y, j * 13 + 1], [4, 9, 4], 1);
            }
        }
        for z in [1, reach - 4] {
            g.fill([left + 1, y + 8, z], [run - 2, 1, 3], 2);
        }
        for x in [left + 1, width - 4] {
            g.fill([x, y + 8, 1], [3, 1, reach - 2], 2);
        }
        g.fill([left, y + 9, 0], [run, 2, reach], 1);
        if floor == floors - 1 {
            for z in [0, reach - 1] {
                g.fill([left, y + 11, z], [run, 2, 1], 1);
            }
            for x in [left, width - 1] {
                g.fill([x, y + 11, 0], [1, 2, reach], 1);
            }
        }
    }
    g
}

// Narrow, dark strips represent opaque facade modules. They are real cells:
// removing a panel leaves a hole rather than an image painted over a gap.
const CLADDING: u8 = 5;

#[derive(Clone, Copy, PartialEq)]
enum Facade {
    Fins,
    Setbacks,
    Bands,
    Curtain,
    Open,
}

fn tower(g: &mut Grid, [cx, cz]: [i32; 2], [bays, depth]: [i32; 2], levels: i32, skin: Facade) {
    let footprint = |floor: i32| {
        let cut = match skin {
            Facade::Setbacks => floor * (bays.min(depth) / 2) / levels,
            _ => 0,
        };
        let (nx, nz) = (bays - 2 * cut, depth - 2 * cut);
        let (w, d) = (nx * 9 + 4, nz * 9 + 4);
        let (x, z) = (cx - w / 2, cz - d / 2);
        (x, z, w, d, nx, nz)
    };
    for floor in 0..levels {
        let (x, z, w, d, nx, nz) = footprint(floor);
        let y = floor * 8;
        if skin != Facade::Open && floor > 0 {
            for a in [x + 2, x + w - 3] {
                g.fill([a, y, z + 2], [1, 6, d - 4], CLADDING);
            }
            for a in [z + 2, z + d - 3] {
                g.fill([x + 2, y, a], [w - 4, 6, 1], CLADDING);
            }
        }
        let belt = match skin {
            Facade::Bands if floor % 5 != 0 => 2,
            Facade::Fins if floor % 6 == 0 => 2,
            _ => 1,
        };
        g.fill([x, y + 6, z], [w, 2, d], belt);
        for i in 0..=nx {
            for j in 0..=nz {
                let a = x + 1 + 9 * i;
                let b = z + 1 + 9 * j;
                let rim = i == 0 || j == 0 || i == nx || j == nz;
                let rib = rim && skin == Facade::Fins;
                g.fill(
                    [a, y, b],
                    [2, if rib { 8 } else { 6 }, 2],
                    if rim && skin == Facade::Bands { 2 } else { 1 },
                );
                if rib {
                    if i == 0 || i == nx {
                        g.fill([if i == 0 { x } else { x + w - 1 }, y, b], [1, 8, 2], 1);
                    }
                    if j == 0 || j == nz {
                        g.fill([a, y, if j == 0 { z } else { z + d - 1 }], [2, 8, 1], 1);
                    }
                }
            }
        }
        if skin == Facade::Curtain && floor > 0 {
            // Continuous strips across the outer faces distinguish the
            // horizontal courses from the deeper vertical reveals next door.
            for a in [x, x + w - 1] {
                g.fill([a, y, z], [1, 6, d], CLADDING);
            }
            for a in [z, z + d - 1] {
                g.fill([x, y, a], [w, 6, 1], CLADDING);
            }
        }
    }
    let (x, z, w, d, _, _) = footprint(levels - 1);
    let top = 8 * levels;
    for a in [x, x + w - 1] {
        g.fill([a, top, z], [1, 2, d], 1);
    }
    for a in [z, z + d - 1] {
        g.fill([x, top, a], [w, 2, 1], 1);
    }
    match skin {
        Facade::Setbacks => {
            g.fill([cx - 6, top, cz - 6], [12, 6, 12], 2);
            g.fill([cx - 3, top + 6, cz - 3], [6, 6, 6], 1);
            g.fill([cx - 1, top + 12, cz - 1], [2, 5, 2], 2);
        }
        Facade::Fins => {
            g.fill([cx - 9, top, cz - 6], [18, 8, 12], 2);
            g.fill([cx - 10, top + 8, cz - 7], [20, 2, 14], 1);
        }
        Facade::Bands | Facade::Open | Facade::Curtain => {
            g.fill([cx - 6, top, cz - 4], [12, 4, 8], 2);
        }
    }
}

fn skybridges() -> Grid {
    let mut g = Grid::new(ivec3(143, 236, 40), 35);
    // The galleries do not make these two towers a single balancing unit.
    let half = g.dim.x as usize / 2;
    g.zones = vec![
        [0, half, 0, g.dim.z as usize],
        [half, g.dim.x as usize, 0, g.dim.z as usize],
    ];
    tower(&mut g, [24, 20], [5, 4], 29, Facade::Bands);
    tower(&mut g, [118, 20], [5, 4], 24, Facade::Fins);
    // Two open galleries, each consisting of a floor, a roof and posts.
    for y in [78, 158] {
        for dy in [0, 9] {
            g.fill([49, y + dy, 12], [45, 2, 16], 1);
        }
        for z in [12, 26] {
            for x in (49..=89).step_by(8) {
                g.fill([x, y + 2, z], [3, 7, 2], 2);
            }
            g.fill([49, y + 2, z], [45, 1, 2], 2);
        }
    }
    g
}

fn skyline() -> Grid {
    // An abstract toy-block district, not a model of buildings. Every
    // pile is solid geometry with a different stepped silhouette.
    let mut g = Grid::new(ivec3(216, 369, 190), 12);
    // Each rectangle below is one visually distinct stack. Values are
    // block counts, never measurements or architectural parameters.
    // Each row groups independent stacks in a small rendering lot.
    let lots: [&[[i32; 7]]; 9] = [
        &[[3, 5, 37, 30, 301, 5, 0], [48, 32, 11, 12, 357, 1, 1]],
        &[[4, 7, 38, 29, 336, 1, 2], [51, 38, 12, 16, 280, 5, 0]],
        &[[4, 9, 17, 17, 346, 5, 1], [36, 25, 24, 27, 237, 2, 2]],
        &[[4, 4, 40, 31, 290, 2, 1], [49, 34, 10, 14, 342, 5, 2]],
        &[[2, 8, 44, 35, 325, 5, 2], [52, 34, 11, 11, 365, 1, 0]],
        &[[4, 10, 36, 27, 310, 1, 0], [48, 36, 12, 12, 324, 5, 1]],
        &[[3, 3, 18, 19, 259, 5, 0], [34, 28, 24, 24, 126, 2, 2]],
        &[[3, 31, 32, 25, 205, 2, 2], [45, 4, 12, 13, 294, 5, 1]],
        &[[4, 7, 37, 29, 273, 5, 1], [49, 35, 12, 12, 338, 1, 2]],
    ];
    for (i, stacks) in lots.into_iter().enumerate() {
        let width = stacks.iter().map(|v| v[0] + v[2]).max().unwrap();
        let depth = stacks.iter().map(|v| v[1] + v[3]).max().unwrap();
        let height = stacks.iter().map(|v| v[4]).max().unwrap();
        let mut lot = Grid::new(ivec3(width, height, depth), g.span);
        // Each tower in a lot balances independently so an intact neighbor
        // cannot hold up a hollowed-out adjacent spire.
        lot.zones = stacks
            .iter()
            .map(|&[x, z, w, d, ..]| [x as usize, (x + w) as usize, z as usize, (z + d) as usize])
            .collect();
        for &[x, z, w, d, h, tone, form] in stacks {
            let inset = if w > 24 { 4 } else { 1 };
            let cap = if form == 0 { h / 7 } else { h / 10 };
            let shoulder = if form == 2 { h / 5 } else { h / 8 };
            let base = h - cap - shoulder;
            let trim = if tone == 5 { 2 } else { 5 };
            lot.fill([x, 0, z], [w, base, d], tone as u8);
            lot.fill(
                [x + inset, base, z + inset],
                [w - 2 * inset, shoulder, d - 2 * inset],
                tone as u8,
            );
            let offset = if form == 1 { 0 } else { inset };
            lot.fill(
                [x + 2 * inset + offset, base + shoulder, z + 2 * inset],
                [w - 4 * inset - offset, cap, d - 4 * inset],
                trim,
            );
        }
        g.add_lot(ivec3(i as i32 % 3 * 72, 0, i as i32 / 3 * 64), lot);
    }
    g
}

#[cfg(test)]
mod block_city_tests {
    use super::*;
    #[test]
    fn block_city_geometry_has_tall_wide_and_skinny_shapes_with_a_bounded_footprint() {
        let grid = Scene::Skyline.build();
        assert_eq!(grid.group_count(), 9);
        assert!(grid.cells().len() < 16 * 1024 * 1024);
        assert!(
            grid.lots
                .iter()
                .map(|l| l.grid.cells().len())
                .sum::<usize>()
                < 12 * 1024 * 1024
        );
        let mut occupied = 0;
        let mut wide = 0;
        let mut needles = 0;
        let mut short = 0;
        for (i, lot) in grid.lots.iter().enumerate() {
            assert_eq!(lot.base, ivec3(i as i32 % 3 * 72, 0, i as i32 / 3 * 64));
            let floor = &lot.grid.cells()[..(lot.grid.dim.x * lot.grid.dim.z) as usize];
            for z in 0..lot.grid.dim.z {
                for x in 0..lot.grid.dim.x {
                    let cell = |x, z| lot.grid.get(ivec3(x, 0, z));
                    if cell(x, z) == 0 || cell(x - 1, z) != 0 || cell(x, z - 1) != 0 {
                        continue;
                    }
                    let w = (x..lot.grid.dim.x).take_while(|&j| cell(j, z) != 0).count();
                    let d = (z..lot.grid.dim.z).take_while(|&j| cell(x, j) != 0).count();
                    let height = (0..lot.grid.dim.y)
                        .rev()
                        .find(|&y| {
                            (x..x + w as i32).any(|i| {
                                (z..z + d as i32).any(|j| lot.grid.get(ivec3(i, y, j)) != 0)
                            })
                        })
                        .unwrap()
                        + 1;
                    if w >= 32 && height >= 260 {
                        wide += 1;
                    }
                    if w <= 18 && height >= 270 {
                        needles += 1;
                    }
                    if height < 160 {
                        short += 1;
                    }
                }
            }
            occupied += floor.iter().filter(|&&b| b != 0).count();
        }
        let total = grid.count();
        let boxes = grid.render_boxes();
        let volume = boxes.iter().map(|b| b.count()).sum::<usize>();
        assert_eq!(volume, total);
        assert!(total > 1_000_000 && total < 3_000_000);
        assert!(occupied > 4_000);
        assert!(
            wide >= 6 && needles >= 8 && short <= 2,
            "{wide} wide {needles} skinny {short} short"
        );
        eprintln!("{wide} wide, {needles} skinny, {short} short, {total} standard blocks, {} render boxes",boxes.len());
    }
}

fn aqueduct() -> Grid {
    let mut g = Grid::new(ivec3(225, 85, 21), 24);
    for (base, bays, pitch, pier, spring, rise, height, inset) in
        [(0, 6, 36, 4, 27, 17, 50, 2), (50, 12, 18, 2, 15, 9, 29, 4)]
    {
        for x in 0..225 {
            let d = (x - 4_i32).rem_euclid(pitch);
            let edge = d.min(pitch - d);
            let (h, cap) = if edge <= pier {
                (0, if base == 0 { 4 } else { 2 })
            } else {
                let t = (pitch / 2 - edge) as f32 / (pitch / 2 - pier) as f32;
                (
                    spring + (rise as f32 * (1. - t * t).sqrt()).round() as i32,
                    3,
                )
            };
            g.fill([x, base + h, inset], [1, height - h, 21 - 2 * inset], 1);
            g.fill([x, base + h, inset - 1], [1, cap, 23 - 2 * inset], 2);
        }
        for i in 0..=bays {
            let x = 4 + i * pitch;
            g.fill(
                [x - pier, base + spring - 3, inset - 1],
                [2 * pier + 1, 3, 23 - 2 * inset],
                2,
            );
        }
        g.fill(
            [0, base + height - 3, inset - 2],
            [225, 3, 25 - 2 * inset],
            2,
        );
    }
    for z in [2, 17] {
        g.fill([0, 79, z], [225, 6, 2], 1);
    }
    g
}

fn hall() -> Grid {
    let mut g = Grid::new(ivec3(129, 75, 115), 79);
    for z in (0..=110).step_by(22) {
        for x in [0, 121] {
            g.fill([x, 0, z], [8, 36, 5], 1);
            g.fill([x, 0, z], [8, 5, 5], 2);
        }
    }
    for x in [0, 121] {
        g.fill([x, 32, 0], [8, 5, 115], 2);
    }
    // Successive roof courses overlap at their steps. A few deeper bands
    // define the ends and individual ribs of the large barrel vault.
    for x in 0..129 {
        let t = (x - 64) as f32 / 67.;
        let h = 35 + ((1. - t * t).sqrt() * 43. - 12.).round() as i32;
        g.fill([x, h, 1], [1, 4, 113], 1);
        for z in (0..=110).step_by(22) {
            g.fill([x, h - 2, z], [1, 9, 5], 2);
        }
    }
    g
}

fn rotunda() -> Grid {
    let mut g = Grid::new(ivec3(141, 65, 141), 16);
    for x in -70..=70 {
        for z in -70..=70 {
            let r = ((x * x + z * z) as f32).sqrt();
            if !(43.0..=70.0).contains(&r) {
                continue;
            }
            let angle = (z as f32).atan2(x as f32);
            let bay = (angle * 14.).cos() > 0.62;
            for n in 0..5 {
                let y = n * 12;
                let x = x + 70;
                let z = z + 70;
                if bay && ((45.0..=51.).contains(&r) || (62.0..=68.).contains(&r)) {
                    g.fill([x, y, z], [1, 10, 1], 1);
                }
                g.fill(
                    [x, y + 10, z],
                    [1, 2, 1],
                    if n == 0 || n == 4 { 2 } else { 1 },
                );
                if n == 4 && (r < 45. || r > 68.) {
                    g.fill([x, 60, z], [1, 5, 1], 1);
                }
            }
        }
    }
    g
}

fn balance() -> Grid {
    let mut g = Grid::new(ivec3(45, 101, 45), 29);
    g.fill([12, 0, 12], [21, 4, 21], 2);
    g.fill([18, 4, 18], [9, 5, 9], 1);
    g.fill([21, 9, 21], [3, 11, 3], 2);
    for level in 0..9 {
        let y = level * 9 + 20;
        if level % 2 == 0 {
            g.fill([0, y, 15], [45, 6, 15], 1);
        } else {
            g.fill([15, y, 0], [15, 6, 45], 1);
        }
        g.fill([16, y + 6, 16], [13, 3, 13], 2);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_unique_and_cyclic() {
        for (i, s) in Scene::ALL.iter().copied().enumerate() {
            assert_eq!(Scene::parse(s.id()), Some(s));
            assert_eq!(Scene::parse(&(i + 1).to_string()), Some(s));
            assert_eq!(s.offset(1).offset(-1), s);
            assert_eq!(s.index(), i);
        }
        assert_eq!(Scene::Atrium.offset(-1), Scene::Balance);
        assert_eq!(Scene::parse("0"), None);
        assert_eq!(Scene::parse("13"), None);
        assert_eq!(Scene::parse(""), None);
    }
}
