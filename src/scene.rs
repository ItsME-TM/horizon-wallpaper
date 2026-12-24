//! Turns the data into one SVG picture. Pure: the same data and time always give the same picture.
//!
//! The scene is always 1080 units high; its width follows the screen (1920 on a 16:9 screen).
use crate::data::{Body, Life, Market, Task};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Day,
    Evening,
}

/// Local time, as the PC shows it.
#[derive(Clone, Debug)]
pub struct Now {
    pub hour: u32,
    pub minute: u32,
    /// "Thursday 24 December"
    pub date: String,
    /// 0 = Monday
    pub weekday: usize,
}

impl Now {
    pub fn minutes(&self) -> u32 {
        self.hour * 60 + self.minute
    }
    /// Market and tasks by day, training and tomorrow from 18:00 until 05:59.
    pub fn view(&self) -> View {
        if (6..18).contains(&self.hour) { View::Day } else { View::Evening }
    }
}

pub struct Input<'a> {
    pub now: &'a Now,
    pub view: View,
    pub market: Option<&'a Market>,
    pub life: Option<&'a Life>,
    /// One small line under the date: where the numbers come from.
    pub note: &'a str,
    /// Screen size in pixels.
    pub size: (u32, u32),
}

const HEIGHT: f64 = 1080.0;
const MIN_WIDTH: f64 = 1700.0;
const LEFT: f64 = 190.0; // room for desktop icons
const SHORE: f64 = 700.0;
const MAX_TEXT: usize = 200; // characters in one line
const MAX_POINTS: usize = 400; // in one hill; the feeds send 30
const TEXT: &str = "#fff3e2";
const SUN: &str = "#ffd79c";
const UP: &str = "#a6d3a8";
const DOWN: &str = "#e88a6a";
const FIRE: &str = "#f08a4b";

struct Palette {
    sky: [&'static str; 3],
    far: &'static str,
    mid: &'static str,
    near: [&'static str; 2],
    water: [&'static str; 2],
}

const DAY: Palette = Palette {
    sky: ["#15323f", "#3a6a71", "#e5ab76"],
    far: "#7f9c94",
    mid: "#4d7f80",
    near: ["#1d4a50", "#112f38"],
    water: ["#12363f", "#091f27"],
};
const EVENING: Palette = Palette {
    sky: ["#0c1c2e", "#28425a", "#c9785a"],
    far: "#4c6678",
    mid: "#4c6678",
    near: ["#17374a", "#0d2230"],
    water: ["#112c3c", "#081622"],
};

#[derive(Clone, Copy)]
enum Align {
    Start,
    Middle,
    End,
}

struct Canvas {
    out: String,
}

impl Canvas {
    fn raw(&mut self, svg: std::fmt::Arguments) {
        let _ = self.out.write_fmt(svg);
    }

    fn path(&mut self, d: &str, fill: &str) {
        self.raw(format_args!(r#"<path d="{d}" fill="{fill}"/>"#));
    }

    fn line(&mut self, d: &str, color: &str, width: f64, dash: &str) {
        let dash = if dash.is_empty() { String::new() } else { format!(r#" stroke-dasharray="{dash}""#) };
        self.raw(format_args!(
            r#"<path d="{d}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linejoin="round" stroke-linecap="butt"{dash}/>"#
        ));
    }

    fn circle(&mut self, x: f64, y: f64, r: f64, fill: &str) {
        self.raw(format_args!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r}" fill="{fill}"/>"#));
    }

    /// `y` is the baseline.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, x: f64, y: f64, size: f64, weight: u32, color: &str, align: Align, text: &str) {
        let anchor = match align {
            Align::Start => "start",
            Align::Middle => "middle",
            Align::End => "end",
        };
        let spacing = if size >= 60.0 { -size * 0.025 } else { 0.0 };
        self.raw(format_args!(
            r#"<text x="{x:.1}" y="{y:.1}" font-size="{size}" font-weight="{weight}" fill="{color}" text-anchor="{anchor}" letter-spacing="{spacing:.2}">{}</text>"#,
            escape(text)
        ));
    }

    /// A change such as "▲ 1.9%", ending at `x`. The triangle is drawn, so it never depends on a font.
    fn change(&mut self, x: f64, y: f64, size: f64, weight: u32, color: &str, pct: Option<f64>) {
        let Some(pct) = pct else {
            self.text(x, y, size, weight, color, Align::End, "no trade");
            return;
        };
        let label = format!("{:.1}%", pct.abs());
        self.text(x, y, size, weight, color, Align::End, &label);
        self.triangle(x - width(&label, size) - size * 0.62, y, size, color, pct);
    }

    /// The same, centred on `x`.
    fn change_middle(&mut self, x: f64, y: f64, size: f64, color: &str, pct: f64) {
        let label = format!("{:.1}%", pct.abs());
        let total = width(&label, size) + size * 0.85;
        self.change(x + total / 2.0, y, size, 400, color, Some(pct));
    }

    fn triangle(&mut self, centre: f64, y: f64, size: f64, color: &str, pct: f64) {
        if pct.abs() < 0.05 {
            return; // no arrow on 0.0%
        }
        let (half, height) = (size * 0.32, size * 0.56);
        let (base, tip) = if pct > 0.0 { (y - size * 0.08, y - size * 0.08 - height) } else { (y - size * 0.08 - height, y - size * 0.08) };
        let d = format!("M{:.1} {base:.1}L{:.1} {base:.1}L{centre:.1} {tip:.1}Z", centre - half, centre + half);
        self.path(&d, color);
    }
}

/// Text safe to put in the SVG. Longer than any screen shows, it is cut: a broken feed must not hold up the drawing.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(MAX_TEXT) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML allows neither, and one of them would make the whole picture unreadable.
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Close enough to place an arrow or cut a long title; measured on Figtree.
fn width(text: &str, size: f64) -> f64 {
    let units: f64 = text
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | '.' | ',' | ':' | '\'' | '|' | '!' => 0.26,
            ' ' | 'f' | 'r' | 't' | '1' | '(' | ')' => 0.37,
            'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.86,
            'A'..='Z' => 0.67,
            c if (c as u32) > 0x2E80 => 1.0,
            _ => 0.58,
        })
        .sum();
    units * size
}

fn fit(text: &str, size: f64, max: f64) -> String {
    if width(text, size) <= max {
        return text.to_string();
    }
    let mut kept = String::new();
    for c in text.chars() {
        kept.push(c);
        if width(&kept, size) + 0.8 * size > max {
            kept.pop();
            break;
        }
    }
    format!("{}…", kept.trim_end())
}

fn plural(count: u32, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn thousands(value: f64, decimals: usize) -> String {
    let fixed = format!("{:.*}", decimals, value.abs());
    let (whole, rest) = fixed.split_once('.').map_or((fixed.as_str(), String::new()), |(w, r)| (w, format!(".{r}")));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}{rest}", if value < 0.0 { "-" } else { "" })
}

fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}

/// A hill whose top edge is the data: highest value at `top`, lowest at `bottom`. Returns the points.
fn ridge(values: &[f64], from: f64, to: f64, top: f64, bottom: f64) -> Vec<(f64, f64)> {
    let values: Vec<f64> = values[values.len().saturating_sub(MAX_POINTS)..].iter().copied().filter(|v| v.is_finite()).collect();
    if values.len() < 2 {
        let middle = (top + bottom) / 2.0;
        return vec![(from, middle), (to, middle)];
    }
    let min = values.iter().copied().fold(f64::MAX, f64::min);
    let max = values.iter().copied().fold(f64::MIN, f64::max);
    let step = (to - from) / (values.len() - 1) as f64;
    let y = |v: f64| if max > min { bottom - (v - min) / (max - min) * (bottom - top) } else { (top + bottom) / 2.0 };
    values.iter().enumerate().map(|(i, v)| (from + step * i as f64, y(*v))).collect()
}

fn polyline(points: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        let _ = write!(d, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { "L" });
    }
    d
}

fn hill(points: &[(f64, f64)], right: f64) -> String {
    let last = points.last().map_or(SHORE, |p| p.1);
    format!("{}L{right:.1} {:.1}L{right:.1} 702L0 702Z", polyline(points), last + 12.0)
}

fn flame(x: f64, y: f64, s: f64) -> String {
    let p = |a: f64, b: f64| format!("{:.1} {:.1}", x + a * s, y - b * s);
    format!(
        "M{}C{} {} {}C{} {} {}C{} {} {}Z",
        p(0.04, 1.0), p(0.08, 0.72), p(0.44, 0.52), p(0.32, 0.14), p(0.22, -0.02), p(-0.22, -0.02), p(-0.32, 0.14), p(-0.42, 0.42), p(-0.1, 0.55), p(0.04, 1.0)
    )
}

fn campfire(c: &mut Canvas, x: f64, size: f64) {
    let logs = format!("M{} 696L{} 684M{} 684L{} 696", x - 34.0, x + 34.0, x - 34.0, x + 34.0);
    c.raw(format_args!(r##"<path d="{logs}" fill="none" stroke="#8a563d" stroke-width="10" stroke-linecap="round"/>"##));
    if size > 0.0 {
        c.path(&flame(x, 690.0, size), FIRE);
        c.path(&flame(x, 690.0, size * 0.55), SUN);
    }
}

/// Two footprints, one ahead of the other, on a baseline at `y`.
fn footprints(c: &mut Canvas, x: f64, y: f64, size: f64) {
    for (dx, dy) in [(0.26, 0.0), (0.70, 0.26)] {
        let (x, y) = (x + dx * size, y - dy * size);
        c.raw(format_args!(r#"<ellipse cx="{x:.1}" cy="{:.1}" rx="{:.1}" ry="{:.1}" fill="{SUN}"/>"#, y - 0.44 * size, 0.17 * size, 0.24 * size));
        c.raw(format_args!(r#"<ellipse cx="{x:.1}" cy="{:.1}" rx="{:.1}" ry="{:.1}" fill="{SUN}"/>"#, y - 0.06 * size, 0.12 * size, 0.1 * size));
    }
}

fn heart(c: &mut Canvas, x: f64, y: f64, size: f64) {
    let p = |a: f64, b: f64| format!("{:.1} {:.1}", x + a * size, y - b * size);
    let d = format!(
        "M{}C{} {} {}C{} {} {}C{} {} {}C{} {} {}Z",
        p(0.5, -0.06), p(0.2, 0.18), p(0.0, 0.34), p(0.0, 0.55), p(0.0, 0.88), p(0.38, 0.92), p(0.5, 0.62), p(0.62, 0.92), p(1.0, 0.88), p(1.0, 0.55), p(1.0, 0.34), p(0.8, 0.18), p(0.5, -0.06)
    );
    c.path(&d, DOWN);
}

fn steps_today(body: &Body) -> String {
    body.steps_today.map_or("No steps yet".into(), |steps| format!("{} {}", thousands(steps as f64, 0), if steps == 1 { "step" } else { "steps" }))
}

/// How the scene sits on the screen, for things drawn over it later.
pub struct Place {
    /// Width of the scene; its height is always 1080.
    pub width: f64,
    /// Pixels for each unit of the scene.
    pub scale: f64,
    /// Sky added above on a tall screen, in units.
    pub extra: f64,
    /// The top edge of the front mountain, from left to right.
    pub front: Vec<(f64, f64)>,
}

/// The scene's width, its whole height and the sky added above.
fn measure(size: (u32, u32)) -> (f64, f64, f64) {
    let (pixels_wide, pixels_high) = (size.0.max(1) as f64, size.1.max(1) as f64);
    let w = (HEIGHT * pixels_wide / pixels_high).max(MIN_WIDTH);
    // On a tall screen the scene keeps its width, with more sky above and more water below.
    let total = w * pixels_high / pixels_wide;
    (w, total, ((total - HEIGHT) / 2.0).max(0.0))
}

pub fn place(input: &Input) -> Place {
    let (width, _, extra) = measure(input.size);
    let mut front = front_ridge(input, width);
    let last = front.last().map_or(SHORE, |p| p.1);
    front.push((width, last + 12.0));
    Place { width, scale: input.size.0.max(1) as f64 / width, extra, front }
}

pub fn draw(input: &Input) -> String {
    picture(input, |c, w, palette| match input.view {
        View::Day => day(c, input, w, palette),
        View::Evening => evening(c, input, w, palette),
    })
}

/// Only the sky, hills and water. Wherever `draw` differs from this, it shows data.
pub fn landscape(input: &Input) -> String {
    picture(input, |c, w, palette| {
        hills(c, input, w, palette);
        water(c, w, input.view);
    })
}

fn picture(input: &Input, content: impl FnOnce(&mut Canvas, f64, &Palette)) -> String {
    let (pixels_wide, pixels_high) = (input.size.0.max(1), input.size.1.max(1));
    let (w, total, extra) = measure(input.size);
    let palette = match input.view {
        View::Day => &DAY,
        View::Evening => &EVENING,
    };

    let mut c = Canvas { out: String::with_capacity(32 * 1024) };
    c.raw(format_args!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{pixels_wide}" height="{pixels_high}" viewBox="0 {:.2} {w:.2} {total:.2}" font-family="Figtree, Segoe UI, Nirmala UI, Segoe UI Symbol"><defs>"#,
        -extra
    ));
    for (id, stops) in [("sky", palette.sky.as_slice()), ("near", palette.near.as_slice()), ("water", palette.water.as_slice())] {
        c.raw(format_args!(r#"<linearGradient id="{id}" x1="0" y1="0" x2="0" y2="1">"#));
        for (i, color) in stops.iter().enumerate() {
            let offset = if stops.len() == 3 { [0.0, 0.6, 1.0][i] } else { i as f64 };
            c.raw(format_args!(r#"<stop offset="{offset}" stop-color="{color}"/>"#));
        }
        c.raw(format_args!("</linearGradient>"));
    }
    c.raw(format_args!("</defs>"));
    c.raw(format_args!(r#"<rect y="{:.1}" width="{w:.1}" height="{:.1}" fill="{}"/>"#, -extra - 1.0, extra + 2.0, palette.sky[0]));
    c.raw(format_args!(r#"<rect width="{w:.1}" height="600" fill="url(#sky)"/>"#));

    content(&mut c, w, palette);

    c.raw(format_args!(r#"<rect y="1079" width="{w:.1}" height="{:.1}" fill="{}"/>"#, extra + 2.0, palette.water[1]));
    c.out.push_str("</svg>");
    c.out
}

/// Its lowest point stays above the numbers below it, whatever the data does.
fn front_ridge(input: &Input, w: f64) -> Vec<(f64, f64)> {
    let right = w - 60.0;
    match input.view {
        View::Day => ridge(input.market.and_then(|m| m.index.as_ref()).map_or(&[], |i| i.history.as_slice()), 0.0, right, 372.0, 518.0),
        View::Evening => ridge(input.life.map_or(&[], |l| l.training.weeks.as_slice()), 0.0, right, 366.0, 500.0),
    }
}

/// Oil, gold and the market by day; focus time and training in the evening. Returns the top of the front one.
fn hills(c: &mut Canvas, input: &Input, w: f64, palette: &Palette) -> Vec<(f64, f64)> {
    match input.view {
        View::Day => {
            c.path(&hill(&ridge(world(input.market, "Oil"), 0.0, w, 372.0, 436.0), w), palette.far);
            c.path(&hill(&ridge(world(input.market, "Gold"), 0.0, w, 410.0, 480.0), w), palette.mid);
        }
        View::Evening => c.path(&hill(&ridge(input.life.map_or(&[], |l| l.focus_days.as_slice()), 0.0, w, 356.0, 420.0), w), palette.far),
    }
    let front = front_ridge(input, w);
    c.path(&hill(&front, w), "url(#near)");
    front
}

fn time_and_date(c: &mut Canvas, input: &Input) {
    let now = input.now;
    c.text(LEFT - 6.0, 166.0, 138.0, 600, TEXT, Align::Start, &clock(now.minutes()));
    c.text(LEFT, 222.0, 27.0, 400, TEXT, Align::Start, &now.date);
    c.text(LEFT, 252.0, 17.0, 400, "#c9d6d3", Align::Start, &fit(input.note, 17.0, 330.0));
}

fn water(c: &mut Canvas, w: f64, view: View) {
    let edge = if view == View::Day { SUN } else { FIRE };
    c.raw(format_args!(r#"<rect y="{SHORE}" width="{w:.1}" height="380" fill="url(#water)"/>"#));
    c.raw(format_args!(r#"<path d="M0 {SHORE}H{w:.1}" stroke="{edge}" stroke-width="2" opacity="0.55"/>"#));
}

fn world<'a>(market: Option<&'a Market>, name: &str) -> &'a [f64] {
    market.and_then(|m| m.world.iter().find(|p| p.name == name)).map_or(&[], |p| p.history.as_slice())
}

/// What the middle of the sky says: (small line, big line).
fn current_task(life: &Life, now: u32) -> (String, String) {
    let open = || life.tasks.iter().filter(|t| !t.done);
    let end = |t: &Task| t.start().map(|s| s + t.minutes.unwrap_or(30));
    if let Some(task) = open().rfind(|t| t.start().is_some_and(|s| s <= now) && end(t).is_some_and(|e| now < e)) {
        return (format!("Now, until {}", clock(end(task).unwrap_or(now))), task.title.clone());
    }
    if let Some(task) = open().filter(|t| t.start().is_some_and(|s| s > now)).min_by_key(|t| t.start()) {
        return (format!("Next, at {}", clock(task.start().unwrap_or(now))), task.title.clone());
    }
    if let Some(task) = open().next() {
        return ("Still to do today".into(), task.title.clone());
    }
    if life.tasks_total > 0 { ("Today".into(), "All tasks done".into()) } else { ("Today".into(), "Nothing planned".into()) }
}

fn day(c: &mut Canvas, input: &Input, w: f64, palette: &Palette) {
    let (now, right) = (input.now, w - 60.0);
    let column = (w * 0.62).round(); // where the right-hand side starts
    let centre = w * 0.526;

    // The sun crosses the sky from 06:00 to 18:00, with today's tasks along its path.
    let on_arc = |minutes: f64| {
        let angle = std::f64::consts::PI * (1.0 - (minutes / 60.0 - 6.0).clamp(0.0, 12.0) / 12.0);
        (centre + 380.0 * angle.cos(), 400.0 - 300.0 * angle.sin())
    };
    let sun = on_arc(now.minutes() as f64);
    c.line(&format!("M{:.1} 400A380 300 0 0 1 {:.1} 400", centre - 380.0, centre + 380.0), "#a9c4bd", 2.0, "3 9");
    if now.minutes() > 6 * 60 {
        c.line(&format!("M{:.1} 400A380 300 0 0 1 {:.1} {:.1}", centre - 380.0, sun.0, sun.1), SUN, 4.0, "");
    }
    if let Some(life) = input.life {
        let timed: Vec<(&Task, u32)> = life.tasks.iter().filter_map(|t| t.start().map(|s| (t, s))).filter(|(_, s)| (360..=1080).contains(s)).collect();
        for (task, start) in &timed {
            let (x, y) = on_arc(*start as f64);
            c.raw(format_args!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="9" fill="{}" stroke="{SUN}" stroke-width="3"/>"#, if task.done { SUN } else { "#2a5560" }));
        }
        // One name on each side, where the path is steep enough to leave room beside it.
        let beside = |x: f64| (x - centre).abs() > 230.0;
        let left = timed.iter().rfind(|(_, s)| on_arc(*s as f64).0 < centre && beside(on_arc(*s as f64).0));
        let later = timed.iter().find(|(_, s)| on_arc(*s as f64).0 > centre && beside(on_arc(*s as f64).0));
        for (entry, align, gap) in [(left, Align::End, -30.0), (later, Align::Start, 30.0)] {
            if let Some((task, start)) = entry {
                let (x, y) = on_arc(*start as f64);
                c.text(x + gap, y - 4.0, 18.0, 400, TEXT, align, &clock(*start));
                c.text(x + gap, y + 19.0, 18.0, 400, TEXT, align, &fit(&task.title, 18.0, 130.0));
            }
        }
    }
    c.circle(sun.0, sun.1, 42.0, SUN);
    if let Some(life) = input.life {
        let (small, big) = current_task(life, now.minutes());
        c.text(centre, 196.0, 20.0, 400, TEXT, Align::Middle, &small);
        c.text(centre, 236.0, 32.0, 600, TEXT, Align::Middle, &fit(&big, 32.0, 470.0));
        let done = format!("{} of {} tasks done, {} min of focus", life.tasks_done, life.tasks_total, life.focus_today);
        c.text(centre, 278.0, 20.0, 400, SUN, Align::Middle, &done);
    }

    let front = hills(c, input, w, palette);
    let index = input.market.and_then(|m| m.index.as_ref());
    c.line(&polyline(&front), SUN, 5.0, "");
    if let (Some(_), Some((x, y))) = (index, front.last()) {
        c.circle(*x, *y, 11.0, TEXT);
    }
    water(c, w, input.view);
    c.line(&format!("M60 760h90M20 850h110M70 940h70M{} 742h50M{} 880h64M{} 980h40", column - 70.0, column - 90.0, column - 60.0), "#2f5b62", 3.0, "");

    time_and_date(c, input);

    if let Some(market) = input.market {
        market_day(c, market, w, column, &front);
    } else {
        c.text(right, 90.0, 22.0, 400, TEXT, Align::End, "StockPulse isn't connected");
    }

    if let Some(life) = input.life {
        let training = &life.training;
        campfire(c, column + 56.0, if training.kcal_today > 0 { (40.0 + training.kcal_today as f64 * 0.2).min(130.0) } else { 0.0 });
        let x = column + 122.0;
        if training.kcal_today > 0 {
            c.text(x, 616.0, 44.0, 600, TEXT, Align::Start, &format!("{} kcal", thousands(training.kcal_today as f64, 0)));
            c.text(x, 646.0, 19.0, 400, TEXT, Align::Start, "burned today");
            c.text(x, 672.0, 19.0, 400, TEXT, Align::Start, &format!("{} min training", training.minutes_today));
        } else {
            c.text(x, 646.0, 21.0, 600, TEXT, Align::Start, "No training yet");
            c.text(x, 672.0, 19.0, 400, TEXT, Align::Start, "Light the fire");
        }
        if let Some(body) = &life.body {
            footprints(c, x, 541.0, 18.0);
            c.text(x + 28.0, 541.0, 19.0, 600, TEXT, Align::Start, &steps_today(body));
            heart(c, x, 566.0, 18.0);
            c.text(x + 28.0, 566.0, 19.0, 400, TEXT, Align::Start, &body.heart_today.map_or("No heart rate".into(), |bpm| format!("{bpm} bpm average")));
        }
    }

    let mut cells: Vec<(&str, String, String)> = Vec::new();
    if let Some(market) = input.market {
        let mood = match market.mood.as_deref() {
            Some("bullish") => "Positive",
            Some("bearish") => "Negative",
            Some("neutral") => "Neutral",
            _ => "No brief yet",
        };
        let flow = match market.foreign_buying {
            Some(true) => "Foreigners buying",
            Some(false) => "Foreigners selling",
            None => "",
        };
        cells.push(("Market mood", mood.into(), flow.into()));
    }
    if let Some(life) = input.life {
        let overdue = if life.overdue > 0 { format!("{} overdue", plural(life.overdue, "task", "tasks")) } else { "Nothing overdue".into() };
        cells.push(("Keep going", format!("{} training streak", plural(life.training.streak, "day", "day")), overdue));
        cells.push(("Reading", life.books.reading.clone().unwrap_or_else(|| "No book open".into()), format!("{} finished this year", life.books.finished_this_year)));
        cells.push(("Games", format!("{} in progress", life.games.playing), free_games(life)));
    }
    let slot = (column - 70.0 - LEFT + 32.0) / 4.0;
    for (i, (title, first, second)) in cells.iter().enumerate() {
        let x = LEFT + slot * i as f64;
        c.text(x, 950.0, 19.0, 700, SUN, Align::Start, title);
        c.text(x, 977.0, 19.0, 400, TEXT, Align::Start, &fit(first, 19.0, slot - 24.0));
        c.text(x, 1004.0, 19.0, 400, TEXT, Align::Start, &fit(second, 19.0, slot - 24.0));
    }
}

fn free_games(life: &Life) -> String {
    if life.free_games > 0 { format!("{} free to claim", life.free_games) } else { format!("{} finished", life.games.finished) }
}

fn index_block(c: &mut Canvas, market: &Market, right: f64, size: f64) -> f64 {
    c.text(right, 78.0, 22.0, 400, TEXT, Align::End, if market.live { "All Share Index, live" } else { "All Share Index, last close" });
    let Some(index) = &market.index else { return 100.0 };
    let y = 82.0 + size;
    c.text(right, y, size, 600, TEXT, Align::End, &thousands(index.value, 1));
    if let Some(pct) = index.change_pct {
        let points = index.value - index.value / (1.0 + pct / 100.0);
        let label = format!("{} ({:.2}%)", thousands(points.abs(), 1), pct.abs());
        c.text(right, y + 36.0, 25.0, 600, SUN, Align::End, &label);
        c.triangle(right - width(&label, 25.0) - 20.0, y + 36.0, 25.0, SUN, pct);
    }
    y + 36.0
}

fn market_day(c: &mut Canvas, market: &Market, w: f64, column: f64, front: &[(f64, f64)]) {
    let right = w - 60.0;
    index_block(c, market, right, 78.0);

    let breadth = &market.breadth;
    let total = (breadth.rising + breadth.falling + breadth.unchanged) as f64;
    if total > 0.0 {
        let mut x = right - 400.0;
        for (count, color) in [(breadth.rising, UP), (breadth.unchanged, "#7f9c94"), (breadth.falling, DOWN)] {
            let part = 392.0 * count as f64 / total;
            c.raw(format_args!(r#"<rect x="{x:.1}" y="214" width="{part:.1}" height="10" fill="{color}"/>"#));
            x += part + 4.0;
        }
        c.text(right, 250.0, 18.0, 400, TEXT, Align::End, &format!("{} rising, {} falling", breadth.rising, breadth.falling));
    }

    let height_at = |x: f64| front.iter().rev().find(|p| p.0 <= x).map_or(500.0, |p| p.1);
    if world(Some(market), "Oil").len() > 1 {
        c.text(LEFT, 428.0, 18.0, 600, "#0c232b", Align::Start, "Oil, 30 days");
    }
    if world(Some(market), "Gold").len() > 1 && height_at(LEFT + 200.0) > 498.0 {
        c.text(LEFT + 140.0, 493.0, 18.0, 600, "#ffffff", Align::Start, "Gold, 30 days");
    }

    // Trees: the ten biggest risers above the shore, the ten biggest fallers below it.
    let span = column - 70.0 - LEFT;
    let slot = span / 10.0;
    let biggest = market.rising.iter().chain(&market.falling).map(|m| m.change_pct.abs()).fold(7.0, f64::max);
    let mut up = String::new();
    let mut down = String::new();
    for (movers, side) in [(&market.rising, 1.0), (&market.falling, -1.0)] {
        for (i, mover) in movers.iter().take(10).enumerate() {
            let x = LEFT + slot * (i as f64 + 0.5);
            let h = 22.0 + 96.0 * mover.change_pct.abs() / biggest;
            let y = |up: f64| SHORE - side * up;
            let tree = format!(
                "M{x:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}H{:.1}V{SHORE}H{:.1}V{:.1}H{:.1}Q{:.1} {:.1} {x:.1} {:.1}Z",
                y(h), x + 30.0, y(h * 0.35), x + 20.0, y(10.0), x + 3.0, x - 3.0, y(10.0), x - 20.0, x - 30.0, y(h * 0.35), y(h)
            );
            if side > 0.0 { up.push_str(&tree) } else { down.push_str(&tree) }
            let (name, value) = if side > 0.0 { (SHORE - h - 28.0, SHORE - h - 8.0) } else { (SHORE + h + 20.0, SHORE + h + 40.0) };
            c.text(x, name, 17.0, 700, TEXT, Align::Middle, &fit(&mover.symbol, 17.0, slot));
            c.change_middle(x, value, 17.0, TEXT, mover.change_pct);
        }
    }
    c.path(&up, UP);
    c.path(&down, DOWN);
    let end = LEFT + span;
    if market.rising.is_empty() && market.falling.is_empty() {
        c.text(LEFT, 670.0, 22.0, 600, TEXT, Align::Start, "No prices yet today");
    } else {
        c.text(end, 574.0, 22.0, 700, UP, Align::End, "Top 10 rising");
        c.text(end, 842.0, 22.0, 700, "#f2a185", Align::End, "Top 10 falling");
    }

    // Your stocks.
    let x = right - 290.0;
    c.text(x, 542.0, 22.0, 700, SUN, Align::Start, "Your stocks");
    if market.mine.is_empty() {
        c.text(x, 574.0, 20.0, 400, TEXT, Align::Start, "No holdings yet");
    } else {
        c.change(right, 542.0, 22.0, 700, SUN, market.mine_change_pct);
    }
    for (i, stock) in market.mine.iter().take(4).enumerate() {
        let y = 574.0 + 31.0 * i as f64;
        c.text(x, y, 20.0, 400, TEXT, Align::Start, &fit(&stock.symbol, 20.0, 100.0));
        let signal = stock.signal.as_deref().unwrap_or("").to_lowercase();
        let mut letters = signal.chars();
        let signal: String = letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
        c.text(x + 110.0, y, 20.0, 400, TEXT, Align::Start, &fit(&signal, 20.0, 84.0));
        c.change(right, y, 20.0, 400, TEXT, stock.change_pct);
    }

    // World prices and the sectors they push.
    c.text(column, 740.0, 22.0, 700, SUN, Align::Start, "World prices, and how our market reacts");
    if !market.links.is_empty() && w > 1840.0 {
        c.text(right, 740.0, 17.0, 400, TEXT, Align::End, "solid helps, dashed hurts");
    }
    let price_y = |i: usize| 791.0 + 52.0 * i as f64;
    let sector_y = |i: usize| 787.0 + 36.0 * i as f64;
    for link in &market.links {
        let from = market.world.iter().take(5).position(|p| p.name == link.from);
        let to = market.sectors.iter().take(7).position(|s| s.name == link.to);
        let (Some(from), Some(to)) = (from, to) else { continue };
        let (x1, x2) = (column + 172.0, right - 198.0);
        let (y1, y2) = (price_y(from) - 6.0, sector_y(to) - 6.0);
        let bend = (x2 - x1) * 0.45;
        let d = format!("M{x1:.1} {y1:.1}C{:.1} {y1:.1} {:.1} {y2:.1} {x2:.1} {y2:.1}", x1 + bend, x2 - bend);
        let helps = link.effect > 0;
        c.line(&d, if helps { SUN } else { DOWN }, 2.0 * link.strength.clamp(1, 3) as f64, if helps { "" } else { "10 7" });
    }
    for (i, price) in market.world.iter().take(5).enumerate() {
        c.text(column, price_y(i), 19.0, 700, TEXT, Align::Start, &price.name);
        c.change(column + 158.0, price_y(i), 19.0, 400, TEXT, price.change_20d.or(Some(0.0)));
    }
    for (i, sector) in market.sectors.iter().take(7).enumerate() {
        c.text(right - 184.0, sector_y(i), 19.0, 700, TEXT, Align::Start, &sector.name);
        c.change(right, sector_y(i), 19.0, 400, TEXT, sector.change_pct);
    }
}

fn evening(c: &mut Canvas, input: &Input, w: f64, palette: &Palette) {
    let (now, right) = (input.now, w - 60.0);
    let centre = w * 0.533;
    for (x, y) in [(0.292, 60.0), (0.339, 110.0), (0.375, 60.0), (0.458, 48.0), (0.568, 66.0), (0.646, 44.0), (0.313, 230.0), (0.755, 90.0), (0.71, 270.0)] {
        c.circle(w * x, y, 1.6, "#dfe7ea");
    }

    let empty = Life::default();
    let life = input.life.unwrap_or(&empty);
    let training = &life.training;

    let front = hills(c, input, w, palette);
    c.line(&polyline(&front), FIRE, 5.0, "");
    if let (Some(_), Some((x, y))) = (input.life, front.last()) {
        c.circle(*x, *y, 11.0, TEXT);
    }
    water(c, w, input.view);
    time_and_date(c, input);

    if let Some(market) = input.market {
        let y = index_block(c, market, right, 60.0);
        c.text(right - 84.0, y + 36.0, 20.0, 400, TEXT, Align::End, "Your stocks");
        c.change(right, y + 36.0, 20.0, 400, TEXT, market.mine_change_pct);
        for (label, mover, y) in [("Best", market.rising.first(), y + 66.0), ("Worst", market.falling.first(), y + 96.0)] {
            if let Some(mover) = mover {
                c.text(right - 84.0, y, 20.0, 400, TEXT, Align::End, &format!("{label}: {}", mover.symbol));
                c.change(right, y, 20.0, 400, TEXT, Some(mover.change_pct));
            }
        }
    } else {
        c.text(right, 78.0, 22.0, 400, TEXT, Align::End, "StockPulse isn't connected");
    }

    if input.life.is_none() {
        c.text(centre, 200.0, 24.0, 600, TEXT, Align::Middle, "Flow State isn't connected");
        return;
    }

    // One star for each day of the streak, the newest one biggest.
    let shown = training.streak.min(21) as usize;
    if shown > 0 {
        const UPS: [f64; 12] = [196.0, 150.0, 172.0, 118.0, 146.0, 92.0, 128.0, 100.0, 152.0, 126.0, 176.0, 140.0];
        let gap = (715.0 / (shown.max(2) - 1) as f64).min(65.0);
        let start = centre - gap * (shown - 1) as f64 / 2.0;
        let stars: Vec<(f64, f64)> = (0..shown).map(|i| (start + gap * i as f64, UPS[i % 12])).collect();
        c.line(&polyline(&stars), "#8fa9b5", 2.0, "");
        for (i, (x, y)) in stars.iter().enumerate() {
            c.circle(*x, *y, if i + 1 == shown { 9.0 } else { 5.0 }, "#ffe6bd");
        }
        let title = if training.streak == 1 { "1 training day so far".into() } else { format!("{} training days in a row", training.streak) };
        c.text(centre, 278.0, 30.0, 600, TEXT, Align::Middle, &title);
        c.text(centre, 308.0, 20.0, 400, TEXT, Align::Middle, if training.streak > 21 { "the last 21 as stars" } else { "one star for each day" });
    } else {
        c.text(centre, 200.0, 30.0, 600, TEXT, Align::Middle, "No streak yet");
        c.text(centre, 232.0, 20.0, 400, TEXT, Align::Middle, "Train today to light the first star");
    }

    c.text(LEFT, 440.0, 18.0, 600, "#ffffff", Align::Start, "Focus time, 30 days");
    c.text(LEFT, 543.0, 18.0, 600, "#ffb988", Align::Start, "Calories burned, 12 weeks");

    let most = training.week.iter().flatten().copied().max().unwrap_or(0).max(400) as f64;
    for (i, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].iter().enumerate() {
        let x = LEFT + 56.0 + w * 0.076 * i as f64;
        let kcal = training.week.get(i).copied().flatten().unwrap_or(0) as f64;
        let size = if kcal > 0.0 { 34.0 + 72.0 * kcal / most } else { 0.0 };
        campfire(c, x, size);
        if kcal > 0.0 {
            c.text(x, 690.0 - size - 9.0, 19.0, 700, TEXT, Align::Middle, &thousands(kcal, 0));
        }
        c.text(x, 732.0, 19.0, 400, TEXT, Align::Middle, if i == now.weekday { "Today" } else { name });
        if let Some(steps) = life.body.as_ref().and_then(|b| b.steps_week.get(i).copied().flatten()) {
            c.text(x, 758.0, 17.0, 400, "#c9d6d3", Align::Middle, &format!("{} steps", thousands(steps as f64, 0)));
        }
    }

    let x = w * 0.64;
    c.text(x, 574.0, 88.0, 600, TEXT, Align::Start, &thousands(training.kcal_today as f64, 0));
    c.text(x + 4.0, 608.0, 22.0, 600, "#ffb988", Align::Start, "kcal burned today");
    let week: u32 = training.week.iter().flatten().sum();
    let x = x + 232.0;
    c.text(x, 524.0, 21.0, 700, TEXT, Align::Start, &if training.minutes_today > 0 { format!("{} minutes trained", training.minutes_today) } else { "No training yet today".into() });
    let mut lines = vec![format!("{} kcal this week", thousands(week as f64, 0)), format!("{} min of focus today", life.focus_today)];
    if training.rounds_today > 0 {
        lines.insert(0, plural(training.rounds_today, "round", "rounds"));
    }
    for (i, line) in lines.iter().enumerate() {
        c.text(x, 556.0 + 32.0 * i as f64, 21.0, 400, TEXT, Align::Start, line);
    }

    if let Some(body) = &life.body {
        let (left, y) = (w * 0.64 + 4.0, 744.0);
        footprints(c, left, y, 28.0);
        c.text(left + 42.0, y, 28.0, 600, TEXT, Align::Start, &steps_today(body));
        c.text(left + 42.0, y + 27.0, 19.0, 400, TEXT, Align::Start, "today");
        heart(c, x, y, 26.0);
        c.text(x + 40.0, y, 28.0, 600, TEXT, Align::Start, &body.heart_today.map_or("No heart rate yet".into(), |bpm| format!("{bpm} bpm")));
        c.text(x + 40.0, y + 27.0, 19.0, 400, TEXT, Align::Start, if body.heart_today.is_some() { "average heart rate today" } else { "today" });
    }

    let slot = (right - LEFT + 56.0) / 5.0;
    let mut column = |i: usize, title: &str, lines: &[String]| {
        let x = LEFT + slot * i as f64 + if i > 0 { 40.0 } else { 0.0 };
        c.text(x, 832.0, 24.0, 700, SUN, Align::Start, title);
        let room = slot - if i == 0 { 10.0 } else { 40.0 };
        for (row, line) in lines.iter().take(4).enumerate() {
            c.text(x, 870.0 + 34.0 * row as f64, 21.0, 400, TEXT, Align::Start, &fit(line, 21.0, room));
        }
    };
    let tomorrow = if life.tomorrow.is_empty() { vec!["Nothing planned".to_string()] } else { life.tomorrow.clone() };
    column(0, "Tomorrow", &tomorrow);
    let mut today = vec![format!("{} of {} tasks done", life.tasks_done, life.tasks_total)];
    if life.overdue > 0 {
        today.push(format!("{} overdue", life.overdue));
    }
    column(1, "Today", &today);
    column(2, "Reading", &[life.books.reading.clone().unwrap_or_else(|| "No book open".into()), format!("{} finished this year", life.books.finished_this_year)]);
    let mut games = vec![format!("{} in progress", life.games.playing), format!("{} finished", life.games.finished)];
    if life.free_games > 0 {
        games.push(free_games(life));
    }
    column(3, "Games", &games);
    if let Some(market) = input.market {
        let x = LEFT + slot * 4.0 + 40.0;
        c.text(x, 832.0, 24.0, 700, SUN, Align::Start, "World, latest day");
        for (row, price) in market.world.iter().filter(|p| p.change_1d.is_some()).take(4).enumerate() {
            let y = 870.0 + 34.0 * row as f64;
            c.text(x, y, 21.0, 400, TEXT, Align::Start, &price.name);
            c.change(right, y, 21.0, 400, TEXT, price.change_1d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{sample_life, sample_market};

    fn now(hour: u32, minute: u32) -> Now {
        Now { hour, minute, date: "Thursday 24 December".into(), weekday: 3 }
    }

    fn svg(now: &Now, market: Option<&Market>, life: Option<&Life>, size: (u32, u32)) -> String {
        draw(&Input { now, view: now.view(), market, life, note: "Sample data", size })
    }

    #[test]
    fn view_follows_the_clock() {
        assert_eq!(now(5, 59).view(), View::Evening);
        assert_eq!(now(6, 0).view(), View::Day);
        assert_eq!(now(17, 59).view(), View::Day);
        assert_eq!(now(18, 0).view(), View::Evening);
    }

    #[test]
    fn every_hour_size_and_missing_feed_is_a_valid_picture() {
        let (market, life) = (sample_market(), sample_life());
        let (no_market, no_life) = (Market::default(), Life::default());
        for hour in 0..24 {
            for size in [(1920, 1080), (1920, 1200), (3440, 1440), (1080, 1920), (1, 1)] {
                for (m, l) in [(Some(&market), Some(&life)), (None, Some(&life)), (Some(&market), None), (None, None), (Some(&no_market), Some(&no_life))] {
                    let picture = svg(&now(hour, 30), m, l, size);
                    assert!(!picture.contains("NaN") && !picture.contains("inf"), "{hour} {size:?}");
                    resvg::usvg::Tree::from_str(&picture, &resvg::usvg::Options::default()).expect("valid svg");
                }
            }
        }
    }

    #[test]
    fn text_from_the_feeds_is_only_ever_text() {
        let mut life = sample_life();
        life.tasks = vec![Task { title: r#"</text><image href="C:\x"/>&"#.into(), ..Default::default() }];
        let picture = svg(&now(11, 42), None, Some(&life), (1920, 1080));
        assert!(!picture.contains("<image"));
        resvg::usvg::Tree::from_str(&picture, &resvg::usvg::Options::default()).expect("valid svg");
    }

    #[test]
    fn odd_or_endless_feeds_still_draw() {
        let long = "A".repeat(400_000);
        let (mut market, mut life) = (sample_market(), sample_life());
        market.sectors[0].name = long.clone();
        market.rising[0].symbol = long.clone();
        market.index.as_mut().unwrap().history = [1.0, 2.0].repeat(80_000);
        life.focus_days = [1.0, 2.0].repeat(80_000);
        life.tasks = vec![Task { title: "a\u{fffe}b\u{ffff}c".into(), ..Default::default() }];
        life.tomorrow = vec!["a\u{ffff}b".into(), long];
        for hour in [11, 20] {
            let picture = svg(&now(hour, 42), Some(&market), Some(&life), (1920, 1080));
            assert!(picture.len() < 100_000, "{hour}: {} bytes", picture.len());
            resvg::usvg::Tree::from_str(&picture, &resvg::usvg::Options::default()).expect("valid svg");
        }
    }

    #[test]
    fn picks_the_task_that_matters() {
        let life = sample_life();
        assert_eq!(current_task(&life, 11 * 60 + 42), ("Now, until 13:00".into(), "Wallpaper data endpoint".into()));
        assert_eq!(current_task(&life, 13 * 60 + 5), ("Next, at 16:00".into(), "Spanish practice".into()));
        assert_eq!(current_task(&Life::default(), 600).1, "Nothing planned");
    }

    #[test]
    fn steps_and_heart_rate_show_only_when_sent() {
        let mut life = sample_life();
        for hour in [11, 20] {
            life.body = Some(Body { steps_today: Some(12941), heart_today: Some(66), steps_week: vec![Some(7370), None] });
            let picture = svg(&now(hour, 0), None, Some(&life), (1920, 1080));
            assert!(picture.contains("12,941 steps") && picture.contains("66 bpm"));
            assert_eq!(picture.contains("7,370 steps"), hour == 20);
            life.body = Some(Body::default());
            let picture = svg(&now(hour, 0), None, Some(&life), (1920, 1080));
            assert!(picture.contains("No steps yet") && picture.contains("No heart rate"));
            life.body = None;
            let picture = svg(&now(hour, 0), None, Some(&life), (1920, 1080));
            assert!(!picture.contains("steps") && !picture.contains("heart rate"));
        }
    }

    #[test]
    fn the_front_line_never_touches_the_numbers() {
        let (mut market, mut life) = (sample_market(), sample_life());
        // High at first and low since: the line runs at its lowest above the right-hand numbers.
        market.index.as_mut().unwrap().history = vec![9.0, 1.0, 1.0, 1.0];
        life.training.weeks = vec![2000.0, 0.0, 0.0, 0.0];
        // The highest text below the line: "6,480 steps" at 541 by day, "35 minutes trained" at 524 in the evening.
        for (hour, baseline, size) in [(11, 541.0, 19.0), (20, 524.0, 21.0)] {
            let now = now(hour, 0);
            let input = Input { now: &now, view: now.view(), market: Some(&market), life: Some(&life), note: "", size: (1920, 1080) };
            let lowest = front_ridge(&input, 1920.0).iter().map(|p| p.1).fold(0.0, f64::max);
            assert!(lowest + 2.5 < baseline - 0.72 * size, "{hour}: {lowest}");
        }
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(thousands(21480.6, 1), "21,480.6");
        assert_eq!(thousands(-1234567.0, 0), "-1,234,567");
        assert_eq!(thousands(412.0, 0), "412");
    }
}
