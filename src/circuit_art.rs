//! Render-only circuit geometry. Road stations and lateral boundaries are shared with the tyre model.
mod batch;
use batch::Batch;
mod surface;
use super::visual::pos;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::Indices,
    prelude::*,
    render::render_resource::PrimitiveTopology,
};
use drive_sim::physics::RoadCondition;
use drive_sim::{LENGTH, Surface, Track, geometry, surface};
pub(crate) use surface::Pavement;
pub(crate) use vegetation::Foliage;

#[derive(Default)]
struct Ribbon {
    vertices: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    station: Vec<[f32; 2]>,
    indices: Vec<u32>,
}
impl Ribbon {
    fn span(&mut self, t: Track, station: [f64; 2], edges: [(f64, f32); 2], uv: [[f32; 2]; 2]) {
        let start = self.vertices.len() as u32;
        for (end, at) in station.into_iter().enumerate() {
            for (side, (x, y)) in edges.into_iter().enumerate() {
                self.vertices
                    .push(drive_sim::geometry::vertex(t, at, x, y as f64).map(|v| v as f32));
                self.uv.push([uv[0][side], uv[1][end]]);
            }
        }
        self.indices
            .extend([start, start + 1, start + 2, start + 1, start + 3, start + 2]);
    }
    fn spawn<M: Material>(self, c: &mut Commands, meshes: &mut Assets<Mesh>, material: Handle<M>) {
        if self.indices.is_empty() {
            return;
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_indices(Indices::U32(self.indices));
        if !self.station.is_empty() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.station);
        }
        mesh.compute_normals();
        mesh.generate_tangents()
            .expect("ribbon has non-degenerate UVs");
        c.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material)));
    }
}

// Vertical faces between bands use the exact collision triangles.
fn lips(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    source: geometry::RoadMesh,
) {
    let mut positions = Vec::new();
    for triangle in source.triangles {
        let points = triangle.map(|i| source.vertices[i as usize]);
        if ((points[1][0] - points[0][0]) * (points[2][2] - points[0][2])
            - (points[1][2] - points[0][2]) * (points[2][0] - points[0][0]))
            .abs()
            > 1e-10
        {
            continue;
        }
        positions.extend(points.map(|p| p.map(|x| x as f32)));
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.compute_flat_normals();
    c.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(material)));
}

pub(crate) fn repeat(assets: &AssetServer, name: &'static str, linear: bool) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.is_srgb = !linear;
            s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                anisotropy_clamp: 8,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(name)
}

pub fn course(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    surfaces: &mut Assets<Pavement>,
    assets: &AssetServer,
    t: Track,
    version: u32,
    condition: RoadCondition,
) {
    let mut ribbons: [Ribbon; 4] = Default::default();
    let mut shoulder = Ribbon::default();
    let mut grid = 0.;
    let mut verge = Ribbon::default();
    let mut travelled = 0.;
    let step = LENGTH / geometry::STATIONS as f64;
    for n in geometry::road_stations(t) {
        let a = n as f64 * step;
        let b = (n + 1) as f64 * step;
        let mid = (a + b) * 0.5;
        if n == 0 {
            grid = travelled;
        }
        let line = [surface::racing_line(t, a), surface::racing_line(t, b)];
        let next = travelled + pos(t, a, 0., 0.).distance(pos(t, b, 0., 0.));
        let uv = |left: f64, right: f64| {
            [
                [left as f32 / 3., right as f32 / 3.],
                [travelled / 3., next / 3.],
            ]
        };
        for (left, right) in geometry::BANDS {
            let centre = (left + right) * 0.5;
            let y = geometry::height(t, mid, centre) as f32;
            let slot = match surface(t, mid, (left + right) * 0.5) {
                Surface::Cobbles => 1,
                Surface::Ice => 2,
                Surface::Kerb => 3,
                _ => 0,
            };
            let ribbon = if centre.abs() > 6.3 {
                &mut verge
            } else if centre.abs() > 5.5 {
                &mut shoulder
            } else {
                &mut ribbons[slot]
            };
            if (version >= 3 && slot == 1) || (version >= 4 && slot == 3) {
                let emit = |q: [[f64; 3]; 4], coords: [[f64; 2]; 4]| {
                    let start = ribbon.vertices.len() as u32;
                    ribbon.vertices.extend(q.map(|p| p.map(|v| v as f32)));
                    ribbon.uv.extend(coords.map(|[u, v]| {
                        [
                            ((left + (right - left) * v) / 3.) as f32,
                            (travelled + (next - travelled) * u as f32) / 3.,
                        ]
                    }));
                    ribbon.station.extend(coords.map(|[u, _]| {
                        [
                            (a + (b - a) * u) as f32,
                            line[0] + (line[1] - line[0]) * u as f32,
                        ]
                    }));
                    ribbon.indices.extend([
                        start,
                        start + 1,
                        start + 2,
                        start + 1,
                        start + 3,
                        start + 2,
                    ]);
                };
                if slot == 1 {
                    geometry::cobble_quads(t, a, b, left, right, emit);
                } else {
                    geometry::kerb_quads(t, a, b, left, right, emit);
                }
            } else {
                ribbon.span(t, [a, b], [(left, y), (right, y)], uv(left, right));
                if centre.abs() <= 5.5 {
                    ribbon.station.extend([[a as f32, line[0]]; 2]);
                    ribbon.station.extend([[b as f32, line[1]]; 2]);
                }
            }
        }
        travelled = next;
    }
    let length = if t.open_lane() {
        grid - travelled
    } else {
        travelled
    };
    let finishes = surface::materials(assets, surfaces, condition, grid, length);
    for (r, m) in ribbons.into_iter().zip(finishes) {
        r.spawn(c, meshes, m);
    }
    let margin = if condition == RoadCondition::Snow {
        surface::frost(assets)
    } else {
        surface::gravel(assets)
    };
    shoulder.spawn(c, meshes, mats.add(margin));
    roadside::rails(c, meshes, mats, t, version);
    let lip = mats.add(StandardMaterial {
        base_color: Color::srgb(0.48, 0.45, 0.42),
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    lips(c, meshes, lip, geometry::RoadMesh::with_version(t, version));
    vegetation::meadow(c, meshes, mats, assets, t, condition, verge);
}
mod paddock;
mod roadside;
mod vegetation;
pub fn landscape(
    c: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    foliage: &mut Assets<Foliage>,
    assets: &AssetServer,
    t: Track,
    version: u32,
    condition: RoadCondition,
) {
    vegetation::trees(c, meshes, mats, foliage, assets, t, condition);
    paddock::detail(c, meshes, mats, assets, t, version);
    if version >= 5 {
        roadside::furniture(c, meshes, mats, assets, t, version);
    }
    vegetation::verge(c, meshes, foliage, t, condition);
    if t == Track::Circuit {
        let station = drive_sim::scenery::BRIDGE_STATION;
        c.spawn((
            WorldAssetRoot(
                assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/timing-bridge.glb")),
            ),
            Transform::from_translation(pos(t, station, 0., 0.)).with_rotation(
                Quat::from_rotation_y(-drive_sim::direction(t, station) as f32),
            ),
        ));
    }
    let at = 20.;
    let apron = mats.add(StandardMaterial {
        base_color_texture: Some(repeat(assets, "asphalt_04.ktx2", false)),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(3., 7.)),
        base_color: Color::srgb(0.64, 0.65, 0.62),
        reflectance: 0.16,
        ..default()
    });
    c.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(11.9, 29.))),
        MeshMaterial3d(apron),
        Transform::from_translation(pos(t, at, -12., 0.039))
            .with_rotation(Quat::from_rotation_y(-drive_sim::direction(t, at) as f32)),
    ));

    let (origin, yaw) = geometry::garage_pose(t);
    c.spawn((
        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/pit-garages.glb"))),
        Transform::from_translation(Vec3::from_array(origin.map(|v| v as f32)))
            .with_rotation(Quat::from_rotation_y(yaw as f32)),
    ));
}
