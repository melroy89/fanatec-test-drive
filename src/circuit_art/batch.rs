//! Static geometry is submitted once per material and location.
use super::*;

#[derive(Default)]
pub(super) struct Batch {
    pub(super) positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    pub(super) triangles: Vec<u32>,
}
impl Batch {
    pub(super) fn vertex(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], tint: Vec3) {
        self.vertex_rgba(p, n, uv, tint.extend(1.));
    }

    pub(super) fn vertex_rgba(&mut self, p: Vec3, n: Vec3, uv: [f32; 2], tint: Vec4) {
        self.positions.push(p.to_array());
        self.normals.push(n.normalize().to_array());
        self.uv.push(uv);
        self.colors.push(tint.to_array());
    }

    pub(super) fn quad(&mut self, step: u32) {
        let i = self.positions.len() as u32;
        self.triangles
            .extend([i, i + 1, i + step, i + 1, i + 1 + step, i + step]);
    }

    pub(super) fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_indices(Indices::U32(self.triangles))
    }
}

impl Batch {
    // Points are bottom left, bottom right, top left, top right as seen
    // from the front. Sheet coordinates are specified top left first.
    pub(super) fn face(&mut self, p: [Vec3; 4], tint: Vec3, rect: [f32; 4]) {
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        if n.length_squared() <= 1e-14 {
            return;
        }
        let [l, t, r, b] = rect;
        self.quad(2);
        for (pt, uv) in p.into_iter().zip([[l, b], [r, b], [l, t], [r, t]]) {
            self.vertex(pt, n, uv, tint);
        }
    }

    pub(super) fn panel(&mut self, center: Vec3, across: Vec3, up: Vec3, tint: Vec3) {
        let (x, y) = (across * 0.5, up * 0.5);
        self.face(
            [
                center - x - y,
                center + x - y,
                center - x + y,
                center + x + y,
            ],
            tint,
            [0., 0., across.length(), up.length()],
        );
    }

    pub(super) fn block(&mut self, center: Vec3, size: Vec3, color: Vec3) {
        let (x, y, z) = (Vec3::X * size.x, Vec3::Y * size.y, Vec3::Z * size.z);
        for (a, b, depth) in [(x, y, z), (y, z, x), (z, x, y)] {
            self.panel(center + depth * 0.5, a, b, color);
            self.panel(center - depth * 0.5, -a, b, color);
        }
    }

    pub(super) fn spawn(
        self,
        c: &mut Commands,
        meshes: &mut Assets<Mesh>,
        material: Handle<StandardMaterial>,
        pose: Transform,
    ) {
        if !self.triangles.is_empty() {
            c.spawn((
                Mesh3d(meshes.add(self.mesh())),
                MeshMaterial3d(material),
                pose,
            ));
        }
    }
}
