use super::instruments::Instruments;
use super::*;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowPlugin};
#[derive(Component)]
struct Vehicle;
#[derive(Component)]
struct Ghost;
#[derive(Component)]
struct Hud;
#[derive(Component)]
struct Bar(usize);
#[derive(Resource, Default)]
struct FrameStats(Vec<f32>);
#[derive(Resource, Default)]
pub(super) struct View {
    bonnet: bool,
    pub(super) engineering: bool,
    pub(super) garage: bool,
    inventory: String,
    wizard: Option<calibrate::Wizard>,
    binding: Option<Vec<u16>>,
    setup_message: String,
}
pub fn run(s: Session) -> anyhow::Result<()> {
    let root = std::env::current_exe()?.parent().unwrap().join("assets");
    let root = if root.is_dir() {
        root
    } else {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
    };
    let outcome = std::rc::Rc::new(std::cell::RefCell::new(None::<String>));
    let mut app = App::new();
    app.insert_non_send(outcome.clone());
    app.insert_resource(Instruments::new(&s));
    app.insert_non_send(s)
        .init_resource::<View>()
        .init_resource::<FrameStats>()
        .insert_resource(Time::<Fixed>::from_hz(HZ as f64))
        .insert_resource(ClearColor(Color::srgb(0.55, 0.73, 0.82)))
        .add_plugins(
            DefaultPlugins
                .set(AssetPlugin {
                    file_path: root.display().to_string(),
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Fanatec Test Drive".into(),
                        resolution: (1920, 1080).into(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_systems(Startup, (setup, instruments::setup))
        .add_systems(FixedUpdate, drive)
        .add_systems(Update, (controls, draw, instruments::graph).chain())
        .add_systems(Last, close);
    let status = app.run();
    if let Some(e) = outcome.borrow_mut().take() {
        anyhow::bail!("{e}")
    }
    ensure!(status.is_success(), "game session failed");
    Ok(())
}
fn pos(t: Track, s: f64, x: f64, y: f32) -> Vec3 {
    let [a, b] = world(t, s, x);
    Vec3::new(a as f32, y, b as f32)
}
fn setup(
    mut c: Commands,
    s: NonSend<Session>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let mut cube = Mesh::from(Cuboid::default());
    cube.generate_tangents()
        .expect("cuboid has UVs and normals");
    let cube = meshes.add(cube);
    let linear = |name| {
        assets
            .load_builder()
            .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
                settings.is_srgb = false
            })
            .load(name)
    };
    let asphalt = mats.add(StandardMaterial {
        base_color_texture: Some(assets.load("asphalt_04.png")),
        normal_map_texture: Some(linear("asphalt_04_nor_gl.png")),
        metallic_roughness_texture: Some(linear("asphalt_04_arm.png")),
        perceptual_roughness: 1.,
        base_color: Color::srgb(0.52, 0.55, 0.58),
        ..default()
    });
    let stone = mats.add(StandardMaterial {
        base_color_texture: Some(assets.load("cobblestone_01.png")),
        normal_map_texture: Some(linear("cobblestone_01_nor_gl.png")),
        metallic_roughness_texture: Some(linear("cobblestone_01_arm.png")),
        perceptual_roughness: 1.,
        ..default()
    });
    let mat = |m: &mut Assets<StandardMaterial>, rgb: [u8; 3]| {
        m.add(StandardMaterial {
            base_color: Color::srgb_u8(rgb[0], rgb[1], rgb[2]),
            ..default()
        })
    };
    let grass = mat(&mut mats, [77, 111, 76]);
    let white = mat(&mut mats, [246, 240, 208]);
    let red = mat(&mut mats, [208, 73, 54]);
    let ice = mats.add(StandardMaterial {
        base_color: Color::srgb(0.65, 0.84, 0.89),
        perceptual_roughness: 0.13,
        ..default()
    });

    let pine = mat(&mut mats, [37, 81, 62]);
    let mut block = |p: Vec3, size: Vec3, angle: f32, m: &Handle<StandardMaterial>| {
        c.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(m.clone()),
            Transform::from_translation(p)
                .with_rotation(Quat::from_rotation_y(angle))
                .with_scale(size),
        ));
    };
    block(
        Vec3::new(0., -0.42, 210.),
        Vec3::new(1300., 0.6, 1300.),
        0.,
        &grass,
    );
    let t = s.car.track;
    for n in 0..240 {
        let at = n as f64 * 2. + 1.;
        let a = direction(t, at) as f32;
        let len = pos(t, at - 1., 0., 0.).distance(pos(t, at + 1., 0., 0.)) + 0.14;
        let y = (n % 2) as f32 * 0.0005;
        for (x, width) in [(-4.1, 2.8), (-1.35, 2.7), (1.35, 2.7), (4.1, 2.8)] {
            let m = match surface(at, x) {
                Surface::Ice => &ice,
                Surface::Cobbles => &stone,
                Surface::Kerb if n % 2 == 0 => &red,
                Surface::Kerb => &white,
                _ => &asphalt,
            };
            block(pos(t, at, x, y), Vec3::new(width as f32, 0.1, len), a, m)
        }
        for x in [-5.35, 5.35] {
            block(pos(t, at, x, 0.057), Vec3::new(0.13, 0.01, len), a, &white)
        }
        if n % 4 == 0 {
            block(
                pos(t, at, 0., 0.057),
                Vec3::new(0.13, 0.012, 1.8),
                a,
                &white,
            )
        }
        if n % 30 == 0 {
            for x in [-6., 6.] {
                block(pos(t, at, x, 1.1), Vec3::new(0.4, 2.2, 0.4), a, &red)
            }
        }
    }
    // Start gantry and alternating grid squares share the checkpoint location.
    let a = direction(t, 0.) as f32;
    for x in [-6., 6.] {
        block(pos(t, 0., x, 2.4), Vec3::new(0.35, 4.8, 0.35), a, &pine);
    }
    block(pos(t, 0., 0., 4.7), Vec3::new(12.5, 0.55, 0.6), a, &red);
    for row in 0..2 {
        for col in 0..20 {
            if (row + col) % 2 == 0 {
                block(
                    pos(t, row as f64 * 0.45, col as f64 * 0.52 - 5., 0.07),
                    Vec3::new(0.52, 0.02, 0.45),
                    a,
                    &white,
                )
            }
        }
    }
    // Three, two and one stripe boards mark the approach to the braking sector.
    for (at, stripes) in [(390., 3), (405., 2), (420., 1)] {
        let angle = direction(t, at) as f32;
        for side in [-1., 1.] {
            let origin = pos(t, at, side * 6.4, 1.3);
            block(
                origin - Vec3::Y * 0.6,
                Vec3::new(0.12, 1.6, 0.12),
                angle,
                &pine,
            );
            block(origin, Vec3::new(1.3, 0.8, 0.13), angle, &white);
            for n in 0..stripes {
                let local = Vec3::new((n as f32 - (stripes - 1) as f32 / 2.) * 0.32, 0., -0.09);
                block(
                    origin + Quat::from_rotation_y(angle) * local,
                    Vec3::new(0.15, 0.60, 0.05),
                    angle,
                    &red,
                );
            }
        }
    }
    if t == Track::Proving {
        for col in 0..20 {
            for row in 0..2 {
                let m = if (col + row) % 2 == 0 { &white } else { &pine };
                block(
                    pos(
                        t,
                        LENGTH - 0.8 + row as f64 * 0.4,
                        col as f64 * 0.53 - 5.,
                        0.07,
                    ),
                    Vec3::new(0.53, 0.018, 0.4),
                    0.,
                    m,
                );
            }
        }
    }
    for n in 0..14 {
        let at = 182. + n as f64 * 3.5;
        let x = if n % 2 == 0 { -2.7 } else { 2.7 };
        c.spawn((
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("cone.glb"))),
            Transform::from_translation(pos(t, at, x, 0.06)),
        ));
    }
    for n in 0..3 {
        c.spawn((
            Bar(n),
            Node {
                position_type: PositionType::Absolute,
                left: px(18),
                bottom: px(20. + n as f32 * 10.),
                height: px(6),
                display: Display::None,
                ..default()
            },
            BackgroundColor(
                [
                    Color::srgb(0.4, 0.8, 1.),
                    Color::srgb(0.3, 0.85, 0.5),
                    Color::srgb(1., 0.4, 0.3),
                ][n],
            ),
        ));
    }
    let foliage = meshes.add(Cone::new(1.7, 4.2));
    for n in 0..160 {
        let at = (n * 31 % 480) as f64;
        let x = if n % 2 == 0 { 1. } else { -1. } * (18. + (n * 17 % 60) as f64);
        let base = pos(t, at, x, 0.);
        if (0..480).any(|s| base.distance_squared(pos(t, s as f64, 0., 0.)) < 110.) {
            continue;
        }
        let scale = 0.8 + (n % 4) as f32 * 0.23;
        for (height, radius) in [(2.1, 1.), (3.6, 0.78), (4.8, 0.56)] {
            c.spawn((
                Mesh3d(foliage.clone()),
                MeshMaterial3d(pine.clone()),
                Transform::from_translation(base + Vec3::Y * height * scale)
                    .with_scale(Vec3::splat(scale * radius)),
            ));
        }
    }
    let rock = mat(&mut mats, [113, 143, 145]);
    for n in 0..32 {
        let angle = n as f32 * std::f32::consts::TAU / 32.;
        c.spawn((
            Mesh3d(foliage.clone()),
            MeshMaterial3d(rock.clone()),
            Transform::from_xyz(45. + angle.cos() * 320., 6., angle.sin() * 320.)
                .with_scale(Vec3::new(48., 12. + (n * 17 % 13) as f32, 43.)),
        ));
    }
    c.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.86, 0.92, 1.),
        brightness: 480.,
        ..default()
    });
    c.spawn((
        Vehicle,
        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("sedan-sports.glb"))),
        Transform::default(),
    ));
    if s.ghost.is_some() {
        c.spawn((
            Ghost,
            Mesh3d(cube),
            MeshMaterial3d(mats.add(StandardMaterial {
                base_color: Color::srgba(0.15, 0.9, 1., 0.4),
                alpha_mode: AlphaMode::Blend,
                ..default()
            })),
            Transform::from_scale(Vec3::new(1.7, 0.8, 4.)),
        ));
    }
    c.spawn((
        DirectionalLight {
            illuminance: 11500.,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(60., 80., 25.).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    c.spawn((Camera3d::default(), Transform::default()));
    c.spawn((
        Hud,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(20.),
            ..default()
        },
        TextColor(Color::WHITE),
        BackgroundColor(Color::srgba(0.03, 0.06, 0.07, 0.88)),
        Node {
            position_type: PositionType::Absolute,
            left: px(18),
            top: px(18),
            padding: UiRect::all(px(12)),
            ..default()
        },
    ));
}
fn drive(
    mut s: NonSendMut<Session>,
    mut instruments: ResMut<Instruments>,
    view: Res<View>,
    keys: Res<ButtonInput<KeyCode>>,
    w: Query<&Window, With<PrimaryWindow>>,
) {
    if s.armed && w.single().is_ok_and(|w| !w.focused) {
        let _ = s.disarm();
    }
    if view.wizard.is_some() || view.binding.is_some() {
        return;
    }
    let key = |k| u8::from(keys.pressed(k)) as f64;
    let i = Input {
        steer: key(KeyCode::ArrowRight) - key(KeyCode::ArrowLeft),
        gas: key(KeyCode::ArrowUp),
        brake: key(KeyCode::ArrowDown),
        shift: 0,
    };
    let before = s.car.tick;
    if let Err(e) = s.step(i) {
        s.detail = e.to_string();
        let _ = s.disarm();
        s.done = true
    } else if before != s.car.tick {
        instruments.record(&s);
    }
}
fn controls(
    mut s: NonSendMut<Session>,
    mut v: ResMut<View>,
    mut instruments: ResMut<Instruments>,
    k: Res<ButtonInput<KeyCode>>,
    mut exit: MessageWriter<AppExit>,
) {
    if k.just_pressed(KeyCode::KeyG) {
        v.garage = !v.garage;
        if v.garage {
            v.inventory = s
                .opts
                .wheel
                .as_deref()
                .and_then(|p| garage::root(p).ok())
                .map(|p| {
                    let data = serde_json::to_value(garage::snapshot(&p)).unwrap_or_default();
                    format!(
                        "Base {}    Firmware {}    Rim {}    Wheelbase FF {}",
                        data["attributes"]["wheel_type"],
                        data["attributes"]["fw_version"],
                        data["attributes"]["rim_id"],
                        data["tuning"]["FF"]
                    )
                })
                .unwrap_or_else(|| "Wheel inventory unavailable".into());
        }
    }
    if !v.garage {
        v.wizard = None;
        v.binding = None;
    }
    if v.garage && s.wheel.is_some() && s.replay.is_none() && !s.pilot {
        if k.just_pressed(KeyCode::KeyK) || k.just_pressed(KeyCode::KeyP) {
            if let Err(e) = s.disarm() {
                s.detail = e.to_string();
                s.done = true;
            }
            v.wizard = k
                .just_pressed(KeyCode::KeyK)
                .then(calibrate::Wizard::default);
            v.binding = k.just_pressed(KeyCode::KeyP).then(Vec::new);
            v.setup_message.clear();
        }
        if k.just_pressed(KeyCode::Enter) {
            let device = &s.wheel.as_ref().unwrap().0;
            if let Some(wizard) = &mut v.wizard {
                match wizard.sample(device) {
                    Ok(Some(cal)) => {
                        s.calibration = Some(cal);
                        v.wizard = None;
                        v.setup_message = "Calibration applied for this session".into();
                    }
                    Ok(None) => {}
                    Err(e) => {
                        v.wizard = None;
                        v.setup_message = e.to_string();
                    }
                }
            } else if let Some(binding) = &mut v.binding {
                match device.get_key_state() {
                    Ok(state) => {
                        let keys: Vec<_> = state.iter().map(|k| k.0).collect();
                        if keys.len() == 1 && !binding.contains(&keys[0]) {
                            binding.push(keys[0]);
                            if binding.len() == 2 {
                                s.opts.paddles = std::mem::take(binding);
                                s.paddle_down = [false, true];
                                v.binding = None;
                                v.setup_message = "Paddles bound for this session".into();
                            }
                        } else {
                            v.setup_message = "Hold exactly one distinct paddle".into();
                        }
                    }
                    Err(e) => {
                        v.binding = None;
                        v.setup_message = e.to_string();
                    }
                }
            }
        }
    }
    if s.replay.is_none() {
        let mut changed = false;
        if k.just_pressed(KeyCode::BracketLeft) {
            s.opts.gain = s.opts.gain.saturating_sub(10);
            changed = true
        }
        if k.just_pressed(KeyCode::BracketRight) {
            s.opts.gain = (s.opts.gain + 10).min(100);
            changed = true;
        }
        if k.just_pressed(KeyCode::KeyF) {
            let kinds = [None, Some(1), Some(4), Some(8), Some(9), Some(10), Some(11)];
            let n = kinds.iter().position(|v| *v == s.opts.solo).unwrap_or(0);
            s.opts.solo = kinds[(n + 1) % kinds.len()];
            changed = true;
        }
        if changed {
            let tick = s.car.tick;
            let state = (s.opts.gain, s.opts.solo);
            s.tape.changes.insert(tick, state);
        }
    }
    if v.engineering && !v.garage {
        if k.just_pressed(KeyCode::KeyD) {
            instruments.by_distance = !instruments.by_distance;
        }
        if k.just_pressed(KeyCode::KeyH) {
            instruments.channel = (instruments.channel + 1) % 8;
        }
    }
    if v.garage
        && k.just_pressed(KeyCode::KeyT)
        && let Some(dir) = &s.opts.out
    {
        if s.stream.is_none() {
            match fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(dir.join("telemetry.jsonl"))
            {
                Ok(f) => {
                    s.stream = Some(f);
                    s.opts.telemetry = true;
                }
                Err(e) => v.inventory = format!("Could not start logging: {e}"),
            }
        } else {
            s.opts.telemetry = !s.opts.telemetry;
        }
    }
    if k.just_pressed(KeyCode::Tab) {
        v.engineering = !v.engineering
    }
    if k.just_pressed(KeyCode::KeyC) {
        v.bonnet = !v.bonnet
    }
    if k.just_pressed(KeyCode::KeyR) && s.replay.is_none() && s.stream.is_none() {
        if let Err(e) = s.disarm() {
            s.detail = e.to_string();
            s.done = true
        } else {
            instruments.restart();
            s.car = Car::new(s.opts.track);
            s.previous = s.car.clone();
            s.hash = blake3::Hasher::new();
            s.tape.inputs.clear();
            s.tape.changes.clear();
            s.tape.gain = s.opts.gain;
            s.tape.solo = s.opts.solo;
            s.laps.clear();
            s.sectors.clear();
            s.calls = 0;
            if let Some((g, _)) = &mut s.ghost {
                *g = Car::new(g.track)
            }
        }
    }
    if k.just_pressed(KeyCode::Space) {
        if let Err(e) = s.disarm() {
            s.detail = e.to_string();
            s.done = true
        }
    }
    if k.just_pressed(KeyCode::Escape) || s.done {
        exit.write(AppExit::Success);
    }
}
fn close(
    mut msgs: MessageReader<AppExit>,
    mut s: NonSendMut<Session>,
    mut stats: ResMut<FrameStats>,
    outcome: NonSend<std::rc::Rc<std::cell::RefCell<Option<String>>>>,
) {
    if msgs.read().next().is_some() {
        stats.0.sort_by(f32::total_cmp);
        if let Some(out) = &s.opts.out {
            if !stats.0.is_empty() {
                let ms = |q: f32| stats.0[((stats.0.len() - 1) as f32 * q) as usize];
                let perf = serde_json::json!({"frames":stats.0.len(),"median_ms":ms(0.5),"p95_ms":ms(0.95),"p99_ms":ms(0.99)});
                if let Err(e) = fs::write(out.join("frames.json"), perf.to_string()) {
                    *outcome.borrow_mut() = Some(e.to_string())
                }
            }
        }
        if let Err(e) = s.finish() {
            *outcome.borrow_mut() = Some(e.to_string());
            eprintln!("{e}");
        }
    }
}
fn draw(
    frames: Res<Time<Real>>,
    mut stats: ResMut<FrameStats>,
    mut bars: Query<(&Bar, &mut Node)>,
    time: Res<Time<Fixed>>,
    s: NonSend<Session>,
    v: Res<View>,
    instruments: Res<Instruments>,
    mut actors: Query<(
        &mut Transform,
        Option<&Vehicle>,
        Option<&Ghost>,
        Option<&Camera3d>,
    )>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    if s.opts.out.is_some() && stats.0.len() < 500000 {
        stats.0.push(frames.delta_secs() * 1000.)
    }
    for (bar, mut node) in &mut bars {
        let value = [(s.input.steer + 1.) / 2., s.input.gas, s.input.brake][bar.0];
        node.width = px((180. * value) as f32);
        node.display = if v.engineering && !v.garage {
            Display::Flex
        } else {
            Display::None
        };
    }
    let car = &s.car;
    let alpha = time.overstep_fraction() as f64;
    let last = &s.previous;
    let interp = |a: f64, b: f64| a + (b - a) * alpha;
    let p = pos(
        car.track,
        interp(last.s, car.s),
        interp(last.x, car.x),
        0.07,
    );
    let a = direction(car.track, car.s) as f32 + car.yaw as f32;
    let f = Vec3::new(a.sin(), 0., a.cos());
    for (mut tr, vehicle, ghost, camera) in &mut actors {
        if vehicle.is_some() {
            tr.translation = p;
            tr.rotation = Quat::from_rotation_y(a);
            tr.scale = Vec3::splat(1.65)
        } else if ghost.is_some() {
            if let Some((g, _)) = &s.ghost {
                tr.translation = pos(g.track, g.s, g.x, 0.7);
                tr.rotation = Quat::from_rotation_y(direction(g.track, g.s) as f32 + g.yaw as f32)
            }
        } else if camera.is_some() {
            let eye = if v.bonnet {
                p + f * 1.1 + Vec3::Y * 1.7
            } else {
                p - f * 8. + Vec3::Y * 4.4
            };
            *tr = Transform::from_translation(eye).looking_at(p + f * 12. + Vec3::Y, Vec3::Y)
        }
    }
    if let Ok(mut h) = hud.single_mut() {
        if v.garage {
            h.0 = format!(
                "Garage     G to return\n{}\nWheel input    {}\nForce output    {:?}  |  {}\nGame gain    {}%  [ / ] to adjust\nSolo effect    {:?}   F to cycle\n{}\nR restarts an unlogged drive. Space stops hardware output.",
                v.inventory,
                s.opts
                    .wheel
                    .as_ref()
                    .map_or_else(|| "keyboard".into(), |p| p.display().to_string()),
                s.opts.backend,
                if s.armed { "armed" } else { "off" },
                s.opts.gain,
                s.opts.solo,
                if s.opts.telemetry {
                    "Telemetry recording    T to pause"
                } else {
                    if s.opts.out.is_some() {
                        "Telemetry paused    T to record"
                    } else {
                        "Telemetry off    launch with --out to enable recording"
                    }
                }
            );
            if s.wheel.is_some() && s.replay.is_none() && !s.pilot {
                h.0 += "\nK calibrate axes    P bind paddles (disarms output)";
                if let Some(wizard) = &v.wizard {
                    h.0 += &format!("\n{} and press Enter", wizard.prompt());
                }
                if let Some(binding) = &v.binding {
                    h.0 += if binding.is_empty() {
                        "\nHold downshift and press Enter"
                    } else {
                        "\nHold upshift and press Enter"
                    };
                }
                if !v.setup_message.is_empty() {
                    h.0 += &format!("\n{}", v.setup_message);
                }
            }
            return;
        }
        h.0 = format!(
            "{}     {:.0} km/h     G{}     Lap {}     {:.1} s\n{}   |   {}\nArrows: accelerate, brake, steer   C camera   Tab data   G garage   Space stop   Esc finish",
            label(car.s),
            car.speed * 3.6,
            car.gear,
            car.s.div_euclid(LENGTH) as u64 + 1,
            instruments.elapsed(car),
            if s.armed {
                "Wheel output ON"
            } else {
                "Wheel output OFF"
            },
            if s.replay.is_some() {
                "Replay"
            } else if s.pilot {
                "Autopilot"
            } else {
                "Driving"
            }
        );
        h.0 += &format!("\nNext: {}   ", label(car.s + 60.));
        if let Some(delta) = instruments.delta(car) {
            h.0 += &format!("Delta {delta:+.2} s    ");
        }
        if let Some(&end) = s.sectors.last() {
            let prev = s.sectors.iter().rev().nth(1).copied().unwrap_or(0);
            h.0 += &format!("Last sector {:.2} s", (end - prev) as f64 * DT);
        }
        if let Some(best) = s
            .laps
            .iter()
            .zip(std::iter::once(&0).chain(s.laps.iter()))
            .map(|(a, b)| a - b)
            .min()
        {
            h.0 += &format!("   Best {:.2} s", best as f64 * DT);
        }
        if let Some((g, _)) = &s.ghost {
            h.0 += &format!("   Ghost {:+.1} m", car.metres - g.metres);
        }
        if v.engineering {
            h.0 += &format!(
                "\nSteering {:+.2}   Throttle {:.0}%   Brake {:.0}%   Yaw {:.2} rad/s\nTyres {:?}\nSlip {:.2?}   Effect {}   Gain {}%   Accepted {}",
                s.input.steer,
                s.input.gas * 100.,
                s.input.brake * 100.,
                car.rate,
                car.contacts,
                car.slip,
                s.prev.kind,
                s.prev.gain,
                s.calls
            );
            h.0 += &format!(
                "\nBackend {:?}    Alignment clipped: {} ticks\n{}",
                s.opts.backend,
                instruments.limited,
                instruments.caption()
            )
        }
    }
}
