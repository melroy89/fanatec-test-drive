//! Visual diagnostics. Frame intervals come from Bevy's real-time clock.
mod sensors;

use bevy::{
    diagnostic::{
        DiagnosticsStore, FrameTimeDiagnosticsPlugin as Frame,
        SystemInformationDiagnosticsPlugin as SystemInfo,
    },
    prelude::*,
    render::{
        render_resource::{AsBindGroup, Buffer, BufferInitDescriptor, BufferUsages},
        renderer::{RenderDevice, RenderQueue},
    },
    shader::ShaderRef,
    tasks::{IoTaskPool, Task, futures::check_ready},
};
use std::time::Duration;

const HISTORY: usize = 240;

const SLOW_MS: f64 = 25.;

pub(super) struct PerformancePlugin;

impl Plugin for PerformancePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            Frame::new(HISTORY),
            SystemInfo,
            UiMaterialPlugin::<GraphMaterial>::default(),
        ))
        .init_resource::<DriveTiming>()
        .init_resource::<Panel>()
        .add_systems(Last, (update_graphs, refresh));
    }
}

#[derive(Resource, Default)]
pub(super) struct DriveTiming {
    steps: u32,
    elapsed: Duration,
}

impl DriveTiming {
    pub(super) fn record(&mut self, elapsed: Duration) {
        self.steps += 1;
        self.elapsed += elapsed;
    }
}

#[derive(Resource, Default)]
struct Panel {
    sensor_time: Option<f64>,
    next_text: Duration,
    next_sample: Duration,
    pending: Option<Task<sensors::Sensors>>,
    sensors: sensors::Sensors,
    peak_steps: u32,
    peak_sim_ms: f64,
}

#[derive(Component)]
struct PanelRoot;
#[derive(Component)]
struct DetailBlock;
#[derive(Component)]
struct DetailColumn(bool);
#[derive(Component)]
enum Readings {
    Labels,
    Primary,
    Secondary,
}
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub(super) struct GraphMaterial {
    #[storage(0, read_only, buffer)]
    intervals: Buffer,
    #[uniform(1)]
    fps_plot: u32,
}

impl UiMaterial for GraphMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/performance_graph.wgsl".into()
    }
}

#[derive(Resource)]
pub(super) struct Graphs {
    buffer: Buffer,
    bytes: [u8; HISTORY * 4],
    materials: [Handle<GraphMaterial>; 2],
    visible_last_frame: bool,
}

impl Graphs {
    pub(super) fn new(device: &RenderDevice, materials: &mut Assets<GraphMaterial>) -> Self {
        let bytes = [0; HISTORY * 4];
        let buffer = device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("HUD frame intervals"),
            contents: &bytes,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let materials = [1, 0].map(|fps_plot| {
            materials.add(GraphMaterial {
                intervals: buffer.clone(),
                fps_plot,
            })
        });
        Self {
            buffer,
            bytes,
            materials,
            visible_last_frame: false,
        }
    }
}

fn update_graphs(
    session: NonSend<super::Session>,
    view: Res<super::View>,
    time: Res<Time<Real>>,
    mut graphs: ResMut<Graphs>,
    queue: Res<RenderQueue>,
) {
    if !session.opts.performance_panel || view.garage || view.clean {
        graphs.visible_last_frame = false;
        return;
    }
    if !graphs.visible_last_frame {
        graphs.bytes.fill(0);
        graphs.visible_last_frame = true;
    }
    graphs.bytes.copy_within(4.., 0);
    graphs.bytes[(HISTORY - 1) * 4..].copy_from_slice(&(time.delta_secs() * 1000.).to_le_bytes());
    queue.write_buffer(&graphs.buffer, 0, &graphs.bytes);
}

pub(super) fn spawn(parent: &mut ChildSpawnerCommands, font: &Handle<Font>, graphs: &Graphs) {
    parent
        .spawn((
            PanelRoot,
            Node {
                display: Display::None,
                padding: UiRect::all(px(9)),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::srgba(0.035, 0.059, 0.10, 0.90)),
        ))
        .with_children(|panel| {
            let style = |size| TextFont {
                font: font.clone().into(),
                font_size: FontSize::Px(size),
                ..default()
            };
            let muted = TextColor(Color::srgb(0.76, 0.80, 0.84));
            let row = || Node {
                width: px(240),
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            };
            let readings = |panel: &mut ChildSpawnerCommands, detailed: bool| {
                let mut block = panel.spawn(row());
                if detailed {
                    block.insert((
                        DetailBlock,
                        Node {
                            display: Display::None,
                            margin: UiRect::top(px(7)),
                            border: UiRect::top(px(1)),
                            padding: UiRect::top(px(5)),
                            ..row()
                        },
                        BorderColor::all(Color::srgba(0.65, 0.72, 0.80, 0.35)),
                    ));
                }
                block.with_children(|columns| {
                    for column in [Readings::Labels, Readings::Primary, Readings::Secondary] {
                        let label = matches!(column, Readings::Labels);
                        columns.spawn((
                            DetailColumn(detailed),
                            column,
                            Text::default(),
                            if label {
                                TextLayout::no_wrap()
                            } else {
                                TextLayout::justify(Justify::Right)
                            },
                            style(if detailed { 15. } else { 16. }),
                            if label {
                                muted.clone()
                            } else {
                                TextColor(Color::WHITE)
                            },
                        ));
                    }
                });
            };
            readings(panel, false);
            for (kind, label, range) in [
                (&graphs.materials[0], "Average FPS", "0–144 FPS"),
                (&graphs.materials[1], "Frame time", "0–50 ms"),
            ] {
                panel
                    .spawn(Node {
                        margin: UiRect::top(px(7)),
                        ..row()
                    })
                    .with_children(|header| {
                        header.spawn((Text::new(label), style(14.), TextColor(Color::WHITE)));
                        header.spawn((Text::new(range), style(14.), muted.clone()));
                    });
                panel.spawn((
                    Node {
                        width: px(240),
                        height: px(34),
                        ..default()
                    },
                    MaterialNode(kind.clone()),
                ));
            }
            readings(panel, true);
        });
}

fn reading(value: Option<f64>, decimals: usize, unit: &str) -> String {
    value.map_or_else(|| "N/A".into(), |v| format!("{v:.decimals$}{unit}"))
}

fn refresh(
    mut session: NonSendMut<super::Session>,
    view: Res<super::View>,
    mut root: Single<&mut Node, (With<PanelRoot>, Without<DetailBlock>)>,
    mut detail: Single<&mut Node, With<DetailBlock>>,
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    adapter: Res<bevy::render::renderer::RenderAdapterInfo>,
    mut panel: ResMut<Panel>,
    mut timing: ResMut<DriveTiming>,
    mut columns: Query<(&DetailColumn, &Readings, &mut Text)>,
) {
    let frame = std::mem::take(&mut *timing);
    let visible = session.opts.performance_panel && !view.garage && !view.clean;
    let recording = session.opts.telemetry
        && session.stream.is_some()
        && !session.opts.no_performance_telemetry
        && !view.garage;
    let display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    if root.display != display {
        root.display = display;
        panel.next_text = Duration::ZERO;
    }
    if !recording {
        session.performance_sample = None;
    }
    if !visible && !recording {
        return;
    }
    let now = time.elapsed();
    panel.peak_steps = panel.peak_steps.max(frame.steps);
    panel.peak_sim_ms = panel.peak_sim_ms.max(frame.elapsed.as_secs_f64() * 1000.);
    if let Some(sample) = panel.pending.as_mut().and_then(check_ready) {
        panel.sensor_time = Some(now.as_secs_f64());
        panel.sensors = sample;
        panel.pending = None;
    }
    if now >= panel.next_sample && panel.pending.is_none() {
        let pci_id = adapter.device_pci_bus_id.clone();
        panel.pending = Some(IoTaskPool::get().spawn(async move { sensors::sample(&pci_id) }));
        panel.next_sample = now + Duration::from_secs(1);
    }
    if now < panel.next_text {
        return;
    }
    panel.next_text = now + Duration::from_millis(250);
    let value =
        |path: &bevy::diagnostic::DiagnosticPath| diagnostics.get(path).and_then(|d| d.value());
    let samples: Vec<_> = diagnostics
        .get(&Frame::FRAME_TIME)
        .into_iter()
        .flat_map(|d| d.values().copied())
        .collect();
    let pct = |v| reading(v, 0, "%");
    let temp = |v| reading(v, 0, "°C");
    let (p99, slow) = frame_summary(&samples);
    let count = samples.len();
    let peak_ms = std::mem::take(&mut panel.peak_sim_ms);
    let peak_steps = std::mem::take(&mut panel.peak_steps);
    let hw = &panel.sensors;
    if recording {
        session.performance_sample = Some(serde_json::json!({
            "sample_tick": session.car.tick, "elapsed_s": now.as_secs_f64(),
            "sensors_updated_s": panel.sensor_time, "fps": value(&Frame::FPS),
            "frame_ms": value(&Frame::FRAME_TIME), "p99_ms": p99,
            "slow_frames_over_25ms": slow, "window_frames": count,
            "peak_drive_ms": peak_ms, "max_steps_per_frame": peak_steps,
            "system_cpu_pct": value(&SystemInfo::SYSTEM_CPU_USAGE), "process_cpu_pct": value(&SystemInfo::PROCESS_CPU_USAGE),
            "system_ram_pct": value(&SystemInfo::SYSTEM_MEM_USAGE), "process_ram_gib": value(&SystemInfo::PROCESS_MEM_USAGE),
            "cpu_temp_c": hw.cpu, "gpu_busy_pct": hw.gpu, "gpu_edge_c": hw.edge,
            "gpu_hotspot_c": hw.hotspot, "gpu_memory_c": hw.memory_temp, "vram_used_gib": hw.vram, "vram_total_gib": hw.capacity
        }));
    }
    if !visible {
        return;
    }
    let summary = [
        (
            "Frame",
            reading(value(&Frame::FPS), 0, " FPS"),
            reading(value(&Frame::FRAME_TIME), 1, " ms"),
        ),
        ("GPU", pct(hw.gpu), temp(hw.edge)),
        (
            "CPU",
            pct(value(&SystemInfo::SYSTEM_CPU_USAGE)),
            temp(hw.cpu),
        ),
    ];
    let expanded = session.opts.performance_details;
    let mode = if expanded {
        Display::Flex
    } else {
        Display::None
    };
    if detail.display != mode {
        detail.display = mode;
    }
    let details = expanded.then(|| {
        [
            ("Frame p99", String::new(), reading(p99, 1, " ms")),
            ("Frames >25 ms", String::new(), format!("{slow} / {count}")),
            (
                "Game",
                pct(value(&SystemInfo::PROCESS_CPU_USAGE)),
                reading(value(&SystemInfo::PROCESS_MEM_USAGE), 2, " GiB"),
            ),
            (
                "System RAM",
                String::new(),
                pct(value(&SystemInfo::SYSTEM_MEM_USAGE)),
            ),
            (
                "VRAM",
                String::new(),
                format!(
                    "{} / {}",
                    reading(hw.vram, 1, ""),
                    reading(hw.capacity, 1, " GiB")
                ),
            ),
            ("Hotspot / VRAM", temp(hw.hotspot), temp(hw.memory_temp)),
            (
                "Sim peak",
                reading(Some(peak_ms), 2, " ms"),
                format!("{peak_steps} steps"),
            ),
        ]
    });
    for (group, column, mut text) in &mut columns {
        let rows: &[_] = if group.0 {
            let Some(details) = &details else { continue };
            details
        } else {
            &summary
        };
        let contents = rows
            .iter()
            .map(|(label, primary, secondary)| match column {
                Readings::Labels => *label,
                Readings::Primary => primary.as_str(),
                Readings::Secondary => secondary.as_str(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        if text.0 != contents {
            text.0 = contents;
        }
    }
}

fn frame_summary(samples: &[f64]) -> (Option<f64>, usize) {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let rank = (99 * sorted.len()).div_ceil(100);
    (
        rank.checked_sub(1).map(|i| sorted[i]),
        sorted.iter().filter(|&&ms| ms > SLOW_MS).count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percentile_and_hitch_count_handle_spikes_and_startup() {
        assert_eq!(frame_summary(&[]), (None, 0));
        let mut frames = vec![10.; 100];
        frames[0] = 50.;
        frames[1] = 25.;
        assert_eq!(frame_summary(&frames), (Some(25.), 1));
    }
}
