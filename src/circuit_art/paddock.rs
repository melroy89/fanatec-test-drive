//! Architectural detail in the local coordinates of the authored buildings.
//! Bay lines sit on the apron. All permanent supports reuse the original footprint.
use super::*;
use bevy::math::{Vec3 as V, vec3};
use drive_sim::scenery;

const ALLOY: V = vec3(0.35, 0.40, 0.44);
const GRAPHITE: V = vec3(0.027, 0.037, 0.05);
const DARK: V = vec3(0.007, 0.011, 0.014);
const PAINT: V = vec3(0.72, 0.74, 0.69);
const YELLOW: V = vec3(0.94, 0.55, 0.016);

// Regions of the sign sheet in art/circuit.svg.
#[derive(Clone, Copy)]
enum Print {
    Bridge,
    Alpine,
    Turn,
    Drive,
    Pit,
    Operations,
    Peak,
    Arrow,
}

fn print(sheet: &mut Batch, at: V, right: V, up: V, graphic: Print, flip: bool) {
    let [x, y, w] = match graphic {
        Print::Bridge => [0., 0., 1.],
        Print::Alpine => [0., 0.25, 0.5],
        Print::Turn => [0.5, 0.25, 0.5],
        Print::Drive => [0., 0.50, 0.5],
        Print::Pit => [0.5, 0.50, 0.5],
        Print::Operations => [0., 0.75, 0.5],
        Print::Peak => [0.5, 0.75, 0.25],
        Print::Arrow => [0.75, 0.75, 0.25],
    };
    let (a, b) = (right * 0.5, up * 0.5);
    let (l, r) = (x + 0.002, x + w - 0.002);
    let (l, r) = if flip { (r, l) } else { (l, r) };
    sheet.face(
        [at - a - b, at + a - b, at - a + b, at + a + b],
        V::ONE,
        [l, y + 0.004, r, y + 0.246],
    );
}

struct Trim {
    metal: Handle<StandardMaterial>,
    signs: Handle<StandardMaterial>,
    lamps: Handle<StandardMaterial>,
}

pub(super) fn detail(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    assets: &AssetServer,
    t: Track,
    version: u32,
) {
    let trim = Trim {
        metal: mats.add(StandardMaterial {
            metallic: 0.31,
            perceptual_roughness: 0.54,
            ..default()
        }),
        signs: mats.add(StandardMaterial {
            base_color_texture: Some(repeat(assets, "alpine/circuit.ktx2", false)),
            perceptual_roughness: 0.83,
            reflectance: 0.09,
            ..default()
        }),
        lamps: mats.add(StandardMaterial {
            emissive: LinearRgba::rgb(5., 5.6, 6.),
            ..default()
        }),
    };
    pits(c, meshes, &trim, t);
    if t == Track::Circuit {
        bridge(c, meshes, mats, &trim);
    }
    if version >= 5 {
        signs(c, meshes, &trim, t, version);
    }
}

fn bridge(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    trim: &Trim,
) {
    let station = scenery::BRIDGE_STATION;
    let pose = Transform::from_translation(pos(Track::Circuit, station, 0., 0.)).with_rotation(
        Quat::from_rotation_y(-drive_sim::direction(Track::Circuit, station) as f32),
    );
    let mut beam = Batch::default();
    let mut banner = Batch::default();
    let mut lamps = Batch::default();
    beam.block(vec3(0., 6.1, -0.57), vec3(12.88, 1.66, 0.14), GRAPHITE);
    print(
        &mut banner,
        vec3(0., 6.1, -0.645),
        -V::X * 12.78,
        V::Y * 1.56,
        Print::Bridge,
        false,
    );
    // Closed timing cabinets, optical heads and striped protection at both feet.
    for side in [-1., 1.] {
        let x = 8.4 * side;
        beam.block(vec3(x, 0.96, 0.), vec3(0.59, 0.96, 1.15), DARK);
        for j in 0..3 {
            beam.block(
                vec3(x, 0.58 + j as f32 * 0.32, 0.),
                vec3(0.60, 0.135, 1.16),
                YELLOW,
            );
        }
        beam.block(vec3(x, 2.38, -0.50), vec3(0.52, 0.76, 0.18), GRAPHITE);
        beam.block(vec3(x, 2.42, -0.61), vec3(0.27, 0.26, 0.16), DARK);
        beam.block(vec3(x, 2.67, -0.65), vec3(0.49, 0.055, 0.26), ALLOY);
        beam.block(vec3(5.62 * side, 5.21, -0.51), vec3(1.38, 0.15, 0.31), DARK);
        lamps.panel(
            vec3(5.62 * side, 5.128, -0.51),
            V::X * 1.2,
            V::Z * 0.15,
            V::ONE,
        );
    }
    // Recessed red lenses and illuminated green lamps indicate the open track.
    let active = mats.add(StandardMaterial {
        base_color: Color::srgb(0.018, 0.44, 0.17),
        emissive: LinearRgba::rgb(0.014, 2.5, 0.39),
        perceptual_roughness: 0.26,
        ..default()
    });
    let mut green = Batch::default();
    beam.block(vec3(0., 4.89, -0.41), vec3(2.17, 0.12, 0.19), ALLOY);
    for i in -2..=2 {
        let x = i as f32 * 0.43;
        beam.block(vec3(x, 4.92, -0.52), vec3(0.37, 0.72, 0.24), GRAPHITE);
        beam.block(vec3(x, 4.92, -0.646), vec3(0.346, 0.695, 0.024), DARK);
        for (h, lit) in [(5.07, false), (4.75, true)] {
            let centre = vec3(x, h, -0.675);
            let lens = if lit { &mut green } else { &mut beam };
            let tint = if lit {
                V::ONE
            } else {
                vec3(0.10, 0.004, 0.005)
            };
            let arc = |i: i32| {
                let (s, c) = (std::f32::consts::TAU * i as f32 / 24.).sin_cos();
                vec3(c, s, 0.)
            };
            let base = lens.positions.len() as u32;
            lens.vertex(centre, -V::Z, [0., 0.], tint);
            for j in 0..24 {
                let dir = arc(j);
                lens.vertex(centre + dir * 0.119, dir * 0.38 - V::Z, [0., 0.], tint);
                let k = j as u32;
                lens.triangles
                    .extend([base, base + 1 + (k + 1) % 24, base + 1 + k]);
            }
            // Projecting metal visor around the upper half of the lens.
            for j in 0..12 {
                let a = centre + arc(j) * 0.141;
                let b = centre + arc(j + 1) * 0.141;
                let lip = V::NEG_Z * 0.13;
                beam.face([a, a + lip, b, b + lip], GRAPHITE, [0., 0., 1., 1.]);
            }
        }
    }
    green.spawn(c, meshes, active, pose);
    beam.spawn(c, meshes, trim.metal.clone(), pose);
    banner.spawn(c, meshes, trim.signs.clone(), pose);
    lamps.spawn(c, meshes, trim.lamps.clone(), pose);
}

fn pits(c: &mut Commands, meshes: &mut Assets<Mesh>, trim: &Trim, t: Track) {
    let (p, yaw) = geometry::garage_pose(t);
    let pose = Transform::from_translation(V::from_array(p.map(|x| x as f32)))
        .with_rotation(Quat::from_rotation_y(yaw as f32));
    let mut body = Batch::default();
    let mut sheet = Batch::default();
    let mut lamps = Batch::default();
    // Ribbed cladding, a projecting lintel and a sunshade above the viewing gallery.
    for i in 0..30 {
        body.block(
            vec3(-11.89, 1.97, -3.04 + i as f32 * 0.19),
            vec3(0.045, 3.54, 0.041),
            GRAPHITE,
        );
    }
    body.block(vec3(-11.94, 2., -0.20), vec3(0.07, 1.33, 4.99), GRAPHITE);
    print(
        &mut sheet,
        vec3(-11.983, 2., -0.20),
        V::Z * 4.9,
        V::Y * 1.23,
        Print::Operations,
        false,
    );
    body.block(vec3(0., 6.12, 2.35), vec3(20.3, 0.12, 1.2), GRAPHITE);
    body.block(vec3(0., 4.33, 2.27), vec3(20.3, 0.12, 0.79), DARK);
    for i in -10..=10 {
        body.block(
            vec3(i as f32, 5.23, 2.11),
            vec3(0.055, 1.70, 0.32),
            GRAPHITE,
        );
    }
    for i in -2..=2 {
        let x = i as f32 * 4.45;
        // Narrow louvres and tinted inspection windows run across each shutter.
        for j in 0..4 {
            let at = x + (j as f32 - 1.5) * 0.82;
            body.block(vec3(at, 2.24, 2.832), vec3(0.73, 0.32, 0.042), DARK);
            body.block(
                vec3(at, 2.25, 2.858),
                vec3(0.66, 0.25, 0.02),
                vec3(0.027, 0.075, 0.10),
            );
        }
        body.block(vec3(x, 0.31, 2.83), vec3(3.96, 0.12, 0.07), DARK);
        body.block(vec3(x, 3.56, 3.67), vec3(3.60, 0.10, 0.21), DARK);
        lamps.block(vec3(x, 3.51, 3.70), vec3(3.26, 0.033, 0.13), PAINT);
        for side in [-1., 1.] {
            body.block(
                vec3(x + side * 2.08, 1.62, 2.88),
                vec3(0.11, 2.83, 0.16),
                GRAPHITE,
            );
            body.panel(
                vec3(x + side * 1.91, 0.043, 4.29),
                V::X * 0.085,
                -V::Z * 1.78,
                PAINT,
            );
        }
        body.panel(vec3(x, 0.043, 5.16), V::X * 3.90, -V::Z * 0.09, YELLOW);
    }
    // Hatch the ends of the pit lane and keep the painted borders inside the apron.
    body.panel(vec3(0., 0.043, 6.52), V::X * 28.5, -V::Z * 0.12, PAINT);
    for i in -16..=16 {
        let x = i as f32 * 0.84;
        let p = vec3(x, 0.043, 5.91);
        body.panel(p, V::X * 0.10, vec3(-0.49, 0., -0.89), YELLOW);
    }
    for side in [-1., 1.] {
        let x = side * 10.90;
        body.block(vec3(x, 4.69, 3.01), vec3(1.62, 1.06, 0.23), GRAPHITE);
        print(
            &mut sheet,
            vec3(x, 4.69, 3.133),
            V::X * 1.55,
            V::Y * 0.775,
            Print::Peak,
            false,
        );
    }
    print(
        &mut sheet,
        vec3(-7.12, 3.79, 4.58),
        V::X * 2.49,
        V::Y * 0.53,
        Print::Pit,
        false,
    );
    body.spawn(c, meshes, trim.metal.clone(), pose);
    sheet.spawn(c, meshes, trim.signs.clone(), pose);
    lamps.spawn(c, meshes, trim.lamps.clone(), pose);
}

fn signs(c: &mut Commands, meshes: &mut Assets<Mesh>, trim: &Trim, t: Track, version: u32) {
    let mut sheet = Batch::default();
    let mut supports = Batch::default();
    let stations: Vec<_> = (0..geometry::STATIONS)
        .map(|i| {
            let s = i as f64 * LENGTH / geometry::STATIONS as f64;
            (s, pos(t, s, 0., 0.))
        })
        .collect();
    let nearest = |p: V| {
        *stations
            .iter()
            .min_by(|(_, a), (_, b)| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
            .unwrap()
    };
    for (i, fence) in scenery::fences(t).into_iter().enumerate() {
        let foot = fence.footing;
        let midpoint = V::from_array(foot.center.map(|x| x as f32));
        let rotation = Quat::from_rotation_y(foot.yaw as f32);
        let (s, road) = nearest(midpoint);
        let side = (midpoint - road).dot(rotation * V::X).signum();
        let right = rotation * V::Z * side;
        let normal = right.cross(V::Y);
        let center = midpoint + V::Y * 1.02 + normal * 0.06;
        let width = (foot.size[2] as f32 * 0.97).min(4.5);
        let (graphic, flip) = match i % 6 {
            0 | 1 if surface::racing_line(t, s + 5.).abs() > 0.34 => {
                (Print::Turn, surface::racing_line(t, s + 5.) < 0.)
            }
            3 => (Print::Alpine, false),
            4 => (Print::Drive, false),
            _ => continue,
        };
        print(
            &mut sheet,
            center,
            right * width,
            V::Y * (width / 4.),
            graphic,
            flip,
        );
    }
    for (i, post) in scenery::guardrail_posts(t, version).enumerate() {
        let center = V::from_array(post.center.map(|x| x as f32));
        let yaw = Quat::from_rotation_y(post.yaw as f32);
        let x = yaw * -V::X;
        let z = yaw * V::Z;
        supports.panel(center + V::Y * 0.52, x * 0.10, V::Y * 0.19, GRAPHITE);
        supports.panel(
            center + V::Y * 0.54 - z * 0.004,
            x * 0.09,
            V::Y * 0.055,
            YELLOW,
        );
        if t != Track::Circuit && i % 5 == 1 {
            let (s, _) = nearest(center);
            let bend = surface::racing_line(t, s + 5.);
            if bend.abs() < 0.34 {
                continue;
            }
            let at = center + V::Y * 0.85;
            supports.panel(at, x * 0.08, V::Y * 0.95, GRAPHITE);
            print(
                &mut sheet,
                at + V::Y * 0.21 - z * 0.01,
                x * 0.83,
                V::Y * 0.42,
                Print::Arrow,
                bend < 0.,
            );
        }
    }
    supports.spawn(c, meshes, trim.metal.clone(), Transform::default());
    sheet.spawn(c, meshes, trim.signs.clone(), Transform::default());
}
