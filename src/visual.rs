mod audio;
mod cameras;
pub(crate) mod club;
mod coachwork;
mod cockpit;
pub(crate) mod garage_menu;
mod lighting;
mod performance;
mod preferences;
mod race_hud;
mod skid_marks;
mod spray;
mod title;
mod tyres;
use super::instruments::Instruments;
use super::*;
use bevy::prelude::*;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::{PrimaryWindow, WindowPlugin};
#[derive(Component)]
struct Vehicle;
#[derive(Component)]
struct Ghost;
#[derive(Component)]
struct WorldObject(usize, bool);
#[derive(Component)]
struct Hud;
#[derive(Component)]
struct StatusPanel;
#[derive(Component)]
struct Bar(usize);
#[derive(Resource, Default)]
struct FrameStats(Vec<f32>);
#[derive(Resource, Default)]
pub(super) struct View {
    settings: Option<drive_settings::Settings>,
    engine_volume: u8,
    rev_gauge: race_hud::RevGauge,
    paint: coachwork::Paint,
    camera_mode: cameras::Mode,
    paused_for_focus: bool,
    pub(super) title: bool,
    pub(super) engineering: bool,
    pub(super) clean: bool,
    pub(super) garage: bool,
    inventory: String,
    wizard: Option<calibrate::Wizard>,
    binding: Option<Vec<u16>>,
    binding_baseline: Vec<u16>,
    setup_message: String,
    logging_message: String,
}
fn inventory(s: &Session) -> String {
    s.opts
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
        .unwrap_or_else(|| "Wheel inventory unavailable".into())
}

const FRAME_PERIOD: Duration = Duration::from_nanos(16_666_667); // 60 Hz

fn next_frame_deadline(target: Instant, now: Instant) -> Instant {
    // Keep a fixed phase through small wake-up delays. After a stall, start
    // a fresh interval rather than scheduling a burst of catch-up frames.
    if now > target + FRAME_PERIOD / 4 {
        now + FRAME_PERIOD
    } else {
        target + FRAME_PERIOD
    }
}

fn pace_render(mut deadline: Local<Option<Instant>>) {
    let now = Instant::now();
    let target = deadline.unwrap_or(now);
    if target > now {
        std::thread::sleep(target - now);
    }
    *deadline = Some(next_frame_deadline(target, now));
}

fn prepare_title(s: &mut Session) -> anyhow::Result<bool> {
    let show = !s.opts.skip_title && !s.opts.garage && !s.pilot && s.replay.is_none();
    if show {
        s.pause()?;
    }
    Ok(show)
}

pub fn run(mut s: Session) -> anyhow::Result<()> {
    let title = prepare_title(&mut s)?;
    let next = std::rc::Rc::new(std::cell::RefCell::new(None::<std::process::Command>));
    let root = std::env::current_exe()?.parent().unwrap().join("assets");
    let root = if root.is_dir() {
        root
    } else {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
    };
    let outcome = std::rc::Rc::new(std::cell::RefCell::new(None::<String>));
    let mut app = App::new();
    app.insert_non_send(next.clone());
    app.insert_non_send(outcome.clone());
    app.insert_resource(Instruments::new(&s));
    app.insert_resource(View {
        engine_volume: audio::volume(),
        rev_gauge: race_hud::RevGauge::load(),
        paint: coachwork::Paint::load(),
        garage: s.opts.garage,
        title,
        inventory: inventory(&s),
        settings: Some(drive_settings::Settings::new(&s)),
        ..default()
    });
    app.insert_non_send(s)
        .init_resource::<FrameStats>()
        .init_resource::<garage_menu::Menu>()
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
        .add_systems(
            Startup,
            (
                setup,
                title::setup,
                race_hud::setup,
                instruments::setup,
                instruments::setup_map,
                garage_menu::setup,
            ),
        )
        .add_plugins(MaterialPlugin::<circuit_art::Pavement>::default())
        .add_plugins(MaterialPlugin::<circuit_art::Foliage>::default())
        .add_plugins(MaterialPlugin::<lighting::Sky>::default())
        .add_plugins(UiMaterialPlugin::<instruments::CourseProgress>::default())
        .add_plugins(performance::PerformancePlugin)
        .add_systems(FixedUpdate, drive)
        .add_systems(
            Update,
            (
                garage_menu::interact,
                controls,
                title::update.run_if(|view: Res<View>| view.title),
                draw,
                cameras::frame,
                race_hud::update,
                garage_menu::layout,
                garage_menu::labels,
                garage_menu::showroom::preview,
                garage_menu::meters,
                garage_menu::guide,
                garage_menu::live_inputs,
                instruments::graph,
                instruments::update_map,
            )
                .chain(),
        )
        .add_systems(Update, (tag_wheels, animate_wheels, draw_objects))
        .add_plugins(install_close);
    skid_marks::install(&mut app);
    spray::install(&mut app);
    coachwork::install(&mut app);
    cockpit::install(&mut app);
    audio::install(&mut app, &root);
    // Pace after presentation, before Bevy sends the render timestamp to the app.
    app.sub_app_mut(RenderApp)
        .add_systems(Render, pace_render.after(RenderSystems::PostCleanup));
    let status = app.run();
    if let Some(e) = outcome.borrow_mut().take() {
        anyhow::bail!("{e}")
    }
    ensure!(status.is_success(), "game session failed");
    if let Some(mut cmd) = next.borrow_mut().take() {
        use std::os::unix::process::CommandExt;
        return Err(cmd.exec().into());
    }
    Ok(())
}
pub(super) fn pos(t: Track, s: f64, x: f64, y: f32) -> Vec3 {
    let [a, b] = world(t, s, x);
    // In the chase view, forward is +Z and driver-right is -X.
    Vec3::new(-a as f32, y, b as f32)
}
// Legacy cars store unsigned forward gears. The live drivetrain also
// reports neutral and reverse, which would otherwise both display as zero.
fn displayed_gear(car: &Car) -> i8 {
    car.dynamics.as_ref().map_or(car.gear as i8, |d| d.gear)
}

impl Session {
    pub(crate) fn road(&self) -> physics::RoadCondition {
        self.simulation
            .as_ref()
            .map(|sim| sim.config.road)
            .unwrap_or_default()
    }
}

fn setup(
    mut c: Commands,
    s: NonSend<Session>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut surfaces: ResMut<Assets<circuit_art::Pavement>>,
    mut foliage: ResMut<Assets<circuit_art::Foliage>>,
    mut skies: ResMut<Assets<lighting::Sky>>,
) {
    let mut cube = Mesh::from(Cuboid::default());
    cube.generate_tangents()
        .expect("cuboid has UVs and normals");
    let cube = meshes.add(cube);
    let t = s.car.track;
    let road = s.road();
    circuit_art::course(
        &mut c,
        &mut meshes,
        &mut mats,
        &mut surfaces,
        &assets,
        t,
        s.tape.geometry_version.unwrap_or(2),
        road,
    );
    circuit_art::landscape(
        &mut c,
        &mut meshes,
        &mut mats,
        &mut foliage,
        &assets,
        t,
        s.tape.geometry_version.unwrap_or(2),
        road,
    );
    let mat = |m: &mut Assets<StandardMaterial>, rgb: [u8; 3]| {
        m.add(StandardMaterial {
            base_color: Color::srgb_u8(rgb[0], rgb[1], rgb[2]),
            ..default()
        })
    };
    let white = mat(&mut mats, [230, 229, 215]);
    let red = mat(&mut mats, [196, 54, 30]);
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
    // Three, two and one stripe boards mark the approach to the braking sector.
    use drive_sim::geometry::{BOARD_SIZE, POST_SIZE, braking_boards};
    let vec3 = |a: [f64; 3]| Vec3::from_array(a.map(|v| v as f32));
    for board in braking_boards(t) {
        let origin = vec3(board.face);
        let angle = board.yaw as f32;
        let stripes = board.stripes;
        let scale = board.scale as f32;
        block(vec3(board.post), vec3(POST_SIZE) * scale, angle, &pine);
        block(origin, vec3(BOARD_SIZE) * scale, angle, &white);
        for n in 0..stripes {
            let local = Vec3::new((n as f32 - (stripes - 1) as f32 / 2.) * 0.32, 0., -0.09);
            block(
                origin + Quat::from_rotation_y(angle) * (local * scale),
                Vec3::new(0.15, 0.60, 0.05) * scale,
                angle,
                &red,
            );
        }
    }
    for n in 0..if t.has_slalom() { 14 } else { 0 } {
        let at = 182. + n as f64 * 3.5;
        let x = if n % 2 == 0 { -2.7 } else { 2.7 };
        c.spawn((
            WorldObject(n, false),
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
    let car = || {
        (
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/concept.glb"))),
            Transform::default(),
            children![WorldAssetRoot(
                assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/aero.glb"))
            )],
        )
    };
    c.spawn((Vehicle, car()));
    if s.ghost.is_some() {
        c.spawn((
            Ghost,
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("alpine/ghost.glb"))),
            Transform::default(),
        ));
    }
    if s.simulation.as_ref().is_some_and(|s| s.lead.is_some()) {
        c.spawn((
            WorldObject(s.simulation.as_ref().unwrap().cones.len(), true),
            car(),
        ));
    }
    lighting::setup(&mut c, &assets, &mut meshes, &mut skies, road);
}

#[derive(Component)]
struct WheelAnimation {
    owner: Option<usize>,
    corner: usize,
    rolling: bool,
    rest: Transform,
}
fn tag_wheels(
    mut c: Commands,
    parts: Query<(Entity, &Name, &Transform), Added<Name>>,
    parents: Query<&ChildOf>,
    players: Query<(), With<Vehicle>>,
    objects: Query<&WorldObject>,
) {
    for (entity, name, tr) in &parts {
        let rolling = name.starts_with("Rolling ");
        let name = name.strip_prefix("Rolling ").unwrap_or(name.as_str());
        let corner = match name {
            "WheelFrontL" => 0,
            "WheelFrontR" => 1,
            "WheelRearL" => 2,
            "WheelRearR" => 3,
            _ => continue,
        };
        let owner = parents.iter_ancestors(entity).find_map(|e| {
            if players.contains(e) {
                Some(None)
            } else {
                objects.get(e).ok().filter(|o| o.1).map(|o| Some(o.0))
            }
        });
        let Some(owner) = owner else { continue };
        c.entity(entity).insert(WheelAnimation {
            owner,
            corner,
            rolling,
            rest: *tr,
        });
    }
}
// concept.glb wheel centres, measured in BodyUnderside's authored coordinates.
const MODEL_AXLE_SCALE: f32 = 2.6 / (1.485 + 1.314);
const MODEL_SCALE: Vec3 = Vec3::new(1.56 / 1.96, MODEL_AXLE_SCALE, MODEL_AXLE_SCALE);
const MODEL_FORWARD_OFFSET: f32 = (1.485 - 1.314) * 0.5 * MODEL_AXLE_SCALE;
const MODEL_DROP: f32 = 0.05 + 0.3 + 0.38376 * MODEL_AXLE_SCALE;

fn model_origin(com: Vec3, chassis: Quat) -> Vec3 {
    com + chassis * Vec3::new(0., -MODEL_DROP, MODEL_FORWARD_OFFSET)
}

fn model_hub(corner: usize, length: f64) -> Vec3 {
    let [forward, left, height] = physics::ANCHORS[corner];
    Vec3::new(
        left as f32 / MODEL_SCALE.x,
        -(forward as f32 + MODEL_FORWARD_OFFSET) / MODEL_AXLE_SCALE,
        (MODEL_DROP + (height - length) as f32) / MODEL_AXLE_SCALE,
    )
}

fn animate_wheels(
    s: NonSend<Session>,
    time: Res<Time<Fixed>>,
    mut wheels: Query<(&WheelAnimation, &mut Transform)>,
) {
    let alpha = if s.driving == DrivingState::GaragePaused {
        1.
    } else {
        time.overstep_fraction() as f64
    };
    for (part, mut tr) in &mut wheels {
        if let Some(d) = &s.car.dynamics {
            let corner = |state: &physics::VehicleState| match part.owner {
                Some(index) => Some(state.objects.get(index)?.wheels?[part.corner]),
                None => Some(state.wheels[part.corner]),
            };
            let Some(w) = corner(d) else { continue };
            let previous = s.previous.dynamics.as_ref().and_then(corner).unwrap_or(w);
            if part.rolling {
                tr.rotation = part.rest.rotation
                    * Quat::from_rotation_x(
                        (previous.spin + (w.spin - previous.spin) * alpha) as f32,
                    );
            } else {
                tr.rotation = Quat::from_rotation_z(
                    (previous.steer + (w.steer - previous.steer) * alpha) as f32,
                ) * part.rest.rotation;
                let length = previous.length + (w.length - previous.length) * alpha;
                tr.translation = model_hub(part.corner, length);
                // Match the loaded tread radius without narrowing the tyre as load rises.
                let radius = previous.rolling_radius_visual
                    + (w.rolling_radius_visual - previous.rolling_radius_visual) * alpha;
                let radial = radius as f32 / (0.384 * MODEL_AXLE_SCALE);
                tr.scale = part.rest.scale
                    * Vec3::new(
                        physics::R as f32 / (0.384 * MODEL_AXLE_SCALE),
                        radial,
                        radial,
                    );
            }
        } else if part.rolling {
            let metres = s.previous.metres + (s.car.metres - s.previous.metres) * alpha;
            tr.rotation = Quat::from_rotation_x((metres / 0.385) as f32);
        } else if part.corner < 2 {
            tr.rotation = Quat::from_rotation_z(-s.input.steer as f32 * 0.48) * part.rest.rotation;
        }
    }
}
impl View {
    fn open_garage(&mut self, s: &mut Session) {
        self.garage = true;
        if let Err(e) = s.pause() {
            s.detail = e.to_string();
            s.done = true;
        }
        self.settings = Some(drive_settings::Settings::new(s));
        self.inventory = inventory(s);
    }

    fn wait_for_wheel_focus(&mut self, focused: bool, s: &mut Session) -> bool {
        if focused {
            if self.paused_for_focus {
                self.paused_for_focus = false;
                if let Err(e) = s.resume() {
                    let _ = s.disarm();
                    s.detail = e.to_string();
                    s.done = true;
                }
            }
            return false;
        }
        if s.armed && !self.garage && !s.done {
            match s.pause() {
                Ok(()) => self.paused_for_focus = true,
                Err(e) => {
                    s.detail = e.to_string();
                    s.done = true;
                }
            }
        }
        self.paused_for_focus || s.resume_armed
    }
}
fn drive(
    mut timing: ResMut<performance::DriveTiming>,
    mut s: NonSendMut<Session>,
    mut instruments: ResMut<Instruments>,
    mut view: ResMut<View>,
    keys: Res<ButtonInput<KeyCode>>,
    w: Query<&Window, With<PrimaryWindow>>,
) {
    if view.title {
        return;
    }
    if view.wait_for_wheel_focus(w.single().is_ok_and(|w| w.focused), &mut s) {
        return;
    }
    // Update owns garage transitions. Skip any catch-up ticks on the opening frame.
    if keys.just_pressed(KeyCode::KeyG) && s.driving != DrivingState::GaragePaused {
        return;
    }
    let key = |k| u8::from(keys.pressed(k)) as f64;
    let reverse = keys.pressed(KeyCode::KeyS)
        && !keys.pressed(KeyCode::ArrowUp)
        && s.simulation.is_some()
        && s.wheel.is_none();
    let brake = key(KeyCode::ArrowDown);
    let direction = key(KeyCode::ArrowRight) - key(KeyCode::ArrowLeft);
    let steer = if s.simulation.is_some() && s.wheel.is_none() {
        physics::keyboard_steer(direction, s.car.speed, brake)
    } else {
        direction
    };
    let i = Input {
        reverse,
        steer,
        gas: if reverse { 0.45 } else { key(KeyCode::ArrowUp) },
        brake,
        handbrake: key(KeyCode::Space),
        ..Default::default()
    };
    if s.driving == DrivingState::GaragePaused {
        if let Err(e) = s.step(i) {
            s.detail = e.to_string();
            s.done = true;
        }
        return;
    }
    let before = s.car.tick;
    let started = Instant::now();
    if let Err(e) = s.step(i) {
        s.detail = e.to_string();
        let _ = s.disarm();
        s.done = true
    } else if before != s.car.tick {
        timing.record(started.elapsed());
        instruments.record(&s);
    }
}
fn player_finished_lane(s: &Session) -> bool {
    s.done
        && !s.pilot
        && s.replay.is_none()
        && s.car.track.open_lane()
        && s.opts.scenario == Scenario::Lap
        && !s.laps.is_empty()
        && s.detail.is_empty()
}

fn controls(
    mut s: NonSendMut<Session>,
    mut v: ResMut<View>,
    mut instruments: ResMut<Instruments>,
    k: Res<ButtonInput<KeyCode>>,
    menu: Res<garage_menu::Menu>,
    next: NonSend<std::rc::Rc<std::cell::RefCell<Option<std::process::Command>>>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    if v.title {
        return;
    }
    // A wheel session can remain focus-paused without another simulation step.
    if s.cancel.load(Ordering::Relaxed) {
        if s.detail.is_empty() {
            s.detail = "interrupted".into();
        }
        exit.write(AppExit::Success);
        return;
    }
    let pressed = |key| k.just_pressed(key) || menu.clicked == Some(key);
    if v.wait_for_wheel_focus(window.single().is_ok_and(|w| w.focused), &mut s) {
        return;
    }
    if pressed(KeyCode::Backquote) {
        v.clean = false;
        s.opts.performance_panel = !s.opts.performance_panel;
    }
    if v.garage && menu.page == garage_menu::Page::Data {
        if pressed(KeyCode::Digit0) {
            s.opts.performance_details = !s.opts.performance_details;
        }
        if pressed(KeyCode::Digit9) {
            s.opts.no_performance_telemetry = !s.opts.no_performance_telemetry;
        }
    }
    if player_finished_lane(&s) {
        v.clean = false;
        if pressed(KeyCode::Escape) || pressed(KeyCode::Enter) {
            exit.write(AppExit::Success);
        }
        return;
    }
    if pressed(KeyCode::KeyG) {
        if !v.garage {
            v.open_garage(&mut s);
        } else {
            v.garage = false;
            if let Err(e) = s.resume() {
                let _ = s.disarm();
                s.detail = e.to_string();
                s.done = true;
            }
            let elapsed = fixed.overstep();
            fixed.discard_overstep(elapsed);
        }
    }
    if v.garage && v.wizard.is_none() && v.binding.is_none() {
        if menu.page == garage_menu::Page::Drive && (pressed(KeyCode::KeyL) || menu.paint.is_some())
        {
            let paint = menu.paint.unwrap_or_else(|| v.paint.next());
            if let Err(e) = v.paint.choose(paint) {
                v.setup_message = format!("Could not save paint: {e}");
            }
        }
        if menu.page == garage_menu::Page::Drive
            && pressed(KeyCode::KeyH)
            && let Err(e) = v.rev_gauge.toggle()
        {
            v.setup_message = format!("Could not save rev gauge: {e}");
        }
        if menu.page == garage_menu::Page::Drive && pressed(KeyCode::KeyS) {
            v.engine_volume = v.engine_volume.checked_sub(10).unwrap_or(100);
            if let Err(e) = audio::save_volume(v.engine_volume) {
                v.setup_message = format!("Could not save engine volume: {e}");
            }
        }
        if let Some(settings) = &mut v.settings {
            if menu.page == garage_menu::Page::Drive {
                if pressed(KeyCode::KeyR) && !s.opts.legacy_physics {
                    settings.next_surface();
                }
                if settings.has_rpm_leds && pressed(KeyCode::KeyO) {
                    settings.rpm_leds = !settings.rpm_leds;
                }
                if settings.has_display && pressed(KeyCode::KeyY) {
                    settings.gear_display = !settings.gear_display;
                }
            }
            if pressed(KeyCode::F2) {
                settings.course();
            }
            if pressed(KeyCode::F3) {
                settings.controls();
            }
            if pressed(KeyCode::F4) {
                settings.mode();
            }
            if pressed(KeyCode::F5) {
                settings.slot();
            }
            if pressed(KeyCode::F6) {
                match settings.command(&s) {
                    Ok(cmd) => {
                        *next.borrow_mut() = Some(cmd);
                        exit.write(AppExit::Success);
                        return;
                    }
                    Err(e) => v.logging_message = e.to_string(),
                }
            }
        }
    }
    if !v.garage {
        v.wizard = None;
        v.binding = None;
    }
    if v.garage && s.wheel.is_some() && s.replay.is_none() && !s.pilot {
        if menu.page == garage_menu::Page::Wheel && v.wizard.is_none() && v.binding.is_none() {
            for (key, pedal) in [
                (KeyCode::KeyQ, 1),
                (KeyCode::KeyW, 2),
                (KeyCode::KeyE, 3),
                (KeyCode::KeyM, 4),
            ] {
                if pressed(key) {
                    v.setup_message = drive_settings::cycle_axis(&mut s, pedal)
                        .map(|_| format!("Saved to Profile {}", s.opts.profile))
                        .unwrap_or_else(|e| e.to_string());
                }
            }
            if pressed(KeyCode::Backspace) {
                let g = &mut s.garage_sample;
                g.input_peaks = g.calibrated;
                g.peaks = [
                    g.mapped.gas,
                    g.mapped.brake,
                    g.mapped.clutch,
                    g.mapped.handbrake,
                ];
            }
            if pressed(KeyCode::KeyN) && s.opts.handbrake_axis.is_some() {
                s.handbrake_inverted = !s.handbrake_inverted;
                if let Err(e) = drive_settings::save(&s) {
                    s.handbrake_inverted = !s.handbrake_inverted;
                    v.setup_message = e.to_string();
                }
            }
            if pressed(KeyCode::KeyI) && s.opts.clutch_axis.is_some() {
                s.clutch_inverted = !s.clutch_inverted;
                if let Err(e) = drive_settings::save(&s) {
                    s.clutch_inverted = !s.clutch_inverted;
                    v.setup_message = e.to_string();
                }
            }
            for (key, pedal) in [(KeyCode::F7, 1), (KeyCode::F8, 2)] {
                if pressed(key) {
                    v.setup_message = drive_settings::toggle_pedal(&mut s, pedal)
                        .map(|_| format!("Saved to Profile {}", s.opts.profile))
                        .unwrap_or_else(|e| format!("Profile could not be saved: {e}"));
                }
            }
        }
        if pressed(KeyCode::KeyK) || pressed(KeyCode::KeyP) {
            if let Err(e) = s.disarm() {
                s.detail = e.to_string();
                s.done = true;
            }
            v.wizard = pressed(KeyCode::KeyK).then(calibrate::Wizard::default);
            v.binding = pressed(KeyCode::KeyP).then(Vec::new);
            if v.binding.is_some() {
                match s.wheel.as_ref().unwrap().0.get_key_state() {
                    Ok(held) => v.binding_baseline = held.iter().map(|k| k.0).collect(),
                    Err(e) => {
                        v.binding = None;
                        v.setup_message = e.to_string();
                        return;
                    }
                }
            }
            v.setup_message.clear();
        }
        if pressed(KeyCode::Enter) {
            let device = &s.wheel.as_ref().unwrap().0;
            if let Some(wizard) = &mut v.wizard {
                match wizard.sample(device) {
                    Ok(Some(cal)) => {
                        if s.opts
                            .clutch_axis
                            .is_some_and(|axis| cal.axes.contains(&axis))
                        {
                            s.opts.clutch_axis = None;
                        }
                        if s.opts
                            .handbrake_axis
                            .is_some_and(|axis| cal.axes.contains(&axis))
                        {
                            s.opts.handbrake_axis = None;
                        }
                        s.calibration = Some(cal);
                        v.wizard = None;
                        v.setup_message = drive_settings::save(&s)
                            .map(|_| {
                                format!(
                                    "Saved profile {}: axes {:?}",
                                    s.opts.profile,
                                    s.calibration.as_ref().unwrap().axes
                                )
                            })
                            .unwrap_or_else(|e| format!("Applied; saving failed: {e}"));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        v.wizard = None;
                        v.setup_message = e.to_string();
                    }
                }
            } else if v.binding.is_some() {
                match device.get_key_state() {
                    Ok(state) => {
                        let keys: Vec<_> = state
                            .iter()
                            .map(|k| k.0)
                            .filter(|k| !v.binding_baseline.contains(k))
                            .collect();
                        let binding = v.binding.as_mut().unwrap();
                        if keys.len() == 1 && !binding.contains(&keys[0]) {
                            binding.push(keys[0]);
                            if binding.len() == 2 {
                                s.opts.paddles = std::mem::take(binding);
                                s.paddle_down = [false, true];
                                v.binding = None;
                                v.setup_message = drive_settings::save(&s)
                                    .map(|_| format!("Saved paddles {:?}", s.opts.paddles))
                                    .unwrap_or_else(|e| format!("Applied; saving failed: {e}"));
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
        if v.garage && pressed(KeyCode::KeyX) {
            s.opts.shift_feel = if s.opts.shift_feel >= 100 {
                0
            } else {
                (s.opts.shift_feel + 25).min(100)
            };
            let tick = s.car.tick;
            let strength = s.opts.shift_feel;
            s.tape.shift_feel_changes.insert(tick, strength);
        }
        if pressed(KeyCode::BracketLeft) {
            s.opts.gain = s.opts.gain.saturating_sub(10);
            changed = true
        }
        if pressed(KeyCode::BracketRight) {
            s.opts.gain = (s.opts.gain + 10).min(100);
            changed = true;
        }
        if pressed(KeyCode::KeyF) {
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
    if v.engineering && !v.garage && !v.clean {
        if pressed(KeyCode::KeyD) {
            instruments.by_distance = !instruments.by_distance;
        }
        if pressed(KeyCode::KeyH) {
            instruments.channel = (instruments.channel + 1) % 8;
        }
    }
    if v.garage && s.opts.out.is_none() && (pressed(KeyCode::KeyT) || pressed(KeyCode::KeyU)) {
        match drive_settings::recording_directory() {
            Ok(dir) => s.opts.out = Some(dir),
            Err(e) => {
                v.logging_message = e.to_string();
                return;
            }
        }
    }
    if v.garage {
        let keys = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
        ];
        for (key, ch) in keys.into_iter().zip(report::CHANNELS) {
            if pressed(key) {
                let mut selected = s
                    .opts
                    .channels
                    .take()
                    .unwrap_or_else(|| report::CHANNELS.to_vec());
                if selected.contains(&ch) {
                    selected.retain(|v| *v != ch)
                } else {
                    selected.push(ch)
                }
                s.opts.channels = if selected.len() == 8 {
                    None
                } else {
                    Some(selected)
                };
            }
        }
        if pressed(KeyCode::KeyU) {
            v.logging_message = s
                .toggle_capture()
                .unwrap_or_else(|e| format!("Capture: {e}"));
        }
    }
    if v.garage
        && pressed(KeyCode::KeyT)
        && let Some(dir) = &s.opts.out
    {
        if s.stream.is_none() {
            match fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(dir.join("telemetry.jsonl"))
                .and_then(telemetry::Recorder::new)
            {
                Ok(f) => {
                    s.stream = Some(f);
                    s.opts.telemetry = true;
                }
                Err(e) => v.logging_message = format!("Could not start logging: {e}"),
            }
        } else {
            s.opts.telemetry = !s.opts.telemetry;
        }
    }
    if !v.garage && pressed(KeyCode::KeyV) {
        v.clean = !v.clean;
    }
    if !v.garage && pressed(KeyCode::Tab) {
        v.clean = false;
        v.engineering = !v.engineering
    }
    if pressed(KeyCode::KeyC) {
        v.camera_mode = v.camera_mode.next();
    }
    let reset = pressed(KeyCode::KeyR) && !v.garage && s.replay.is_none();
    if reset && s.simulation.is_some() {
        let tick = s.car.tick;
        s.tape.recoveries.insert(tick);
    } else if reset && s.stream.is_none() {
        if let Err(e) = s.clear_forces_for_reset() {
            s.detail = e.to_string();
            s.done = true
        } else {
            instruments.restart();
            s.car = Car::new(s.opts.track);
            let track = s.opts.track;
            if let Some(sim) = &mut s.simulation {
                let config = sim.config;
                *sim = physics::Simulator::with_geometry(track, config, sim.geometry_version());
            }
            if let Some(sim) = &s.simulation {
                s.car.dynamics = Some(sim.state.clone());
            }
            s.previous = s.car.clone();
            s.hash = blake3::Hasher::new();
            s.tape.inputs.clear();
            s.tape.mixer_resets.clear();
            s.tape.changes.clear();
            let strength = s.opts.shift_feel;
            s.tape.shift_feel_changes = [(0, strength)].into();
            s.tape.damping_changes.clear();
            let damping = s.damping;
            s.tape.damping_changes.insert(0, damping);
            s.tape.gain = s.opts.gain;
            s.tape.solo = s.opts.solo;
            s.timing = Default::default();
            s.laps.clear();
            s.sectors.clear();
            s.submissions = 0;
            s.calls = 0;
            if let Some(sim) = &mut s.ghost_simulation {
                *sim = physics::Simulator::with_geometry(
                    sim.track(),
                    sim.config,
                    sim.geometry_version(),
                );
            }
            if let Some((g, _)) = &mut s.ghost {
                *g = Car::new(g.track)
            }
        }
    }
    if pressed(KeyCode::F1)
        && !v.garage
        && !s.done
        && s.backend != Backend::Trace
        && window.single().is_ok_and(|w| w.focused)
    {
        let result = if s.armed { s.disarm() } else { s.rearm() };
        if let Err(e) = result {
            s.detail = e.to_string();
            s.done = true
        }
    }
    if pressed(KeyCode::Escape) || s.done {
        exit.write(AppExit::Success);
    }
}
fn install_close(app: &mut App) {
    // WindowPlugin can emit AppExit in Last, after an unordered save has already run.
    app.add_systems(Last, close.in_set(bevy::app::OnAppExitSystems));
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
fn draw_objects(
    s: NonSend<Session>,
    time: Res<Time<Fixed>>,
    mut objects: Query<(&WorldObject, &mut Transform)>,
) {
    let Some(state) = &s.car.dynamics else {
        return;
    };
    let alpha = if s.driving == DrivingState::GaragePaused {
        1.
    } else {
        time.overstep_fraction()
    };
    for (object, mut tr) in &mut objects {
        let Some(now) = state.objects.get(object.0) else {
            continue;
        };
        let prev = s
            .previous
            .dynamics
            .as_ref()
            .and_then(|d| d.objects.get(object.0))
            .unwrap_or(now);
        let vec = |v: [f64; 3]| Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32);
        let quat =
            |q: [f64; 4]| Quat::from_xyzw(q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32);
        let q = quat(prev.orientation).slerp(quat(now.orientation), alpha);
        let centre = vec(prev.position).lerp(vec(now.position), alpha);
        tr.translation = if object.1 {
            tr.scale = MODEL_SCALE;
            model_origin(centre, q)
        } else {
            centre - q * Vec3::Y * 0.25
        };
        tr.rotation = if object.1 {
            q * Quat::from_rotation_y(std::f32::consts::PI)
        } else {
            q
        };
    }
}
fn car_pose(car: &Car) -> (Vec3, Quat) {
    if let Some(d) = &car.dynamics {
        let q = d.orientation;
        let q = Quat::from_xyzw(q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32);
        let p = Vec3::new(
            d.position[0] as f32,
            d.position[1] as f32,
            d.position[2] as f32,
        );
        let p = model_origin(p, q);
        // The visual asset faces +Z. This correction belongs only at its scene root.
        (p, q * Quat::from_rotation_y(std::f32::consts::PI))
    } else {
        (
            pos(car.track, car.s, car.x, 0.051),
            Quat::from_rotation_y(-(direction(car.track, car.s) + car.yaw) as f32),
        )
    }
}
fn draw(
    frames: Res<Time<Real>>,
    mut stats: ResMut<FrameStats>,
    mut bars: Query<(&Bar, &mut Node)>,
    time: Res<Time<Fixed>>,
    s: NonSend<Session>,
    v: Res<View>,
    mut actors: Query<
        (&mut Transform, Option<&Vehicle>, Option<&Ghost>),
        Or<(With<Vehicle>, With<Ghost>)>,
    >,
) {
    if s.opts.out.is_some() && stats.0.len() < 500000 {
        stats.0.push(frames.delta_secs() * 1000.)
    }
    for (bar, mut node) in &mut bars {
        let value = [(s.input.steer + 1.) / 2., s.input.gas, s.input.brake][bar.0];
        node.width = px((180. * value) as f32);
        node.display = if v.engineering && !v.garage && !v.clean {
            Display::Flex
        } else {
            Display::None
        };
    }
    let car = &s.car;
    let alpha = if s.driving == DrivingState::GaragePaused {
        1.
    } else {
        time.overstep_fraction()
    };
    let (old_p, old_q) = car_pose(&s.previous);
    let (new_p, new_q) = car_pose(car);
    let p = old_p.lerp(new_p, alpha);
    let rotation = old_q.slerp(new_q, alpha);
    for (mut tr, vehicle, ghost) in &mut actors {
        if vehicle.is_some() {
            tr.translation = p;
            tr.rotation = rotation;
            tr.scale = if car.dynamics.is_some() {
                MODEL_SCALE
            } else {
                Vec3::ONE
            };
        } else if ghost.is_some() {
            if let Some((g, _)) = &s.ghost {
                let (gp, gq) = car_pose(g);
                tr.translation = gp;
                // Fade the silhouette out as the two cars coincide.
                tr.scale = if g.dynamics.is_some() {
                    MODEL_SCALE
                } else {
                    Vec3::ONE
                } * ((tr.translation.distance(p) - 1.4) / 1.8).clamp(0.001, 1.);
                tr.rotation = gq
            }
        }
    }
}

/// Logical coordinates inside art/hud.svg. The shipped texture is rendered at 2x.
pub(super) fn graphic(sheet: &Handle<Image>, [x, y, w, h]: [f32; 4]) -> ImageNode {
    ImageNode {
        image_mode: bevy::ui::widget::NodeImageMode::Stretch,
        rect: Some(Rect::new(2. * x, 2. * y, 2. * (x + w), 2. * (y + h))),
        ..ImageNode::new(sheet.clone())
    }
}

#[cfg(test)]
mod driving_view_tests {
    use super::*;
    #[test]
    fn render_deadlines_hold_phase_through_jitter_and_reset_after_stalls() {
        let start = Instant::now();
        let target = start + FRAME_PERIOD;
        let next = target + FRAME_PERIOD;
        assert_eq!(next_frame_deadline(target, start), next);
        assert_eq!(
            next_frame_deadline(target, target + Duration::from_millis(1)),
            next
        );
        let late = target + Duration::from_millis(50);
        assert_eq!(next_frame_deadline(target, late), late + FRAME_PERIOD);
    }

    #[test]
    fn closing_last_window_saves_the_drive_in_the_exit_frame() {
        let path = std::env::temp_dir().join(format!("ftd-close-{}.ftd", std::process::id()));
        let mut session = crate::session_tests::session(false, false);
        session.opts.record = Some(path.clone());
        session.step(Input::default()).unwrap();
        let mut app = App::new();
        app.insert_non_send(session)
            .insert_non_send(std::rc::Rc::new(std::cell::RefCell::new(None::<String>)))
            .init_resource::<FrameStats>()
            .add_plugins(WindowPlugin {
                primary_window: None,
                ..default()
            })
            .add_plugins(install_close);
        let window = app.world_mut().spawn(Window::default()).id();
        app.update();
        assert!(app.should_exit().is_none());
        app.world_mut().despawn(window);
        app.update();
        assert!(app.should_exit().is_some());
        let tape: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(tape["inputs"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn title_keeps_the_clock_and_forces_idle_until_start() {
        let mut s = crate::session_tests::session(false, false);
        s.armed = true;
        assert!(prepare_title(&mut s).unwrap());
        assert!(!s.armed && s.resume_armed);
        assert!(s.driving == DrivingState::GaragePaused);
        assert_eq!(s.car.tick, 0);
        s.resume().unwrap();
        assert!(s.armed && s.driving == DrivingState::Driving);
        s.disarm().unwrap();
    }

    #[test]
    fn title_never_interrupts_the_garage_an_automated_run_or_a_restart() {
        let mut s = crate::session_tests::session(true, false);
        assert!(!prepare_title(&mut s).unwrap());
        s.opts.garage = false;
        s.pilot = true;
        assert!(!prepare_title(&mut s).unwrap());
        s.pilot = false;
        s.replay = Some(Vec::new());
        assert!(!prepare_title(&mut s).unwrap());
        s.replay = None;
        s.opts.record = None;
        let command = drive_settings::Settings::new(&s).command(&s).unwrap();
        let crate::Command::Play(opts) =
            Cli::parse_from(std::iter::once(command.get_program()).chain(command.get_args()))
                .command
        else {
            panic!()
        };
        s.opts = opts;
        assert!(!prepare_title(&mut s).unwrap());
    }

    #[test]
    fn wheel_focus_pauses_and_resumes_without_opening_the_garage() {
        let mut s = crate::session_tests::session(false, false);
        s.armed = true;
        let mut view = View::default();
        assert!(view.wait_for_wheel_focus(false, &mut s));
        assert!(!s.armed && !view.garage);
        assert!(!view.wait_for_wheel_focus(true, &mut s));
        assert!(view.wait_for_wheel_focus(false, &mut s));
        assert!(!view.garage && s.resume_armed && !s.armed);
        assert!(!view.wait_for_wheel_focus(true, &mut s));
        assert!(s.armed);
        view.open_garage(&mut s);
        assert!(view.wait_for_wheel_focus(false, &mut s));
        assert!(!view.wait_for_wheel_focus(true, &mut s));
        assert!(view.garage && !s.armed);
        s.resume().unwrap();
        view.garage = false;
        s.disarm().unwrap();
        assert!(!view.wait_for_wheel_focus(false, &mut s));
        assert!(!view.wait_for_wheel_focus(true, &mut s));
        assert!(!s.armed);
    }

    #[test]
    fn resting_hubs_fit_the_four_authored_wheel_arches() {
        for (i, (x, y)) in [
            (0.9755, -1.4857),
            (-0.9767, -1.4840),
            (0.9825, 1.3141),
            (-0.9817, 1.3141),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(model_hub(i, 0.3).distance(Vec3::new(x, y, 0.38376)) < 0.006);
        }
    }
    #[test]
    fn positive_lateral_offset_is_on_the_drivers_right() {
        for track in [
            Track::Circuit,
            Track::Proving,
            Track::Classic,
            Track::Handling,
        ] {
            for s in [0., 52., 164., 280.] {
                let centre = pos(track, s, 0., 0.);
                let forward = (pos(track, s + 0.01, 0., 0.) - centre).normalize();
                let right = forward.cross(Vec3::Y);
                assert!((pos(track, s, 1., 0.) - centre).dot(right) > 0.99);
            }
        }
    }
}
