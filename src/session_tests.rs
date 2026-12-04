//! Session boundary regressions, including a real elapsed-time pause when requested.
use super::*;
pub(super) fn session(garage: bool, telemetry: bool) -> Session {
    let Command::Run(mut opts) = Cli::parse_from([
        "ftd",
        "run",
        "--headless",
        "--track",
        "proving",
        "--ticks",
        "12000",
    ])
    .command
    else {
        unreachable!()
    };
    opts.garage = garage;
    opts.telemetry = telemetry;
    opts.record = Some(std::env::temp_dir().join("ftd-test-unwritten.ftd"));
    Session::new(opts, None, false).unwrap()
}
fn snapshot(s: &Session) -> Vec<u8> {
    serde_json::to_vec(&(
        &s.car,
        &s.tape.inputs,
        &s.laps,
        &s.sectors,
        &s.prev,
        s.hash.clone().finalize().to_string(),
        s.calls,
        s.submissions,
    ))
    .unwrap()
}
#[test]
fn garage_pause_freezes_drive_and_resume_matches_control() {
    let mut trace = vec![];
    for telemetry in [false, true] {
        let mut a = session(false, telemetry);
        let mut b = session(false, telemetry);
        let turn = Input {
            gas: 0.6,
            steer: 0.12,
            ..Default::default()
        };
        for _ in 0..240 {
            a.step(turn).unwrap();
            b.step(turn).unwrap();
        }
        a.pause().unwrap();
        b.pause().unwrap();
        let frozen = snapshot(&a);
        let entry = serde_json::to_value(&a.car).unwrap();
        b.resume().unwrap();
        let start = Instant::now();
        let wall = std::env::var_os("FTD_REAL_PAUSE").is_some() && telemetry;
        // Keep the 30-second trace for qualification. A normal test samples one second.
        let samples = if std::env::var_os("FTD_PAUSE_TRACE").is_some() {
            3600
        } else {
            HZ
        };
        let mut count = 0;
        loop {
            let raw = Input {
                gas: if count % 2 == 0 { 1. } else { 0. },
                steer: (count as f64 * 0.1).sin(),
                shift: 1,
                ..Default::default()
            };
            a.step(raw).unwrap();
            assert_eq!(a.garage_sample.mapped.gas, raw.gas);
            assert_eq!(a.garage_sample.mapped.steer, raw.steer);
            assert_eq!(
                snapshot(&a),
                frozen,
                "paused state changed at sample {count}"
            );
            count += 1;
            if wall {
                if start.elapsed() >= Duration::from_secs(30) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            } else if count == samples {
                break;
            }
        }
        a.resume().unwrap();
        assert_eq!(
            serde_json::to_vec(&a.previous).unwrap(),
            serde_json::to_vec(&a.car).unwrap()
        );
        let exit = serde_json::to_value(&a.car).unwrap();
        for tick in 0..120 {
            let i = Input {
                gas: 0.3,
                steer: -0.1,
                shift: if tick == 60 { 1 } else { 0 },
                ..Default::default()
            };
            a.step(i).unwrap();
            b.step(i).unwrap();
            assert_eq!(snapshot(&a), snapshot(&b), "first divergent tick {tick}");
        }
        trace.push(serde_json::json!({"entry":entry,"exit":exit,"wall_seconds":start.elapsed().as_secs_f64(),"live_samples":count,"telemetry":telemetry,"equivalent_resume_ticks":120}));
        for _ in 0..3 {
            a.pause().unwrap();
            a.step(Input::default()).unwrap();
            a.resume().unwrap();
        }
        a.pause().unwrap();
        a.resume_armed = true;
        a.disarm().unwrap();
        a.resume().unwrap();
        assert!(!a.armed);
    }
    if let Some(path) = std::env::var_os("FTD_PAUSE_TRACE") {
        fs::write(path, serde_json::to_vec_pretty(&trace).unwrap()).unwrap();
    }
}
#[test]
fn direct_garage_launch_starts_frozen_and_services_cancellation() {
    let mut s = session(true, false);
    let before = snapshot(&s);
    for _ in 0..120 {
        s.step(Input {
            gas: 1.,
            shift: 1,
            ..Default::default()
        })
        .unwrap();
    }
    assert_eq!(snapshot(&s), before);
    assert_eq!(s.car.tick, 0);
    assert!(!s.armed);
    s.resume().unwrap();
    s.step(Input {
        gas: 0.5,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(s.car.tick, 1);
}
#[test]
fn legacy_recordings_retain_the_original_physics() {
    let tape = load(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/reference-lap.ftd"
    )))
    .unwrap();
    assert_eq!(tape.version, 1);
    let mut s = session(false, false);
    let mut reference = Car::new(tape.track);
    s = Session::new(s.opts, Some(tape.clone()), false).unwrap();
    assert!(s.simulation.is_none());
    for i in tape.inputs.iter().take(240) {
        reference.step(*i);
        s.step(Input::default()).unwrap();
    }
    assert_eq!(
        serde_json::to_vec(&s.car).unwrap(),
        serde_json::to_vec(&reference).unwrap()
    );
}

#[test]
fn recovery_across_finish_never_completes_the_open_lane() {
    let mut session = session(false, false);
    session.simulation.as_mut().unwrap().recover(LENGTH);
    session.step(Input::default()).unwrap();
    assert!(session.laps.is_empty());
    assert!(session.sectors.is_empty());
    assert!(!session.done);
}

#[test]
fn pedal_dead_zones_rescale_the_usable_pressure_range() {
    let range = PedalRange {
        release: 5,
        full: 65,
    };
    for (travel, expected) in [(0., 0.), (0.05, 0.), (0.35, 0.5), (0.65, 1.), (1., 1.)] {
        assert!((range.apply(travel) - expected).abs() < 1e-12);
    }
    for full in [4, 5] {
        let range = PedalRange { release: 5, full };
        assert_eq!(range.apply(0.05), 0.);
        assert_eq!(range.apply(0.06), 1.);
    }
}

#[cfg(feature = "visual")]
#[test]
#[ignore = "requires FTD_TEST_WHEEL with rev LEDs and gear display"]
fn next_drive_preserves_independent_auxiliary_selections() {
    let path = PathBuf::from(std::env::var_os("FTD_TEST_WHEEL").unwrap());
    let mut s = session(true, false);
    s.opts.record = None;
    let mut settings = drive_settings::Settings::new(&s);
    assert!(!settings.has_display && !settings.has_rpm_leds);
    settings.controls();
    assert!(settings.rpm_leds && settings.gear_display);
    s.opts.wheel = Some(path);
    let mut settings = drive_settings::Settings::new(&s);
    assert!(settings.has_display && settings.has_rpm_leds);
    for (leds, display) in [(true, true), (false, true), (true, false), (false, false)] {
        settings.rpm_leds = leds;
        settings.gear_display = display;
        let command = settings.command(&s).unwrap();
        assert_eq!(command.get_args().any(|a| a == "--rpm-leds"), leds);
        assert_eq!(command.get_args().any(|a| a == "--gear-display"), display);
        assert_eq!(command.get_args().any(|a| a == "--rpm-leds=false"), !leds);
        assert_eq!(
            command.get_args().any(|a| a == "--gear-display=false"),
            !display
        );
        assert!(!command.get_args().any(|a| a == "--arm-hardware"));
    }
}

#[test]
fn reset_stops_existing_forces_and_preserves_ffb_selection() {
    let mut s = session(false, false);
    for armed in [true, false] {
        s.armed = armed;
        s.last_send = Some(Instant::now());
        let stops = s.output.counters().stops;
        s.clear_forces_for_reset().unwrap();
        assert_eq!(s.armed, armed);
        assert!(s.last_send.is_none());
        assert_eq!(s.output.counters().stops, stops + 1);
    }
}

#[test]
fn recorded_track_recovery_preserves_the_timeline_and_replays() {
    let mut live = session(false, true);
    let input = Input {
        gas: 0.6,
        ..Default::default()
    };
    for _ in 0..HZ {
        live.step(input).unwrap();
        if live.car.speed > 1. && live.car.s > 0.5 {
            break;
        }
    }
    assert!(live.car.speed > 1. && live.car.s > 0.5);
    let tick = live.car.tick;
    let station = live.car.s;
    live.tape.recoveries.insert(tick);
    live.step(Input::default()).unwrap();
    assert!(live.recovered);
    assert_eq!(live.car.tick, tick + 1);
    assert!(live.car.speed.abs() < 0.1 && (live.car.s - station).abs() < 0.1);
    let expected = live.hash.finalize();
    let mut playback = Session::new(live.opts, Some(live.tape), false).unwrap();
    while !playback.done {
        playback.step(Input::default()).unwrap();
    }
    assert_eq!(playback.hash.finalize(), expected);
}
