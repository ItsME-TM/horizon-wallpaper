//! Films a visit over the sample scene, one PNG for each step:
//! cargo run --release --example animals -- herd 20 15 1920 1080 24 out-folder
use horizon::wildlife::{count, Dice, Kind, Visit};
use horizon::{data, render::Renderer, scene};
use resvg::tiny_skia::{IntSize, Pixmap};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, default: u32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    let kind = match args.first().map_or("deer", String::as_str) {
        "birds" => Kind::Birds,
        "herd" => Kind::Herd,
        "reindeer" => Kind::Reindeer,
        "fireflies" => Kind::Fireflies,
        _ => Kind::Deer,
    };
    let now = scene::Now { hour: number(1, 20), minute: number(2, 15), date: "Thursday 24 December".into(), weekday: 3 };
    let size = (number(3, 1920), number(4, 1080));
    let (rate, folder) = (number(5, 24).max(1), args.get(6).map_or(".", String::as_str));
    let (market, life) = (data::sample_market(), data::sample_life());
    let input = scene::Input { now: &now, view: now.view(), market: Some(&market), life: Some(&life), note: "Sample data", size };
    let renderer = Renderer::new(&[]);
    let mut pixels = renderer.bgrx(&scene::draw(&input), size.0, size.1).expect("a picture");

    let started = Instant::now();
    let mut visit = Visit::new(kind, count(kind, Some(&market), Some(&life)), &mut Dice(4), &input, &renderer, &pixels).expect("a visit");
    let ready = started.elapsed();
    let steps = (visit.seconds() * rate as f64).ceil() as u32;
    let mut drawing = Duration::ZERO;
    for step in 0..steps {
        let started = Instant::now();
        visit.step(step as f64 / rate as f64, &mut pixels);
        drawing += started.elapsed();
        let mut picture = pixels.clone();
        for pixel in picture.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let picture = Pixmap::from_vec(picture, IntSize::from_wh(size.0, size.1).expect("a size")).expect("a picture");
        picture.save_png(format!("{folder}/{step:04}.png")).expect("saved");
    }
    println!("{:.1} s long, ready in {ready:?}, {:?} for each of {steps} steps", visit.seconds(), drawing / steps.max(1));
}
