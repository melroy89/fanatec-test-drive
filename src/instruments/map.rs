//! Antialiased centreline and timing marks, shared by the HUD and course selector.
use super::*;
use crate::visual::{View, club::*, graphic};
use bevy::{render::render_resource::AsBindGroup, shader::ShaderRef};
use drive_sim::{geometry::STATIONS, physics::RoadCondition};

const SIZE: f32 = 200.;
const RESOLUTION: u32 = 400;
const TRACKS: [Track; 5] = [
    Track::Circuit,
    Track::Handling,
    Track::Proving,
    Track::Classic,
    Track::ClubOval,
];

pub(crate) fn course_name(track: Track) -> &'static str {
    match track {
        Track::Circuit => "Alpine Circuit",
        Track::Classic => "Classic Circuit",
        Track::ClubOval => "Club Oval",
        Track::Handling => "Handling Course",
        Track::Proving => "Proving Straight",
    }
}

pub(crate) fn road_name(road: RoadCondition) -> &'static str {
    match road {
        RoadCondition::Dry => "Dry",
        RoadCondition::Wet => "Wet",
        RoadCondition::Gravel => "Gravel",
        RoadCondition::Snow => "Snow",
        RoadCondition::Ice => "Ice",
    }
}

struct Projection {
    origin: Vec2,
    scale: f32,
}
impl Projection {
    fn fit(points: &[Vec2]) -> Self {
        let min = points
            .iter()
            .copied()
            .fold(Vec2::splat(f32::INFINITY), Vec2::min);
        let max = points
            .iter()
            .copied()
            .fold(Vec2::splat(f32::NEG_INFINITY), Vec2::max);
        let scale = (SIZE - 24.) / (max - min).max_element();
        let origin = Vec2::splat(SIZE * 0.5) - (min + max) * 0.5 * scale;
        Self { origin, scale }
    }
    fn pixel(&self, p: Vec2) -> Vec2 {
        self.origin + p * self.scale
    }
}

fn plan([x, z]: [f64; 2]) -> Vec2 {
    Vec2::new(x as f32, -z as f32)
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub(crate) struct CourseProgress {
    #[texture(0)]
    #[sampler(1)]
    route: Handle<Image>,
    #[uniform(2)]
    fraction: f32,
    #[uniform(3)]
    ink: Vec4,
}

impl UiMaterial for CourseProgress {
    fn fragment_shader() -> ShaderRef {
        "shaders/course_progress.wgsl".into()
    }
}

fn fraction(track: Track, station: f64) -> f32 {
    // Small negative offsets at rest belong to the start, not the end of lap one.
    if track.open_lane() {
        (station / LENGTH).clamp(0., 1.) as f32
    } else {
        (station.max(0.).rem_euclid(LENGTH) / LENGTH) as f32
    }
}

fn route(track: Track, progress: bool) -> (Projection, Image, f32) {
    let step = LENGTH / STATIONS as f64;
    let points: Vec<_> = (0..=STATIONS)
        .map(|i| plan(point(track, i as f64 * step)))
        .collect();
    let projection = Projection::fit(&points);
    let distance = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    let mut image = Image::new_fill(
        Extent3d {
            width: RESOLUTION,
            height: RESOLUTION,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        if progress {
            TextureFormat::Rgba8Unorm
        } else {
            TextureFormat::Rgba8UnormSrgb
        },
        RenderAssetUsages::RENDER_WORLD,
    );
    let data = image.data.as_mut().unwrap();
    // Work in unrounded screen coordinates at twice the display resolution.
    let mut disc = |i: usize, radius: f32, color: [u8; 4]| {
        let centre = projection.pixel(points[i]) * 2. - Vec2::splat(0.5);
        let r = (radius * 2.).ceil() as i32 + 1;
        let base = centre.round().as_ivec2();
        for y in base.y - r..=base.y + r {
            for x in base.x - r..=base.x + r {
                let d = centre.distance(vec2(x as f32, y as f32));
                if d <= radius * 2. {
                    let k = (y as usize * RESOLUTION as usize + x as usize) * 4;
                    data[k..k + 4].copy_from_slice(&color);
                }
            }
        }
    };
    // Only the active course needs this mask. Upload it once and move the
    // boundary with one uniform instead of repainting the map every tick.
    if progress {
        for i in 0..=STATIONS {
            disc(i, 2.2, [(i * 255 / STATIONS) as u8, 0, 0, 255]);
        }
        return (projection, image, distance);
    }
    for (radius, color) in [
        (5.0, [3, 7, 10, 120]),
        (4.0, [16, 41, 50, 245]),
        (2.4, [208, 219, 224, 255]),
        (1.7, [255, 244, 217, 255]),
    ] {
        for i in 0..points.len() {
            disc(i, radius, color);
        }
    }
    for i in 0..points.len() {
        let station = i as f64 * step;
        let gate = i == 0 || (i == STATIONS && track.open_lane());
        if gate || (i < STATIONS && track.segment(station) != track.segment(station - step)) {
            disc(i, if gate { 6. } else { 4.5 }, [11, 17, 22, 255]);
            disc(
                i,
                if gate { 4. } else { 2.3 },
                if gate {
                    [255, 182, 39, 255]
                } else {
                    [212, 223, 227, 255]
                },
            );
        }
    }
    (projection, image, distance)
}

pub(crate) struct Route {
    track: Track,
    projection: Projection,
    pub image: Handle<Image>,
    pub distance: f32,
}

#[derive(Resource)]
pub(crate) struct CourseMaps([Route; 5]);

impl CourseMaps {
    pub fn get(&self, track: Track) -> &Route {
        self.0.iter().find(|r| r.track == track).unwrap()
    }
}

#[derive(Component)]
pub(crate) struct MapPanel;
#[derive(Component)]
pub(crate) enum Marker {
    Player,
    Ghost,
    Lead,
}

pub(crate) fn setup_map(
    mut commands: Commands,
    session: NonSend<Session>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut progress: ResMut<Assets<CourseProgress>>,
) {
    let maps = CourseMaps(TRACKS.map(|track| {
        let (projection, image, distance) = route(track, false);
        Route {
            track,
            projection,
            image: images.add(image),
            distance,
        }
    }));
    let track = session.car.track;
    let trace = progress.add(CourseProgress {
        route: images.add(route(track, true).1),
        fraction: 0.,
        ink: GOLD.to_linear().to_vec4(),
    });
    let art = assets.load("alpine/hud.ktx2");
    let surface = road_name(session.road()).to_uppercase();
    commands
        .spawn((
            MapPanel,
            Node {
                position_type: PositionType::Absolute,
                left: px(46),
                bottom: px(42),
                width: px(224),
                height: px(246),
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|c| {
            c.spawn((
                graphic(&art, [0., 289., 272., 272.]),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(-20),
                    top: px(-30),
                    width: px(264),
                    height: px(264),
                    ..default()
                },
            ));
            c.spawn((
                ImageNode::new(maps.get(track).image.clone()),
                Node {
                    width: px(SIZE),
                    height: px(SIZE),
                    ..default()
                },
            ))
            .with_children(|overlay| {
                overlay.spawn((
                    MaterialNode(trace),
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(SIZE),
                        height: px(SIZE),
                        ..default()
                    },
                ));
                for (marker, color) in [
                    (Marker::Ghost, Color::srgb(0.34, 0.88, 1.)),
                    (Marker::Lead, Color::srgb(1., 0.27, 0.12)),
                ] {
                    overlay.spawn((
                        marker,
                        Node {
                            width: px(12),
                            height: px(12),
                            position_type: PositionType::Absolute,
                            border_radius: BorderRadius::MAX,
                            border: UiRect::all(px(2)),
                            display: Display::None,
                            ..default()
                        },
                        BackgroundColor(color),
                        BorderColor::all(Color::srgb(0.028, 0.036, 0.05)),
                    ));
                }
                overlay.spawn((
                    Marker::Player,
                    graphic(&art, [280., 300., 42., 42.]),
                    Node {
                        width: px(26),
                        height: px(26),
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                ));
            });
            c.spawn((
                Node {
                    margin: UiRect::top(px(6)),
                    border_radius: BorderRadius::MAX,
                    padding: UiRect::horizontal(px(9)),
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(PINE.with_alpha(0.94)),
            ))
            .with_children(|tag| {
                for (text, face, tint) in [
                    (course_name(track).to_uppercase(), LABEL, CREAM),
                    (surface, LABEL, GOLD),
                ] {
                    tag.spawn((
                        Text::new(text),
                        TextFont {
                            font: assets.load(face).into(),
                            font_size: FontSize::Px(19.),
                            ..default()
                        },
                        TextColor(tint),
                        TextLayout::no_wrap(),
                        Node {
                            padding: UiRect::axes(px(8), px(8)),
                            ..default()
                        },
                    ));
                }
            });
        });
    commands.insert_resource(maps);
}

pub(crate) fn update_map(
    maps: Res<CourseMaps>,
    session: NonSend<Session>,
    view: Res<View>,
    mut panel: Single<&mut Node, (With<MapPanel>, Without<Marker>)>,
    trace: Single<&MaterialNode<CourseProgress>>,
    mut progress: ResMut<Assets<CourseProgress>>,
    mut markers: Query<(&Marker, &mut Node, &mut UiTransform)>,
) {
    if view.title || view.garage || view.engineering || view.clean {
        panel.display = Display::None;
        return;
    }
    panel.display = Display::Flex;
    let position = fraction(session.car.track, session.car.s);
    if progress
        .get(&trace.0)
        .is_some_and(|p| p.fraction != position)
        && let Some(mut material) = progress.get_mut(&trace.0)
    {
        material.fraction = position;
    }
    let map = &maps.get(session.car.track).projection;
    let car_pixel = |car: &Car| map.pixel(plan(world(car.track, car.s, car.x)));
    for (marker, mut node, mut transform) in &mut markers {
        let mut half = 6.;
        let pixel = match marker {
            Marker::Player => {
                half = 13.;
                transform.rotation = Rot2::radians(
                    (direction(session.car.track, session.car.s) + session.car.yaw) as f32,
                );
                Some(car_pixel(&session.car))
            }
            Marker::Ghost => session.ghost.as_ref().map(|(ghost, _)| car_pixel(ghost)),
            Marker::Lead => session
                .car
                .dynamics
                .as_ref()
                .and_then(|d| d.objects.iter().find(|o| o.wheels.is_some()))
                .map(|o| map.pixel(plan([-o.position[0], o.position[2]]))),
        };
        let Some(p) = pixel else {
            node.display = Display::None;
            continue;
        };
        node.display = Display::Flex;
        node.left = px(p.x.clamp(0., SIZE) - half);
        node.top = px(p.y.clamp(0., SIZE) - half);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_wraps_on_circuits_and_stops_at_the_end_of_a_lane() {
        assert_eq!(fraction(Track::Circuit, -0.01), 0.);
        assert_eq!(fraction(Track::Circuit, 1.25 * LENGTH), 0.25);
        assert_eq!(fraction(Track::Proving, 1.25 * LENGTH), 1.);
        assert_eq!(fraction(Track::Handling, -1.), 0.);
    }

    #[test]
    fn route_fits_entire_course_and_marks_both_ends_of_open_lanes() {
        for track in TRACKS {
            let (projection, image, metres) = route(track, false);
            assert!(metres.is_finite() && metres > 400.);
            let data = image.data.unwrap();
            for i in 0..=STATIONS {
                let p = projection.pixel(plan(point(track, i as f64 * LENGTH / STATIONS as f64)));
                assert!(p.min_element() >= 11. && p.max_element() <= SIZE - 11.);
                let pixel = (p * 2.).as_uvec2();
                let index = 4 * (pixel.y as usize * RESOLUTION as usize + pixel.x as usize);
                assert_eq!(data[index + 3], 255);
                if i == 0 || (i == STATIONS && track.open_lane()) {
                    assert_eq!(&data[index..index + 3], &[255, 182, 39]);
                }
            }
        }
    }
}
