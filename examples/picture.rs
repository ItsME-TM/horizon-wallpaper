//! Draws the sample scene to a PNG: cargo run --example picture -- 11 42 1920 1080 out.png
use horizon::{data, render::Renderer, scene};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, default: u32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    let now = scene::Now { hour: number(0, 11), minute: number(1, 42), date: "Thursday 24 December".into(), weekday: 3 };
    let size = (number(2, 1920), number(3, 1080));
    let (market, life) = (data::sample_market(), data::sample_life());
    let renderer = Renderer::new(&[]);
    let started = std::time::Instant::now();
    let svg = scene::draw(&scene::Input { now: &now, view: now.view(), market: Some(&market), life: Some(&life), note: "Sample data", size });
    let picture = renderer.pixmap(&svg, size.0, size.1).expect("a picture");
    println!("drawn in {:?}", started.elapsed());
    picture.save_png(args.get(4).map_or("horizon.png", String::as_str)).expect("saved");
}
