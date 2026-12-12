//! Scenic objects are placed once in track coordinates for graphics and physics.
use crate::{
    LENGTH, Track, direction,
    geometry::{STATIONS, vertex},
};

pub struct Tree {
    pub base: [f64; 3],
    pub height: f64,
    pub variant: usize,
    pub yaw: f64,
}
impl Tree {
    pub fn radius(&self) -> f64 {
        self.height * 0.016
    }
}

pub struct Block {
    pub center: [f64; 3],
    pub size: [f64; 3],
    pub yaw: f64,
}
pub struct Fence {
    pub footing: Block,
}
pub const FENCE_HEIGHT: f64 = 2.8;
pub const HUT_SIZE: [f64; 3] = [2.4, 2.7, 2.0];

pub fn huts(t: Track) -> Vec<Block> {
    if t != Track::Circuit {
        return vec![];
    }
    [(72., -11.), (203., 11.), (324., -11.)]
        .into_iter()
        .map(|(s, x)| Block {
            center: vertex(t, s, x, HUT_SIZE[1] * 0.5),
            size: HUT_SIZE,
            yaw: -direction(t, s) + if x > 0. { 0. } else { std::f64::consts::PI },
        })
        .collect()
}

pub fn fences(t: Track) -> Vec<Fence> {
    if t != Track::Circuit {
        return vec![];
    }
    let mut spans = Vec::new();
    for (start, end, side) in [(42, 94, -1.), (190, 242, 1.), (308, 356, -1.)] {
        for s in (start..end).step_by(4) {
            let a = vertex(t, f64::from(s), side * 8.6, 0.);
            let b = vertex(t, f64::from(s + 4), side * 8.6, 0.);
            let dx = b[0] - a[0];
            let dz = b[2] - a[2];
            spans.push(Fence {
                footing: Block {
                    center: [(a[0] + b[0]) / 2., 0.36, (a[2] + b[2]) / 2.],
                    size: [0.40, 0.72, dx.hypot(dz)],
                    yaw: dx.atan2(dz),
                },
            });
        }
    }
    spans
}
pub fn guardrail_posts(t: Track, version: u32) -> impl Iterator<Item = Block> {
    (2..LENGTH as usize).step_by(4).filter_map(move |station| {
        let s = station as f64;
        let side = crate::geometry::rail_side(s);
        (side != 0.).then(|| Block {
            center: vertex(
                t,
                s,
                side * crate::geometry::rail_offsets(t, version)[1],
                0.40,
            ),
            size: [0.13, 0.8, 0.13],
            yaw: -direction(t, s),
        })
    })
}

pub const BRIDGE_STATION: f64 = 22.;
pub fn bridge_supports(t: Track) -> Vec<Block> {
    if t != Track::Circuit {
        return vec![];
    }
    let mut blocks = Vec::new();
    for x in [-8.4, 8.4] {
        for (height, size) in [(0.24, [0.90, 0.48, 1.30]), (3.54, [0.21, 6.12, 0.98])] {
            blocks.push(Block {
                center: vertex(t, BRIDGE_STATION, x, height),
                size,
                yaw: -direction(t, BRIDGE_STATION),
            });
        }
    }
    blocks
}

pub fn forest(t: Track) -> Vec<Tree> {
    let centre: Vec<_> = (0..=STATIONS)
        .step_by(4)
        .map(|i| vertex(t, i as f64 * LENGTH / STATIONS as f64, 0., 0.))
        .collect();
    let pit = vertex(t, 20., -13., 0.);
    let huts = huts(t);
    let mut rng = 2873_u32;
    let mut rand = || {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(rng >> 8) / 16777216.
    };
    let mut trees = Vec::new();
    let distance = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2);
    for n in 0..550 {
        let s = rand() * LENGTH;
        let side = if n % 2 == 0 { 1. } else { -1. };
        let base = vertex(t, s, side * (13. + rand() * 105.), 0.);
        if centre.iter().any(|&p| distance(p, base) < 144.) || distance(pit, base) < 400. {
            continue;
        }
        let height = 8. + rand() * 14.;
        if huts.iter().any(|h| distance(h.center, base) < 25.) {
            continue;
        }
        trees.push(Tree {
            base,
            height,
            variant: n % 3,
            yaw: n as f64 * 2.399963,
        });
    }
    trees
}
