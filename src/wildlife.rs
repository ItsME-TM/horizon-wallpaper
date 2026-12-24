//! Birds, deer, reindeer and fireflies that pass through the scene for a few seconds.
//!
//! They are drawn straight into the finished picture, only where they are, and every step first puts back what was
//! under them. They stay behind the data: a pixel that shows a number, a name or a line is never painted over.
use crate::data::{Life, Market};
use crate::render::Renderer;
use crate::scene::{self, Input, View};
use resvg::tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};
use std::f64::consts::{PI, TAU};

/// A small random number generator (SplitMix64). Nothing here needs to be hard to guess.
#[derive(Clone)]
pub struct Dice(pub u64);

impl Dice {
    /// 0 up to, not including, 1.
    pub fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.roll()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Birds,
    Deer,
    Herd,
    Reindeer,
    Fireflies,
}

/// Which animals come next. Chance decides, and the time and the market change the odds: birds by day (more in the
/// morning and when the market is up), fireflies in the evening, more deer around dusk, more reindeer in December.
pub fn pick(dice: &mut Dice, view: View, hour: u32, december: bool, market: Option<&Market>) -> Kind {
    let up = market.and_then(|m| m.index.as_ref()).and_then(|i| i.change_pct).is_some_and(|pct| pct > 0.0);
    let day = view == View::Day;
    let dusk = (16..20).contains(&hour);
    let odds = [
        (Kind::Birds, if day { 3 + if hour < 11 { 2 } else { 0 } + if up { 2 } else { 0 } } else { 0 }),
        (Kind::Fireflies, if day { 0 } else { 4 }),
        (Kind::Deer, if dusk { 4 } else { 2 }),
        (Kind::Herd, if dusk { 4 } else { 2 }),
        (Kind::Reindeer, if december { 4 } else { 1 }),
    ];
    let total: u32 = odds.iter().map(|o| o.1).sum();
    let mut left = dice.roll() * total as f64;
    for (kind, weight) in odds {
        left -= weight as f64;
        if left < 0.0 {
            return kind;
        }
    }
    Kind::Deer
}

/// How many, from the numbers: birds for the share of the market that rises, a herd for the training streak,
/// fireflies for today's focus time.
pub fn count(kind: Kind, market: Option<&Market>, life: Option<&Life>) -> usize {
    match kind {
        Kind::Deer => 1,
        Kind::Birds => {
            let breadth = market.map(|m| m.breadth.clone()).unwrap_or_default();
            let moving = breadth.rising as f64 + breadth.falling as f64;
            if moving > 0.0 { 3 + (breadth.rising as f64 / moving * 8.0).round() as usize } else { 5 }
        }
        Kind::Herd => life.map_or(3, |l| l.training.streak.clamp(3, 6) as usize),
        Kind::Reindeer => 3,
        Kind::Fireflies => 10 + life.map_or(0, |l| (l.focus_today / 10).min(16) as usize),
    }
}

/// True when a task was ticked off between two downloads.
pub fn finished_a_task(before: &Life, now: &Life) -> bool {
    now.tasks_total > 0 && now.tasks_done > before.tasks_done
}

/// The part of the picture that changed, in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

struct Creature {
    /// Where it is when the visit starts, in units along its way. Zero is just off the screen.
    start: f64,
    /// Birds: height in the sky. Fireflies: the middle of their dance.
    x: f64,
    y: f64,
    size: f64,
    /// So that no two move alike.
    phase: f64,
    pace: f64,
    stag: bool,
}

struct Under {
    area: Area,
    pixels: Vec<u8>,
}

/// One group of animals, from the moment it appears until it is gone.
pub struct Visit {
    kind: Kind,
    creatures: Vec<Creature>,
    seconds: f64,
    leftwards: bool,
    evening: bool,
    width: f64,
    scale: f64,
    extra: f64,
    front: Vec<(f64, f64)>,
    pixels_wide: usize,
    /// The rows the animals can reach, and for each pixel in them whether it is free of data.
    rows: (usize, usize),
    free: Vec<bool>,
    under: Vec<Under>,
}

const DEER_SIZE: f64 = 42.0; // shoulder height
const REINDEER_SIZE: f64 = 46.0;
const BIRD_SPEED: f64 = 175.0; // units a second
const FIREFLY_SECONDS: f64 = 12.0;

/// How a run looks. Lengths are in shoulder heights.
struct Gait {
    /// Seconds for one full stride.
    stride: f64,
    /// The part of a stride that a hoof is on the ground, and how far the body moves meanwhile.
    stance: f64,
    reach: f64,
    /// When each hoof lands: near hind, far hind, near fore, far fore.
    lands: [f64; 4],
    lift: f64,
    bounce: f64,
    pitch: f64,
}

const GALLOP: Gait = Gait { stride: 0.5, stance: 0.23, reach: 0.96, lands: [0.0, 0.09, 0.44, 0.55], lift: 0.42, bounce: 0.09, pitch: 0.11 };
const TROT: Gait = Gait { stride: 0.62, stance: 0.36, reach: 0.92, lands: [0.0, 0.5, 0.5, 0.0], lift: 0.27, bounce: 0.03, pitch: 0.02 };

impl Gait {
    /// Shoulder heights a second. Follows from the hooves, so they never slide.
    fn speed(&self) -> f64 {
        self.reach / (self.stance * self.stride)
    }
}

impl Visit {
    /// `pixels` is the finished picture of `input`. None if the picture can't be made.
    pub fn new(kind: Kind, count: usize, dice: &mut Dice, input: &Input, renderer: &Renderer, pixels: &[u8]) -> Option<Self> {
        let place = scene::place(input);
        let (pixels_wide, pixels_high) = (input.size.0 as usize, input.size.1 as usize);
        if pixels.len() != pixels_wide * pixels_high * 4 {
            return None;
        }
        let mut creatures = Vec::with_capacity(count);
        let mut behind = 0.0;
        for i in 0..count {
            let mut creature = Creature { start: 0.0, x: 0.0, y: 0.0, size: 1.0, phase: dice.roll(), pace: dice.between(0.9, 1.1), stag: i % 3 == 0 };
            match kind {
                Kind::Birds => {
                    // Two loose lines behind the first bird.
                    let row = i.div_ceil(2) as f64;
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    creature.start = -row * 44.0 + dice.between(-9.0, 9.0);
                    creature.y = 326.0 + side * row * 6.5 + dice.between(-3.0, 3.0);
                    creature.size = dice.between(12.5, 15.5);
                }
                Kind::Fireflies => {
                    creature.x = place.width * (i as f64 + dice.roll()) / count as f64;
                    creature.y = dice.between(575.0, 790.0);
                    creature.size = dice.between(2.6, 4.2);
                }
                _ => {
                    let young = kind == Kind::Herd && i % 3 == 2;
                    creature.size = if young { 0.68 } else { dice.between(0.92, 1.06) } * if kind == Kind::Reindeer { REINDEER_SIZE } else { DEER_SIZE };
                    creature.start = -behind;
                    behind += dice.between(92.0, 135.0);
                }
            }
            creatures.push(creature);
        }
        let last = creatures.iter().map(|c| c.start).fold(0.0, f64::min);
        let speed = match kind {
            Kind::Birds => BIRD_SPEED,
            Kind::Reindeer => TROT.speed() * REINDEER_SIZE,
            _ => GALLOP.speed() * DEER_SIZE,
        };
        let seconds = if kind == Kind::Fireflies { FIREFLY_SECONDS } else { (place.width + 2.0 * EDGE - last) / speed };

        let (top, bottom) = match kind {
            Kind::Birds => (250.0, 400.0),
            Kind::Fireflies => (540.0, 830.0),
            _ => {
                let heights = || place.front.iter().map(|p| p.1);
                (heights().fold(f64::MAX, f64::min) - 125.0, heights().fold(f64::MIN, f64::max) + 12.0)
            }
        };
        let row = |y: f64| (((y + place.extra) * place.scale).max(0.0) as usize).min(pixels_high);
        let rows = (row(top), row(bottom));
        // Where the picture and the bare landscape are the same, there is no data. Kept only while the visit lasts.
        let bare = renderer.rows(&scene::landscape(input), input.size.0, rows.0 as u32, rows.1 as u32)?;
        let shown = &pixels[rows.0 * pixels_wide * 4..rows.1 * pixels_wide * 4];
        let same = |a: &[u8; 4], b: &[u8; 4]| (0..3).all(|i| a[i].abs_diff(b[i]) <= 3);
        let free = bare.as_chunks::<4>().0.iter().zip(shown.as_chunks::<4>().0).map(|(a, b)| same(a, b)).collect();

        Some(Self {
            kind,
            creatures,
            seconds,
            leftwards: dice.roll() < 0.5,
            evening: input.view == View::Evening,
            width: place.width,
            scale: place.scale,
            extra: place.extra,
            front: place.front,
            pixels_wide,
            rows,
            free,
            under: Vec::new(),
        })
    }

    /// How long the visit lasts.
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// Moves everything to `time` seconds after the start. Returns what changed; at the end the picture is as it was.
    pub fn step(&mut self, time: f64, pixels: &mut [u8]) -> Vec<Area> {
        let mut changed = self.clear(pixels);
        if time < self.seconds {
            for i in 0..self.creatures.len() {
                if self.kind == Kind::Fireflies {
                    self.firefly(i, time, pixels);
                } else {
                    let shapes = self.shapes(&self.creatures[i], time);
                    self.paint(&shapes, pixels);
                }
            }
            changed.extend(self.under.iter().map(|u| u.area));
        }
        changed
    }

    /// Puts the picture back as it was.
    pub fn clear(&mut self, pixels: &mut [u8]) -> Vec<Area> {
        let mut cleared = Vec::with_capacity(self.under.len() * 2);
        while let Some(Under { area, pixels: saved }) = self.under.pop() {
            let row = (area.right - area.left) * 4;
            for (y, line) in (area.top..area.bottom).zip(saved.chunks_exact(row)) {
                let at = (y * self.pixels_wide + area.left) * 4;
                pixels[at..at + row].copy_from_slice(line);
            }
            cleared.push(area);
        }
        cleared
    }

    /// Cut to the rows and columns that can be painted, and remembered so that it can be put back.
    fn save(&mut self, left: f64, top: f64, right: f64, bottom: f64, pixels: &[u8]) -> Option<Area> {
        let cut = |v: f64, low: usize, high: usize| (v.max(0.0) as usize).clamp(low, high);
        let area = Area {
            left: cut(left.floor(), 0, self.pixels_wide),
            top: cut(top.floor(), self.rows.0, self.rows.1),
            right: cut(right.ceil(), 0, self.pixels_wide),
            bottom: cut(bottom.ceil(), self.rows.0, self.rows.1),
        };
        if area.left >= area.right || area.top >= area.bottom {
            return None;
        }
        let mut saved = Vec::with_capacity((area.right - area.left) * (area.bottom - area.top) * 4);
        for y in area.top..area.bottom {
            saved.extend_from_slice(&pixels[(y * self.pixels_wide + area.left) * 4..(y * self.pixels_wide + area.right) * 4]);
        }
        self.under.push(Under { area, pixels: saved });
        Some(area)
    }

    fn is_free(&self, x: usize, y: usize) -> bool {
        self.free[(y - self.rows.0) * self.pixels_wide + x]
    }

    fn paint(&mut self, shapes: &[(Path, Color)], pixels: &mut [u8]) {
        let Some(bounds) = shapes.iter().map(|s| s.0.bounds()).reduce(|a, b| {
            Rect::from_ltrb(a.left().min(b.left()), a.top().min(b.top()), a.right().max(b.right()), a.bottom().max(b.bottom())).unwrap_or(a)
        }) else {
            return;
        };
        let (left, top, right, bottom) = (bounds.left() as f64, bounds.top() as f64, bounds.right() as f64, bounds.bottom() as f64);
        let Some(area) = self.save(left - 1.0, top - 1.0, right + 1.0, bottom + 1.0, pixels) else { return };
        let Some(mut picture) = Pixmap::new((area.right - area.left) as u32, (area.bottom - area.top) as u32) else { return };
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        for (path, color) in shapes {
            paint.set_color(*color);
            picture.fill_path(path, &paint, FillRule::Winding, Transform::from_translate(-(area.left as f32), -(area.top as f32)), None);
        }
        let painted = picture.data().as_chunks::<4>().0;
        for (i, color) in painted.iter().enumerate().filter(|(_, c)| c[3] > 0) {
            let (x, y) = (area.left + i % (area.right - area.left), area.top + i / (area.right - area.left));
            if self.is_free(x, y) {
                let at = (y * self.pixels_wide + x) * 4;
                for (channel, value) in [color[2], color[1], color[0]].into_iter().enumerate() {
                    let below = pixels[at + channel] as u32 * (255 - color[3] as u32) / 255;
                    pixels[at + channel] = (value as u32 + below).min(255) as u8;
                }
            }
        }
    }

    /// A small light that drifts and blinks.
    fn firefly(&mut self, i: usize, time: f64, pixels: &mut [u8]) {
        let fly = &self.creatures[i];
        let turn = TAU * fly.phase;
        let x = fly.x + 34.0 * (time * 0.5 * fly.pace + turn).sin() + 12.0 * (time * 1.3 + turn * 2.0).sin();
        let y = fly.y + 20.0 * (time * 0.7 * fly.pace + turn * 3.0).sin() + 6.0 * (time * 1.9 + turn).cos();
        let edges = (time / 1.5).min((self.seconds - time) / 1.5).clamp(0.0, 1.0);
        let blink = (0.5 + 0.5 * (time * 2.1 * fly.pace + turn * 5.0).sin()).powi(2);
        let light = edges * (0.12 + 0.88 * blink);
        let (x, y, core, glow) = (x * self.scale, (y + self.extra) * self.scale, fly.size * self.scale, fly.size * 7.0 * self.scale);
        let Some(area) = self.save(x - glow, y - glow, x + glow, y + glow, pixels) else { return };
        for py in area.top..area.bottom {
            for px in area.left..area.right {
                let far = (px as f64 + 0.5 - x).hypot(py as f64 + 0.5 - y);
                if far >= glow || !self.is_free(px, py) {
                    continue;
                }
                let halo = 0.5 * (1.0 - far / glow).powi(3);
                let alpha = light * halo.max((core + 0.5 - far).clamp(0.0, 1.0));
                let at = (py * self.pixels_wide + px) * 4;
                for (channel, value) in [140.0, 232.0, 255.0].into_iter().enumerate() {
                    let below = pixels[at + channel] as f64;
                    pixels[at + channel] = (below + (value - below) * alpha).round() as u8;
                }
            }
        }
    }

    fn shapes(&self, creature: &Creature, time: f64) -> Vec<(Path, Color)> {
        let speed = match self.kind {
            Kind::Birds => BIRD_SPEED,
            Kind::Reindeer => TROT.speed() * REINDEER_SIZE,
            _ => GALLOP.speed() * DEER_SIZE,
        };
        let along = creature.start + speed * time - EDGE;
        if !(-EDGE..=self.width + EDGE).contains(&along) {
            return Vec::new();
        }
        let (x, facing) = if self.leftwards { (self.width - along, -1.0) } else { (along, 1.0) };
        let mut pen = Pen { shapes: Vec::with_capacity(16), x, y: 0.0, size: creature.size, facing, scale: self.scale, extra: self.extra };
        if self.kind == Kind::Birds {
            pen.y = creature.y + 5.0 * (time * 0.9 + creature.phase * TAU).sin();
            bird(&mut pen, time * 2.3 * creature.pace + creature.phase, if self.evening { "#0a1a28" } else { "#12303a" });
        } else {
            let gait = if self.kind == Kind::Reindeer { &TROT } else { &GALLOP };
            // Shorter legs take quicker strides at the same speed.
            let stride = gait.speed() * gait.stride * creature.size;
            let ground = |x: f64| height(&self.front, x);
            deer(&mut pen, &ground, gait, along / stride + creature.phase, self.kind == Kind::Reindeer, creature.stag, self.evening);
        }
        pen.shapes
    }
}

/// Room beside the screen to walk in from.
const EDGE: f64 = 90.0;

fn height(front: &[(f64, f64)], x: f64) -> f64 {
    let Some(next) = front.iter().position(|p| p.0 > x) else { return front.last().map_or(0.0, |p| p.1) };
    if next == 0 {
        return front[0].1;
    }
    let (a, b) = (front[next - 1], front[next]);
    a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
}

fn color(hex: &str) -> Color {
    let value = u32::from_str_radix(&hex[1..], 16).unwrap_or(0);
    Color::from_rgba8((value >> 16) as u8, (value >> 8) as u8, value as u8, 255)
}

type Point = (f64, f64);

/// Turns a shape in the animal's own measure (its size is 1, it looks right, up is positive) into pixels.
struct Pen {
    shapes: Vec<(Path, Color)>,
    x: f64,
    y: f64,
    size: f64,
    facing: f64,
    scale: f64,
    extra: f64,
}

impl Pen {
    fn at(&self, (x, y): Point) -> (f32, f32) {
        (((self.x + x * self.size * self.facing) * self.scale) as f32, ((self.y - y * self.size + self.extra) * self.scale) as f32)
    }

    /// A closed, soft shape through the points.
    fn blob(&mut self, points: &[Point], fill: Color) {
        let mut path = PathBuilder::new();
        let n = points.len();
        let start = self.at(points[0]);
        path.move_to(start.0, start.1);
        for i in 0..n {
            let (a, b, c, d) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n], points[(i + 2) % n]);
            let one = self.at((b.0 + (c.0 - a.0) / 6.0, b.1 + (c.1 - a.1) / 6.0));
            let two = self.at((c.0 - (d.0 - b.0) / 6.0, c.1 - (d.1 - b.1) / 6.0));
            let to = self.at(c);
            path.cubic_to(one.0, one.1, two.0, two.1, to.0, to.1);
        }
        path.close();
        self.shapes.extend(path.finish().map(|path| (path, fill)));
    }

    /// A round-ended stroke.
    fn stroke(&mut self, points: &[Point], width: f64, fill: Color) {
        let mut path = PathBuilder::new();
        for (i, point) in points.iter().enumerate() {
            let (x, y) = self.at(*point);
            if i == 0 { path.move_to(x, y) } else { path.line_to(x, y) }
        }
        let stroke = Stroke { width: (width * self.size * self.scale) as f32, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        self.shapes.extend(path.finish().and_then(|path| path.stroke(&stroke, 1.0)).map(|path| (path, fill)));
    }

    /// One part of a leg, thinner towards the end.
    fn limb(&mut self, from: Point, to: Point, thick: f64, thin: f64, fill: Color) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy).max(1e-6);
        let (nx, ny) = (-dy / length, dx / length);
        let side = |p: Point, r: f64| (p.0 + nx * r, p.1 + ny * r);
        let mut path = PathBuilder::new();
        for (i, point) in [side(from, thick), side(to, thin), side(to, -thin), side(from, -thick)].into_iter().enumerate() {
            let (x, y) = self.at(point);
            if i == 0 { path.move_to(x, y) } else { path.line_to(x, y) }
        }
        path.close();
        self.shapes.extend(path.finish().map(|path| (path, fill)));
        for (point, r) in [(from, thick), (to, thin)] {
            let (x, y) = self.at(point);
            self.shapes.extend(PathBuilder::from_circle(x, y, (r * self.size * self.scale) as f32).map(|path| (path, fill)));
        }
    }
}

fn bird(pen: &mut Pen, beat: f64, dark: &str) {
    let dark = color(dark);
    // Down quickly, up slowly, then a short glide.
    let beat = beat.rem_euclid(1.0);
    let up = if beat < 0.35 { (PI * beat / 0.35).cos() } else { -(PI * ((beat - 0.35) / 0.65)).cos() };
    let lift = 0.15 + 0.85 * up;
    for (shift, reach) in [(0.16, 0.86), (0.0, 1.0)] {
        let (elbow, tip) = ((0.02 + shift, 0.55 * lift * reach + 0.12), (-0.42 + shift, 1.15 * lift * reach));
        pen.blob(&[(0.32 + shift, 0.08), (elbow.0 + 0.16, elbow.1 + 0.04), tip, (elbow.0 - 0.26, elbow.1 - 0.12), (-0.28 + shift, 0.02)], dark);
    }
    pen.blob(&[(-1.0, 0.1), (-0.45, 0.1), (0.2, 0.17), (0.62, 0.17), (0.92, 0.08), (0.6, 0.0), (0.1, -0.1), (-0.5, -0.02), (-0.98, -0.02)], dark);
}

/// Where a joint goes when two bones of these lengths connect two points. `side` picks which way it bends.
fn joint(from: Point, to: Point, first: f64, second: f64, side: f64) -> Point {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let far = dx.hypot(dy).clamp((first - second).abs() + 1e-3, first + second - 1e-3);
    let along = (first * first - second * second + far * far) / (2.0 * far);
    let out = (first * first - along * along).max(0.0).sqrt() * side;
    let length = dx.hypot(dy).max(1e-6);
    let (ux, uy) = (dx / length, dy / length);
    (from.0 + ux * along - uy * out, from.1 + uy * along + ux * out)
}

fn turn((x, y): Point, (cx, cy): Point, angle: f64) -> Point {
    let (sin, cos) = angle.sin_cos();
    (cx + (x - cx) * cos - (y - cy) * sin, cy + (x - cx) * sin + (y - cy) * cos)
}

fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn deer(pen: &mut Pen, ground: &dyn Fn(f64) -> f64, gait: &Gait, stride: f64, reindeer: bool, antlers: bool, evening: bool) {
    let (coat, far_leg, pale, horn) = match (reindeer, evening) {
        (false, false) => ("#b87f55", "#8b5c40", "#fbe6cb", "#ecd2ae"),
        (false, true) => ("#a87450", "#7a5240", "#ecd6bd", "#d9bf9c"),
        (true, false) => ("#8d776a", "#675750", "#efe5d8", "#e6d3b8"),
        (true, true) => ("#80706a", "#5b504e", "#ddd4ca", "#d2c0a6"),
    };
    let (coat, far_leg, pale, horn) = (color(coat), color(far_leg), color(pale), color(horn));

    // The body leans with the hill, and rocks with the stride.
    let (x, size, facing) = (pen.x, pen.size, pen.facing);
    let (back, chest) = (ground(x - 0.55 * size * facing), ground(x + 0.5 * size * facing));
    pen.y = (back + chest) / 2.0;
    let base = pen.y;
    let level = |lx: f64| (base - ground(x + lx * size * facing)) / size;
    let slope = ((back - chest) / size / 1.05).atan();
    let angle = TAU * stride;
    let rock = slope * 0.8 + gait.pitch * (angle - 0.9).sin();
    let bounce = if gait.pitch > 0.05 { gait.bounce * (angle + 1.9).sin() + 0.02 } else { gait.bounce * (2.0 * angle + 2.4).sin() };
    let body = |p: Point| {
        let (px, py) = turn(p, (0.0, 0.85), rock);
        (px, py + bounce)
    };
    let nod = if reindeer { -0.2 } else { 0.0 } - 0.5 * gait.pitch * (angle - 0.9).sin();
    // The neck bends: all of the nod at the head, none at the shoulders.
    let head = |p: Point| body(turn(p, (0.38, 0.98), nod * ((p.1 - 0.95) / 0.5).clamp(0.0, 1.0)));

    let leg = |pen: &mut Pen, fore: bool, lands: f64, fill: Color| {
        let phase = (stride - lands).rem_euclid(1.0);
        let hip = body(if fore { (0.36, 0.76) } else { (-0.42, 0.82) });
        let middle = if fore { 0.42 } else { -0.4 };
        let half = gait.reach / 2.0;
        // The hoof: on the ground it moves back as fast as the body moves on, then it swings forward again.
        let (foot_x, lift, lean) = if phase < gait.stance {
            let t = phase / gait.stance;
            (middle + half - gait.reach * t, 0.0, 0.32 - 0.85 * t)
        } else {
            let t = (phase - gait.stance) / (1.0 - gait.stance);
            let fold = (PI * t).sin();
            (middle - half + gait.reach * ease(t), gait.lift * if fore { 1.0 } else { 0.6 } * (PI * t.powf(0.85)).sin().max(0.0), -0.53 + 0.85 * ease(t) - if fore { 1.0 } else { 0.75 } * fold * (1.0 - t).sqrt())
        };
        let foot = (foot_x, level(foot_x) + lift + 0.03);
        let cannon = if fore { 0.27 } else { 0.34 };
        let ankle = (foot.0 - cannon * lean.sin(), foot.1 + cannon * lean.cos());
        let (upper, lower) = if fore { (0.29, 0.29) } else { (0.33, 0.35) };
        let knee = joint(hip, ankle, upper, lower, if fore { -1.0 } else { 1.0 });
        let knee = (knee.0, knee.1.min(hip.1 - 0.1)); // never above the back
        let sturdy = if reindeer { 1.15 } else { 1.0 };
        pen.limb(hip, knee, if fore { 0.115 } else { 0.16 }, 0.07 * sturdy, fill);
        pen.limb(knee, ankle, 0.07 * sturdy, 0.042 * sturdy, fill);
        pen.limb(ankle, foot, 0.04 * sturdy, 0.032 * sturdy, fill);
    };

    leg(pen, false, gait.lands[1], far_leg);
    leg(pen, true, gait.lands[3], far_leg);
    let horns = |pen: &mut Pen, shift: f64, fill: Color| {
        let p = |x: f64, y: f64| head((x + shift, y));
        if reindeer {
            pen.stroke(&[p(0.74, 1.54), p(0.58, 1.74), p(0.52, 1.96), p(0.6, 2.16), p(0.78, 2.28)], 0.055, fill);
            pen.stroke(&[p(0.6, 2.16), p(0.62, 2.34)], 0.045, fill);
            pen.stroke(&[p(0.52, 1.96), p(0.4, 2.06)], 0.04, fill);
            pen.stroke(&[p(0.64, 1.67), p(0.84, 1.76), p(0.96, 1.72)], 0.045, fill);
        } else {
            pen.stroke(&[p(0.74, 1.53), p(0.62, 1.7), p(0.62, 1.87), p(0.74, 2.02)], 0.045, fill);
            pen.stroke(&[p(0.62, 1.87), p(0.52, 2.02)], 0.036, fill);
            pen.stroke(&[p(0.64, 1.67), p(0.8, 1.79)], 0.036, fill);
        }
    };
    if antlers || reindeer {
        horns(pen, 0.1, far_leg);
    }

    let tail = [(-0.6, 1.0), (-0.72, 1.12), (-0.8, 1.1), (-0.74, 0.96), (-0.62, 0.86)].map(body);
    pen.blob(&tail, pale);
    let deep = if reindeer { 0.06 } else { 0.0 };
    let torso = [(-0.64, 0.92), (-0.5, 1.05), (-0.15, 1.01), (0.2, 1.04), (0.46, 1.03), (0.56, 0.84), (0.42, 0.66 - deep), (0.05, 0.67 - deep), (-0.28, 0.73 - deep), (-0.54, 0.7)];
    pen.blob(&torso.map(body), coat);
    let neck = [(0.16, 1.02), (0.4, 1.17), (0.6, 1.46), (0.72, 1.56), (0.84, 1.42), (0.72, 1.14), (0.6, 0.8), (0.36, 0.74)];
    pen.blob(&neck.map(head), coat);
    if reindeer {
        pen.blob(&[(0.52, 1.1), (0.68, 1.36), (0.8, 1.36), (0.76, 1.1), (0.64, 0.78), (0.5, 0.74), (0.44, 0.88)].map(head), pale);
    }
    pen.blob(&[(0.62, 1.52), (0.76, 1.6), (0.92, 1.5), (1.1, 1.39), (1.11, 1.31), (0.96, 1.3), (0.78, 1.35)].map(head), coat);
    pen.blob(&[(0.7, 1.53), (0.58, 1.68), (0.5, 1.68), (0.56, 1.57)].map(head), coat);
    leg(pen, false, gait.lands[0], coat);
    leg(pen, true, gait.lands[2], coat);
    if antlers || reindeer {
        horns(pen, 0.0, horn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{sample_life, sample_market};
    use crate::scene::Now;

    const ALL: [Kind; 5] = [Kind::Birds, Kind::Deer, Kind::Herd, Kind::Reindeer, Kind::Fireflies];

    fn with_scene(hour: u32, size: (u32, u32), check: impl Fn(&Input, &Renderer, Vec<u8>)) {
        let (market, life) = (sample_market(), sample_life());
        let now = Now { hour, minute: 15, date: "Thursday 24 December".into(), weekday: 3 };
        let input = Input { now: &now, view: now.view(), market: Some(&market), life: Some(&life), note: "Sample data", size };
        let renderer = Renderer::new(&[]);
        let pixels = renderer.bgrx(&scene::draw(&input), size.0, size.1).unwrap();
        check(&input, &renderer, pixels);
    }

    #[test]
    fn the_picture_is_untouched_afterwards_and_the_data_all_along() {
        for (hour, size) in [(11, (1280, 720)), (20, (1280, 720)), (20, (720, 1280))] {
            with_scene(hour, size, |input, renderer, clean| {
                let bare = renderer.rows(&scene::landscape(input), size.0, 0, size.1).unwrap();
                for kind in ALL {
                    let mut pixels = clean.clone();
                    let mut visit = Visit::new(kind, 6, &mut Dice(7), input, renderer, &clean).unwrap();
                    let mut seen = false;
                    for step in 0..12 {
                        let areas = visit.step(visit.seconds() * step as f64 / 11.5, &mut pixels);
                        for (i, (now, before)) in pixels.as_chunks::<4>().0.iter().zip(clean.as_chunks::<4>().0).enumerate() {
                            if now != before {
                                let (x, y) = (i % size.0 as usize, i / size.0 as usize);
                                assert!(areas.iter().any(|a| (a.left..a.right).contains(&x) && (a.top..a.bottom).contains(&y)), "{kind:?} drew outside its area");
                                assert!((0..3).all(|c| before[c].abs_diff(bare[i * 4 + c]) <= 3), "{kind:?} drew over data");
                                seen = true;
                            }
                        }
                    }
                    assert!(seen, "{kind:?} never showed");
                    visit.step(visit.seconds(), &mut pixels);
                    assert!(pixels == clean, "{kind:?} left something behind");
                }
            });
        }
    }

    #[test]
    fn any_size_and_no_data_is_fine() {
        let now = Now { hour: 20, minute: 0, date: String::new(), weekday: 0 };
        let renderer = Renderer::new(&[]);
        for size in [(1, 1), (300, 40), (40, 300)] {
            let input = Input { now: &now, view: now.view(), market: None, life: None, note: "", size };
            let mut pixels = renderer.bgrx(&scene::draw(&input), size.0, size.1).unwrap();
            for kind in ALL {
                if let Some(mut visit) = Visit::new(kind, count(kind, None, None), &mut Dice(1), &input, &renderer, &pixels) {
                    for step in 0..20 {
                        visit.step(visit.seconds() * step as f64 / 19.0, &mut pixels);
                    }
                }
            }
        }
    }

    #[test]
    fn visits_are_short() {
        with_scene(20, (1920, 1080), |input, renderer, pixels| {
            for kind in ALL {
                let most = count(kind, input.market, input.life);
                let visit = Visit::new(kind, most, &mut Dice(3), input, renderer, &pixels).unwrap();
                assert!((4.0..16.0).contains(&visit.seconds()), "{kind:?} takes {} s", visit.seconds());
            }
        });
    }

    #[test]
    fn birds_by_day_and_fireflies_in_the_evening() {
        let mut dice = Dice(5);
        let picks = |dice: &mut Dice, view, hour| (0..400).map(|_| pick(dice, view, hour, true, None)).collect::<Vec<_>>();
        let (day, evening) = (picks(&mut dice, View::Day, 9), picks(&mut dice, View::Evening, 21));
        assert!(day.contains(&Kind::Birds) && !day.contains(&Kind::Fireflies));
        assert!(evening.contains(&Kind::Fireflies) && !evening.contains(&Kind::Birds));
        for kind in [Kind::Deer, Kind::Herd, Kind::Reindeer] {
            assert!(day.contains(&kind) && evening.contains(&kind));
        }
    }

    #[test]
    fn the_numbers_set_how_many() {
        let (market, life) = (sample_market(), sample_life());
        assert_eq!(count(Kind::Birds, Some(&market), None), 8);
        assert_eq!(count(Kind::Herd, None, Some(&life)), 6);
        assert_eq!(count(Kind::Fireflies, None, Some(&life)), 19);
        assert_eq!(count(Kind::Herd, None, None), 3);
    }

    #[test]
    fn notices_a_finished_task() {
        let before = sample_life();
        let mut now = before.clone();
        assert!(!finished_a_task(&before, &now));
        now.tasks_done += 1;
        assert!(finished_a_task(&before, &now));
        assert!(!finished_a_task(&now, &before)); // a new day starts at zero
    }
}
