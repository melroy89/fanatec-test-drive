//! Shared render/collision stations. Weld the complete course before making a collider.
use crate::{LENGTH, Surface, Track, surface, world};
pub const STATIONS: usize = 960;
pub const BANDS: [(f64, f64); 8] = [
    (-16., -6.3),
    (-6.3, -5.5),
    (-5.5, -2.7),
    (-2.7, 0.),
    (0., 2.7),
    (2.7, 5.5),
    (5.5, 6.3),
    (6.3, 16.),
];
/// Open lanes need asphalt behind station zero to support the starting grid's rear axle.
pub fn road_stations(track: Track) -> std::ops::Range<i32> {
    let grid_start = if track.open_lane() {
        -(3. * STATIONS as f64 / LENGTH).ceil() as i32
    } else {
        0
    };
    grid_start..STATIONS as i32
}
pub fn height(t: Track, s: f64, x: f64) -> f64 {
    if x.abs() > 5.5 {
        0.035
    } else if surface(t, s, x) == Surface::Kerb {
        0.09
    } else {
        0.05
    }
}
pub fn vertex(t: Track, s: f64, x: f64, y: f64) -> [f64; 3] {
    let [a, b] = world(t, if !t.open_lane() && s == LENGTH { 0. } else { s }, x);
    [-a, y, b]
}
pub fn span(t: Track, a: f64, b: f64, left: f64, right: f64) -> [[f64; 3]; 4] {
    let y = height(t, (a + b) * 0.5, (left + right) * 0.5);
    [
        vertex(t, a, left, y),
        vertex(t, a, right, y),
        vertex(t, b, left, y),
        vertex(t, b, right, y),
    ]
}
#[derive(Default)]
pub struct RoadMesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}
impl RoadMesh {
    pub fn new(t: Track) -> Self {
        let mut mesh = Self::default();
        let mut welded = std::collections::BTreeMap::new();
        let mut quad = |v: [[f64; 3]; 4]| {
            let ids = v.map(|p| {
                let key = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
                *welded.entry(key).or_insert_with(|| {
                    let id = mesh.vertices.len() as u32;
                    mesh.vertices.push(p);
                    id
                })
            });
            mesh.triangles
                .extend([[ids[0], ids[1], ids[2]], [ids[1], ids[3], ids[2]]]);
        };
        let step = LENGTH / STATIONS as f64;
        for n in road_stations(t) {
            let a = n as f64 * step;
            let b = (n + 1) as f64 * step;
            for (l, r) in BANDS {
                quad(span(t, a, b, l, r));
                // Close longitudinal lips as well as lateral kerb faces.
                if n > road_stations(t).start || !t.open_lane() {
                    let before = height(t, a - step * 0.5, (l + r) * 0.5);
                    let after = height(t, a + step * 0.5, (l + r) * 0.5);
                    if before != after {
                        quad([
                            vertex(t, a, l, before),
                            vertex(t, a, r, before),
                            vertex(t, a, l, after),
                            vertex(t, a, r, after),
                        ]);
                    }
                }
            }
            // Vertical faces retain intentional kerb steps.
            for x in [-5.5, -2.7, 2.7, 5.5] {
                let yl = height(t, (a + b) * 0.5, x - 0.01);
                let yr = height(t, (a + b) * 0.5, x + 0.01);
                if yl != yr {
                    quad([
                        vertex(t, a, x, yl),
                        vertex(t, a, x, yr),
                        vertex(t, b, x, yl),
                        vertex(t, b, x, yr),
                    ]);
                }
            }
        }
        mesh
    }
}
pub fn rail_side(mid: f64) -> f64 {
    if (38.0..137.).contains(&mid) || (300.0..372.).contains(&mid) {
        -1.
    } else if (175.0..275.).contains(&mid) {
        1.
    } else {
        0.
    }
}

pub fn rail_mesh(track: Track, side: f64) -> RoadMesh {
    let step = LENGTH / STATIONS as f64;
    let mut verts = vec![];
    let mut tris = vec![];
    let quad = |tris: &mut Vec<[u32; 3]>, a, b, c, d| {
        tris.extend([[a, b, c], [b, d, c]]);
    };
    for n in 0..=STATIONS {
        let at = n as f64 * step;
        for x in [side * 7.5, side * 7.7] {
            for y in [0.35, 0.85] {
                verts.push(vertex(track, at, x, y));
            }
        }
        if n > 0 && rail_side(at - step * 0.5) == side {
            let a = ((n - 1) * 4) as u32;
            let b = a + 4;
            quad(&mut tris, a, a + 1, b, b + 1);
            quad(&mut tris, a + 3, a + 2, b + 3, b + 2);
            quad(&mut tris, a + 2, a, b + 2, b);
            quad(&mut tris, a + 1, a + 3, b + 1, b + 3);
            if rail_side(at - step * 1.5) != side {
                quad(&mut tris, a + 2, a + 3, a, a + 1);
            }
            if rail_side(at + step * 0.5) != side {
                quad(&mut tris, b, b + 1, b + 2, b + 3);
            }
        }
    }
    RoadMesh {
        vertices: verts,
        triangles: tris,
    }
}
