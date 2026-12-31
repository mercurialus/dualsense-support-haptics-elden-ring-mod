//! Try each effect without the game. `tester --check` only tests the connection;
//! `tester --measure` plays the haptics and measures them with the motion sensor.
use dualsense::{Controller, Output, Reader, Trigger};
use feedback::{Cue, Gait, Hand, Stride};
use haptics::Actuators;
use std::{io, thread::sleep, time::{Duration, Instant}};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(mut pad) = Controller::open()? else {
        println!("No DualSense found. Press the PS button to wake it, or plug it in by USB.");
        std::process::exit(1);
    };
    println!("DualSense connected over {}", if pad.is_bluetooth() { "Bluetooth" } else { "USB" });
    pad.send(&Output::default())?;
    if std::env::args().any(|a| a == "--check") {
        println!("Controller accepted an 'everything off' report.");
        return Ok(());
    }

    if std::env::args().any(|a| a == "--measure") {
        measure_input()?;
        measure_rumble(&mut pad)?;
        if pad.is_bluetooth() {
            return Ok(());
        }
        return measure();
    }

    let r2 = |r2| Output { r2, ..Default::default() };
    let steps = [
        ("R2: dagger (light click)", r2(Trigger::Click { start: 2, end: 6, strength: 2 })),
        ("R2: colossal sword (heavy click)", r2(Trigger::Click { start: 2, end: 6, strength: 8 })),
        ("R2: bow", r2(Trigger::Bow { start: 1, end: 6, strength: 4, snap: 5 })),
        ("R2: greatbow", r2(Trigger::Bow { start: 1, end: 7, strength: 7, snap: 8 })),
        ("R2: crossbow", r2(Trigger::Click { start: 3, end: 5, strength: 7 })),
        ("R2: staff / seal (hold it down)", r2(Trigger::Vibrate { start: 3, strength: 2, hz: 25 })),
        ("R2: out of stamina", r2(Trigger::Resist { start: 0, strength: 7 })),
        ("L2: shield", Output { l2: Trigger::Click { start: 2, end: 4, strength: 6 }, ..Default::default() }),
        ("Light bar: red", Output { light: Some([255, 0, 0]), ..Default::default() }),
    ];
    for (name, output) in steps {
        pad.send(&output)?;
        println!("{name}  - press Enter for the next one");
        io::stdin().read_line(&mut String::new())?;
    }
    println!("Rumble: big hit");
    pad.send(&Output { rumble_strong: 230, rumble_weak: 120, ..Default::default() })?;
    sleep(Duration::from_millis(400));
    pad.send(&Output::default())?;
    println!("Done.");
    Ok(())
}

/// Vibration over a short time, as the spread of accelerometer readings.
fn shake(reader: &Reader, time: Duration) -> Result<f64, Box<dyn std::error::Error>> {
    let (start, mut samples) = (Instant::now(), Vec::new());
    while start.elapsed() < time {
        if let Some(input) = reader.read(50)? {
            samples.push(input.accel.map(f64::from));
        }
    }
    Ok(spread(&samples))
}

fn spread(samples: &[[f64; 3]]) -> f64 {
    let n = samples.len().max(1) as f64;
    let variance = (0..3).map(|axis| {
        let mean = samples.iter().map(|s| s[axis]).sum::<f64>() / n;
        samples.iter().map(|s| (s[axis] - mean).powi(2)).sum::<f64>() / n
    });
    variance.sum::<f64>().sqrt()
}

/// How often input arrives, and the longest wait.
fn measure_input() -> Result<(), Box<dyn std::error::Error>> {
    let reader = Reader::open()?.ok_or("no DualSense")?;
    let (start, mut last) = (Instant::now(), Instant::now());
    let mut gaps = Vec::new();
    while start.elapsed() < Duration::from_secs(8) {
        if reader.read(500)?.is_some() {
            gaps.push(last.elapsed().as_secs_f64() * 1000.0);
            last = Instant::now();
        }
    }
    gaps.sort_by(f64::total_cmp);
    let at = |part: f64| gaps.get((gaps.len() as f64 * part) as usize).or(gaps.last()).copied().unwrap_or(f64::NAN);
    println!(
        "input: {:.0} per second; gaps in ms: median {:.1}, 99% {:.1}, 99.9% {:.1}, longest {:.1}",
        gaps.len() as f64 / 8.0, at(0.5), at(0.99), at(0.999), at(1.0)
    );
    Ok(())
}

/// Plain rumble, sent as often as the app would during a fading effect.
fn measure_rumble(pad: &mut Controller) -> Result<(), Box<dyn std::error::Error>> {
    let reader = Reader::open()?.ok_or("no DualSense")?;
    println!("{:<14}{:>7.0}", "at rest", shake(&reader, Duration::from_millis(400))?);
    for (name, strong, weak) in [("strong motor", 200u8, 0u8), ("weak motor", 0, 200)] {
        let (mut slowest, mut samples) = (Duration::ZERO, Vec::new());
        for i in 0..60u8 {
            let change = |v: u8| if v == 0 { 0 } else { v + i % 2 };
            let sent = Instant::now();
            pad.send(&Output { rumble_strong: change(strong), rumble_weak: change(weak), ..Default::default() })?;
            slowest = slowest.max(sent.elapsed());
            let next = sent + Duration::from_millis(10);
            while Instant::now() < next {
                if let Some(input) = reader.read(5)? {
                    samples.push(input.accel.map(f64::from));
                }
            }
        }
        println!("{name:<14}{:>7.0}   slowest send {:.1} ms", spread(&samples), slowest.as_secs_f64() * 1000.0);
        pad.send(&Output::default())?;
        sleep(Duration::from_millis(500));
    }
    println!("{:<14}{:>7.0}", "at rest again", shake(&reader, Duration::from_millis(400))?);
    Ok(())
}

fn measure() -> Result<(), Box<dyn std::error::Error>> {
    let reader = Reader::open()?.ok_or("no DualSense")?;
    let actuators = Actuators::open()?;
    let window = Duration::from_millis(350);
    sleep(Duration::from_millis(500));
    println!("{:<14}{:>7.0}", "at rest", shake(&reader, window)?);
    for (name, cue) in [
        ("light strike", Cue::Strike { heft: 0.1, heavy: false, hand: Hand::Right }),
        ("heavy strike", Cue::Strike { heft: 0.8, heavy: true, hand: Hand::Both }),
        ("slam", Cue::Slam { heft: 0.5, heavy: true }),
        ("bounce", Cue::Bounce),
        ("skill", Cue::Skill),
        ("exert", Cue::Exert { heft: 0.5 }),
        ("hurt", Cue::Hurt { lost: 0.3 }),
        ("sting", Cue::Sting),
        ("death", Cue::Death),
        ("roll", Cue::Roll),
        ("heartbeat", Cue::Heartbeat),
        ("run step", Cue::Step { left: true, gait: Gait::Run }),
        ("jump", Cue::Jump),
        ("land", Cue::Land),
        ("gallop hoof", Cue::Hoof { left: true, stride: Stride::Gallop }),
        ("mount jump", Cue::MountJump { second: false }),
        ("mount 2nd jump", Cue::MountJump { second: true }),
        ("mount land", Cue::MountLand),
    ] {
        actuators.play(&[(cue, 1.0)]);
        println!("{name:<14}{:>7.0}", shake(&reader, window)?);
        sleep(Duration::from_millis(500));
    }
    for (name, charge, game) in
        [("charging", 1.0, [0.0; 2]), ("game strong", 0.0, [1.0, 0.0]), ("game weak", 0.0, [0.0, 1.0])]
    {
        actuators.sustain(charge, game);
        sleep(Duration::from_millis(100));
        println!("{name:<14}{:>7.0}", shake(&reader, window)?);
        actuators.sustain(0.0, [0.0; 2]);
        sleep(Duration::from_millis(400));
    }
    println!("{:<14}{:>7.0}", "at rest again", shake(&reader, window)?);
    Ok(())
}
