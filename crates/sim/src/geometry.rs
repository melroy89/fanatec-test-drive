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
pub struct BrakingBoard {
    pub face: [f64; 3],
    pub post: [f64; 3],
    pub yaw: f64,
    pub stripes: usize,
    pub scale: f64,
}

pub const BOARD_SIZE: [f64; 3] = [1.3, 0.8, 0.13];
pub const POST_SIZE: [f64; 3] = [0.12, 1.6, 0.12];

pub fn braking_boards(track: Track) -> impl Iterator<Item = BrakingBoard> {
    let (offset, scale) = if track == Track::Circuit {
        (8.5, 0.8)
    } else {
        (6.4, 1.)
    };
    let braking_point = if track == Track::Classic {
        48.
    } else if track == Track::ClubOval {
        crate::CLASSIC_STRAIGHT
    } else if track == Track::Handling {
        142. + 32. * std::f64::consts::PI
    } else {
        435.
    };
    [(45., 3), (30., 2), (15., 1)]
        .into_iter()
        .flat_map(move |(distance, stripes)| {
            let at = braking_point - distance;
            [-offset, offset].into_iter().map(move |x| BrakingBoard {
                face: vertex(track, at, x, 1.3 * scale),
                post: vertex(track, at, x, 0.7 * scale),
                yaw: -crate::direction(track, at),
                stripes,
                scale,
            })
        })
}

/// World origin and yaw of the pit garage asset and its collision geometry.
pub fn garage_pose(track: Track) -> ([f64; 3], f64) {
    (
        vertex(track, 20., -13., 0.),
        -crate::direction(track, 20.) - std::f64::consts::FRAC_PI_2,
    )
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
/// Sample rounded stone courses on the existing ribbon, fading flush at its edges.
pub fn cobble_quads(
    t: Track,
    a: f64,
    b: f64,
    l: f64,
    r: f64,
    mut emit: impl FnMut([[f64; 3]; 4], [[f64; 2]; 4]),
) {
    let corners = span(t, a, b, l, r);
    let sample = |i: usize, j: usize| {
        let u = i as f64 / 4.;
        let v = j as f64 / 8.;
        let station = a + (b - a) * u;
        let x = l + (r - l) * v;
        let edge = ((station.rem_euclid(LENGTH) - 120.5)
            .min(179.5 - station.rem_euclid(LENGTH))
            .min(5.5 - x.abs())
            * 3.)
            .clamp(0., 1.);
        let phase = std::f64::consts::TAU * (station / 0.49 + 0.31 * (x * 3.1).sin());
        let relief = edge * (0.00175 * phase.cos() + 0.00075 * (station * 7.9 + x * 3.6).cos());
        let mut p = std::array::from_fn(|k| {
            (corners[0][k] * (1. - v) + corners[1][k] * v) * (1. - u)
                + (corners[2][k] * (1. - v) + corners[3][k] * v) * u
        });
        p[1] += relief;
        (p, [u, v])
    };
    for i in 0..4 {
        for j in 0..8 {
            let q = [
                sample(i, j),
                sample(i, j + 1),
                sample(i + 1, j),
                sample(i + 1, j + 1),
            ];
            emit(q.map(|q| q.0), q.map(|q| q.1));
        }
    }
}
/// The painted strip rises from a flush inner bevel onto asymmetric ribs.
pub fn kerb_quads(
    t: Track,
    a: f64,
    b: f64,
    l: f64,
    r: f64,
    mut emit: impl FnMut([[f64; 3]; 4], [[f64; 2]; 4]),
) {
    let offsets = [0., 0.30, r - l - 0.30, r - l];
    let sample = |u: f64, offset: f64| {
        let at = a + (b - a) * u;
        let x = l + offset;
        let across = ((x.abs() - 2.7) / 0.30)
            .min((5.5 - x.abs()) / 0.30)
            .clamp(0., 1.);
        let ends = ((at - 240.) / 0.5).min((300. - at) / 0.5).clamp(0., 1.);
        let ridge = if u <= 0.75 { u / 0.75 } else { (1. - u) / 0.25 };
        (
            vertex(t, at, x, 0.05 + ends * across * (0.024 + 0.016 * ridge)),
            [u, offset / (r - l)],
        )
    };
    for along in [0., 0.75, 1.].windows(2) {
        for width in offsets.windows(2) {
            let q = [
                sample(along[0], width[0]),
                sample(along[0], width[1]),
                sample(along[1], width[0]),
                sample(along[1], width[1]),
            ];
            emit(q.map(|q| q.0), q.map(|q| q.1));
        }
    }
}
impl RoadMesh {
    pub fn new(t: Track) -> Self {
        Self::with_version(t, crate::physics::GEOMETRY_VERSION)
    }
    pub fn with_version(t: Track, version: u32) -> Self {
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
                if version >= 4 && surface(t, (a + b) * 0.5, (l + r) * 0.5) == Surface::Kerb {
                    kerb_quads(t, a, b, l, r, |q, _| quad(q));
                } else if version >= 3
                    && surface(t, (a + b) * 0.5, (l + r) * 0.5) == Surface::Cobbles
                {
                    cobble_quads(t, a, b, l, r, |q, _| quad(q));
                } else {
                    quad(span(t, a, b, l, r));
                }
                // Close longitudinal lips as well as lateral kerb faces.
                if n > road_stations(t).start || !t.open_lane() {
                    let before = height(t, a - step * 0.5, (l + r) * 0.5);
                    let after = height(t, a + step * 0.5, (l + r) * 0.5);
                    if before != after && !(version >= 4 && (before == 0.09 || after == 0.09)) {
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
                let yl = if version >= 4 && yl == 0.09 { 0.05 } else { yl };
                let yr = if version >= 4 && yr == 0.09 { 0.05 } else { yr };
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

pub(crate) fn alpine_rails(track: Track, version: u32) -> bool {
    track == Track::Circuit && version >= 9
}

pub(crate) fn rail_offsets(track: Track, version: u32) -> [f64; 2] {
    if track == Track::Circuit && version >= 10 {
        // Keep 45 cm of shoulder beyond the asphalt.
        [5.95, 6.15]
    } else if alpine_rails(track, version) {
        [6.35, 6.55]
    } else {
        [7.5, 7.7]
    }
}

pub fn rail_mesh(track: Track, side: f64, version: u32) -> RoadMesh {
    let bottom = if track == Track::Circuit && version >= 10 {
        0.09
    } else {
        0.35
    };
    let offsets = rail_offsets(track, version).map(|x| side * x);
    let step = LENGTH / STATIONS as f64;
    let mut verts = vec![];
    let mut tris = vec![];
    let quad = |tris: &mut Vec<[u32; 3]>, a, b, c, d| {
        tris.extend([[a, b, c], [b, d, c]]);
    };
    for n in 0..=STATIONS {
        let at = n as f64 * step;
        for x in offsets {
            for y in [bottom, 0.85] {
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
