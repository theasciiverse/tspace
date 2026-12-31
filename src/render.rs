//! Drawing the arena in Braille: 2x4 dots per cell, one dot colour per cell
//! (the colour of the most important thing in it) over a background colour.
//! One 16 px tile is 4x4 dots, so 4 px per dot and a tile is two cells wide
//! and one tall.
//!
//! Dots carry everything with an outline: ships, shots, wall edges, floor
//! marks. Backgrounds carry the bodies: the floor, the walls (a cell half
//! covered by a wall gets half its colour, so they glide as smoothly as the
//! dots do), shadows, and the light that shots, engines and blasts throw.
//!
//! Also the client-side effects (`Fx`: sparks, trails, wreckage, scorch
//! marks), made from the world's events, so host and guests show the same
//! thing.

use crate::arena::TILE;
use crate::ships;
use crate::world::{Event, PickupKind, Player, ShotKind, World};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

pub const PX_PER_DOT: f32 = 4.0;

pub const SLOT_COLOURS: [Color; 8] = [
    Color::Rgb(90, 220, 255),
    Color::Rgb(255, 170, 60),
    Color::Rgb(130, 235, 110),
    Color::Rgb(240, 110, 220),
    Color::Rgb(245, 230, 90),
    Color::Rgb(255, 95, 95),
    Color::Rgb(135, 150, 255),
    Color::Rgb(235, 235, 235),
];

/// Team games: red and blue, a few shades each so teammates differ.
const TEAM_COLOURS: [[Color; 4]; 2] = [
    [Color::Rgb(255, 95, 95), Color::Rgb(255, 150, 110), Color::Rgb(230, 80, 140), Color::Rgb(255, 185, 160)],
    [Color::Rgb(90, 170, 255), Color::Rgb(120, 215, 255), Color::Rgb(120, 130, 255), Color::Rgb(170, 200, 255)],
];

pub fn team_colour(team: u8) -> Color {
    TEAM_COLOURS[team as usize % 2][0]
}

/// A player's colour: by slot, or by team in a team game.
pub fn player_colour(w: &World, i: usize) -> Color {
    if !w.s.teams {
        return SLOT_COLOURS[i % 8];
    }
    let team = w.player(i).map_or(0, |p| p.team);
    let shade = (0..i).filter(|&j| w.player(j).is_some_and(|q| q.team == team)).count();
    TEAM_COLOURS[team as usize % 2][shade % 4]
}

type Rgb = [f32; 3];

/// What is drawn on an arena's floor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Marks {
    /// Plates with rivets and glowing seams.
    Plates,
    /// Hairline cracks.
    Cracks,
    /// A fine grid with crosses, over stars.
    Grid,
    /// Chevrons along the lanes.
    Lanes,
    /// Circles round the middle, over stars.
    Rings,
    /// Clusters of pebbles.
    Pebbles,
}

/// An arena's colours: its `theme:` line picks one.
pub struct Theme {
    floor: Rgb,
    /// The seams, pads and other lights in the floor.
    glow: Rgb,
    mark: Color,
    wall: Rgb,
    /// Wall edges towards the light (up and left) and away from it.
    lit: Rgb,
    unlit: Rgb,
    marks: Marks,
}

const THEMES: [(&str, Theme); 6] = [
    ("ember", Theme { floor: [25.0, 21.0, 28.0], glow: [255.0, 110.0, 40.0], mark: Color::Rgb(84, 72, 84), wall: [76.0, 64.0, 78.0], lit: [235.0, 176.0, 130.0], unlit: [120.0, 84.0, 84.0], marks: Marks::Plates }),
    ("ice", Theme { floor: [12.0, 25.0, 37.0], glow: [90.0, 200.0, 255.0], mark: Color::Rgb(48, 88, 112), wall: [34.0, 66.0, 88.0], lit: [190.0, 238.0, 255.0], unlit: [70.0, 128.0, 160.0], marks: Marks::Cracks }),
    ("violet", Theme { floor: [23.0, 17.0, 42.0], glow: [200.0, 90.0, 255.0], mark: Color::Rgb(88, 66, 138), wall: [80.0, 54.0, 124.0], lit: [226.0, 176.0, 255.0], unlit: [116.0, 78.0, 168.0], marks: Marks::Grid }),
    ("rust", Theme { floor: [32.0, 23.0, 18.0], glow: [255.0, 190.0, 60.0], mark: Color::Rgb(116, 84, 44), wall: [84.0, 54.0, 38.0], lit: [255.0, 206.0, 140.0], unlit: [146.0, 92.0, 62.0], marks: Marks::Lanes }),
    ("reef", Theme { floor: [10.0, 27.0, 34.0], glow: [60.0, 240.0, 200.0], mark: Color::Rgb(40, 98, 102), wall: [22.0, 74.0, 78.0], lit: [140.0, 248.0, 222.0], unlit: [52.0, 134.0, 134.0], marks: Marks::Rings }),
    ("moss", Theme { floor: [27.0, 30.0, 19.0], glow: [190.0, 230.0, 80.0], mark: Color::Rgb(88, 94, 56), wall: [54.0, 60.0, 36.0], lit: [206.0, 220.0, 136.0], unlit: [106.0, 116.0, 70.0], marks: Marks::Pebbles }),
];

pub fn theme(name: &str) -> &'static Theme {
    THEMES.iter().find(|(n, _)| *n == name).map_or(&THEMES[0].1, |(_, t)| t)
}

const STAR: Color = Color::Rgb(62, 66, 90);
const STAR_BRIGHT: Color = Color::Rgb(120, 126, 156);

fn rgb(c: Color) -> Rgb {
    if let Color::Rgb(r, g, b) = c { [r as f32, g as f32, b as f32] } else { [200.0; 3] }
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

fn colour(c: Rgb) -> Color {
    Color::Rgb(c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8)
}

pub fn pickup_colour(k: PickupKind) -> Color {
    match k {
        PickupKind::Overcharge => Color::Rgb(110, 255, 140),
        PickupKind::Scatter => Color::Rgb(255, 150, 60),
        PickupKind::Shroud => Color::Rgb(185, 120, 255),
        PickupKind::Overdrive => Color::Rgb(80, 235, 235),
        PickupKind::Repulsor => Color::Rgb(240, 240, 255),
    }
}

/// Draw priorities: higher wins the cell's colour.
mod prio {
    pub const STAR: u8 = 0;
    pub const MARK: u8 = 1;
    pub const WALL: u8 = 2;
    pub const FX: u8 = 3;
    pub const PICKUP: u8 = 4;
    pub const MINE: u8 = 5;
    pub const SHOT: u8 = 6;
    pub const BLAST: u8 = 7;
    pub const SHIP: u8 = 8;
    pub const ME: u8 = 9;
}

const BIT: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    cols: u16,
    bits: Vec<u8>,
    colour: Vec<Color>,
    prio: Vec<u8>,
    /// Background per cell; without one a cell keeps what is behind it.
    bg: Option<Vec<Rgb>>,
    /// Light falling on the cell, added to its background and wall edges.
    light: Vec<Rgb>,
}

impl Canvas {
    pub fn new(cols: u16, rows: u16) -> Canvas {
        let n = cols as usize * rows as usize;
        Canvas { w: cols as i32 * 2, h: rows as i32 * 4, cols, bits: vec![0; n], colour: vec![Color::Reset; n], prio: vec![0; n], bg: None, light: vec![[0.0; 3]; n] }
    }

    /// Take dots away again (a cockpit, the gap between two parts).
    fn clear(&mut self, x: i32, y: i32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let cell = (y / 4) as usize * self.cols as usize + (x / 2) as usize;
            self.bits[cell] &= !BIT[(x % 2) as usize][(y % 4) as usize];
        }
    }

    /// A dot on the floor, kept out of cells that show a wall's edge (they
    /// have one dot colour between them).
    fn mark(&mut self, x: i32, y: i32, colour: Color) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h && self.prio[(y / 4) as usize * self.cols as usize + (x / 2) as usize] < prio::WALL {
            self.dot(x, y, colour, prio::MARK);
        }
    }

    /// Light around a point (dots), fading to nothing at `r`.
    fn glow(&mut self, x: f32, y: f32, r: f32, c: Rgb, k: f32) {
        let (x0, x1) = (((x - r) / 2.0).floor().max(0.0) as i32, ((x + r) / 2.0).ceil().min(self.w as f32 / 2.0) as i32);
        let (y0, y1) = (((y - r) / 4.0).floor().max(0.0) as i32, ((y + r) / 4.0).ceil().min(self.h as f32 / 4.0) as i32);
        for cy in y0..y1 {
            for cx in x0..x1 {
                let d = (cx as f32 * 2.0 + 1.0 - x).hypot(cy as f32 * 4.0 + 2.0 - y) / r;
                if d < 1.0 {
                    let f = (1.0 - d) * (1.0 - d) * k;
                    let l = &mut self.light[cy as usize * self.cols as usize + cx as usize];
                    *l = [l[0] + c[0] * f, l[1] + c[1] * f, l[2] + c[2] * f];
                }
            }
        }
    }

    pub fn dot(&mut self, x: i32, y: i32, colour: Color, prio: u8) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let cell = (y / 4) as usize * self.cols as usize + (x / 2) as usize;
        self.bits[cell] |= BIT[(x % 2) as usize][(y % 4) as usize];
        if prio >= self.prio[cell] {
            self.prio[cell] = prio;
            self.colour[cell] = colour;
        }
    }

    pub fn line(&mut self, (x0, y0): (f32, f32), (x1, y1): (f32, f32), colour: Color, prio: u8) {
        let n = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as i32;
        for i in 0..=n {
            let f = i as f32 / n as f32;
            self.dot((x0 + (x1 - x0) * f).round() as i32, (y0 + (y1 - y0) * f).round() as i32, colour, prio);
        }
    }

    pub fn blit(&self, buf: &mut Buffer, area: Rect) {
        for row in 0..area.height.min((self.h / 4) as u16) {
            for col in 0..area.width.min(self.cols) {
                let i = row as usize * self.cols as usize + col as usize;
                let Some(cell) = buf.cell_mut((area.x + col, area.y + row)) else { continue };
                let l = self.light[i];
                if let Some(bg) = &self.bg {
                    // in steps of 3, so faint light doesn't repaint every cell
                    let c = [0, 1, 2].map(|k| ((bg[i][k] + l[k]).min(235.0) / 3.0).round() * 3.0);
                    cell.set_bg(colour(c));
                }
                if self.bits[i] == 0 {
                    continue;
                }
                let ch = char::from_u32(0x2800 + self.bits[i] as u32).unwrap_or(' ');
                let fg = if self.prio[i] <= prio::WALL && self.bg.is_some() {
                    let c = rgb(self.colour[i]);
                    colour([0, 1, 2].map(|k| c[k] + ((l[k] * 1.5) / 4.0).round() * 4.0))
                } else {
                    self.colour[i]
                };
                cell.set_char(ch).set_fg(fg);
            }
        }
    }
}

/// What a particle is made of: its colour over its life.
#[derive(Clone, Copy)]
enum Stuff {
    /// White, yellow, orange, red, then a dark ember.
    Fire,
    Smoke,
    Spark(Color),
}

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
    span: f32,
    stuff: Stuff,
}

impl Particle {
    fn colour(&self) -> Color {
        let k = (self.life / self.span).clamp(0.0, 1.0);
        match self.stuff {
            Stuff::Fire => match k {
                k if k > 0.8 => Color::Rgb(255, 250, 220),
                k if k > 0.6 => Color::Rgb(255, 220, 110),
                k if k > 0.4 => Color::Rgb(255, 150, 50),
                k if k > 0.2 => Color::Rgb(215, 75, 35),
                _ => Color::Rgb(110, 50, 45),
            },
            Stuff::Smoke => dim(Color::Rgb(150, 145, 150), 0.35 + 0.65 * k),
            Stuff::Spark(c) => dim(c, 0.3 + 0.7 * k),
        }
    }
}

struct Ring {
    x: f32,
    y: f32,
    r: f32,
    t: f32,
}

/// A flash of light.
struct Flash {
    x: f32,
    y: f32,
    r: f32,
    life: f32,
    span: f32,
    c: Rgb,
}

/// A piece of a wreck, tumbling.
struct Scrap {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    turn: f32,
    spin: f32,
    len: f32,
    life: f32,
    colour: Color,
}

/// A burnt patch of floor.
struct Scorch {
    x: f32,
    y: f32,
    r: f32,
    age: f32,
}

/// Where a ship's engine burned lately.
struct Wake {
    x: f32,
    y: f32,
    age: f32,
    burn: bool,
    /// The engine was off just before: no line from the last point.
    fresh: bool,
}

const RING_FOR: f32 = 0.4;
const SCRAP_FOR: f32 = 3.0;
const SCORCH_FOR: f32 = 16.0;
const WAKE_FOR: f32 = 0.75;
const MAX_PARTS: usize = 1400;

/// Visual effects, made from events and the ships' state.
#[derive(Default)]
pub struct Fx {
    parts: Vec<Particle>,
    rings: Vec<Ring>,
    flashes: Vec<Flash>,
    scraps: Vec<Scrap>,
    scorches: Vec<Scorch>,
    wakes: [std::collections::VecDeque<Wake>; 8],
    seed: u32,
    /// Seconds of screen shake left.
    pub shake: f32,
}

impl Fx {
    fn rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    fn burst(&mut self, x: f32, y: f32, n: usize, speed: f32, life: f32, stuff: Stuff) {
        for _ in 0..n {
            let a = self.rand() * std::f32::consts::TAU;
            let s = speed * (0.15 + 0.85 * self.rand());
            let span = life * (0.4 + 0.6 * self.rand());
            self.parts.push(Particle { x, y, vx: a.cos() * s, vy: a.sin() * s, life: span, span, stuff });
        }
    }

    fn flash(&mut self, x: f32, y: f32, r: f32, span: f32, c: Rgb) {
        self.flashes.push(Flash { x, y, r, life: span, span, c });
    }

    pub fn event(&mut self, e: &Event, w: &World, me: usize) {
        match *e {
            Event::Fire { who, x, y } => {
                if let Some(p) = w.player(who as usize) {
                    let ((hx, hy), r) = (p.heading(), p.radius());
                    self.flash(x + hx * r * 1.6, y + hy * r * 1.6, 34.0, 0.07, [170.0, 150.0, 110.0]);
                }
            }
            Event::Hit { x, y, .. } => {
                self.burst(x, y, 7, 190.0, 0.3, Stuff::Fire);
                self.flash(x, y, 40.0, 0.1, [160.0, 130.0, 90.0]);
            }
            Event::Blast { x, y, r } => {
                self.rings.push(Ring { x, y, r, t: 0.0 });
                self.burst(x, y, 46, r * 3.6, 0.6, Stuff::Fire);
                self.burst(x, y, 12, r * 1.2, 1.1, Stuff::Smoke);
                self.flash(x, y, r * 3.2, 0.45, [230.0, 130.0, 50.0]);
                self.scorch(x, y, r * 0.75);
                if let Some(p) = w.player(me)
                    && (p.x - x).hypot(p.y - y) < 400.0
                {
                    self.shake = self.shake.max(0.25);
                }
            }
            Event::Pulse { x, y, r } => {
                self.rings.push(Ring { x, y, r, t: 0.0 });
                self.burst(x, y, 40, r * 3.0, 0.4, Stuff::Spark(pickup_colour(PickupKind::Repulsor)));
                self.flash(x, y, r * 1.6, 0.4, [150.0, 150.0, 200.0]);
            }
            Event::Died { who, x, y, .. } => {
                let c = player_colour(w, who as usize);
                let (vx, vy, r) = w.player(who as usize).map_or((0.0, 0.0, 11.0), |p| (p.vx, p.vy, p.radius()));
                self.burst(x, y, 70, 300.0, 0.9, Stuff::Fire);
                self.burst(x, y, 26, 330.0, 0.8, Stuff::Spark(c));
                self.burst(x, y, 18, 70.0, 2.0, Stuff::Smoke);
                self.rings.push(Ring { x, y, r: 54.0, t: 0.0 });
                self.flash(x, y, 230.0, 0.6, [255.0, 170.0, 90.0]);
                self.scorch(x, y, 38.0);
                // the hull comes apart and drifts on the way it was going
                for k in 0..6 {
                    let a = (k as f32 + self.rand()) / 6.0 * std::f32::consts::TAU;
                    let s = 40.0 + 90.0 * self.rand();
                    let scrap = Scrap {
                        x: x + a.cos() * r * 0.6,
                        y: y + a.sin() * r * 0.6,
                        vx: vx * 0.5 + a.cos() * s,
                        vy: vy * 0.5 + a.sin() * s,
                        turn: self.rand() * std::f32::consts::TAU,
                        spin: (self.rand() - 0.5) * 14.0,
                        len: r * (0.7 + 0.7 * self.rand()),
                        life: SCRAP_FOR * (0.6 + 0.4 * self.rand()),
                        colour: c,
                    };
                    self.scraps.push(scrap);
                }
                if who as usize == me {
                    self.shake = 0.5;
                }
            }
            Event::Pickup { who, kind } => {
                if let Some(p) = w.player(who as usize) {
                    let c = pickup_colour(kind);
                    self.burst(p.x, p.y, 26, 200.0, 0.5, Stuff::Spark(c));
                    self.flash(p.x, p.y, 110.0, 0.4, rgb(c).map(|v| v * 0.7));
                }
            }
            Event::Spawn { who } => {
                if let Some(p) = w.player(who as usize) {
                    self.rings.push(Ring { x: p.x, y: p.y, r: 34.0, t: 0.0 });
                    self.flash(p.x, p.y, 120.0, 0.5, rgb(player_colour(w, who as usize)).map(|v| v * 0.7));
                }
            }
            _ => {}
        }
    }

    fn scorch(&mut self, x: f32, y: f32, r: f32) {
        self.scorches.push(Scorch { x, y, r, age: 0.0 });
        if self.scorches.len() > 40 {
            self.scorches.remove(0);
        }
    }

    /// Advance effects, and add exhaust for thrusting ships.
    pub fn step(&mut self, dt: f32, w: &World) {
        let solid = |x: f32, y: f32| w.arena.solid_at(x, y);
        for p in self.parts.iter_mut() {
            let (x, y) = (p.x + p.vx * dt, p.y + p.vy * dt);
            // sparks skip off the walls
            if solid(x, p.y) {
                p.vx *= -0.5;
            } else {
                p.x = x;
            }
            if solid(p.x, y) {
                p.vy *= -0.5;
            } else {
                p.y = y;
            }
            p.vx *= 0.95;
            p.vy *= 0.95;
            p.life -= dt;
        }
        self.parts.retain(|p| p.life > 0.0);
        if self.parts.len() > MAX_PARTS {
            let extra = self.parts.len() - MAX_PARTS;
            self.parts.drain(..extra);
        }
        for s in self.scraps.iter_mut() {
            let (x, y) = (s.x + s.vx * dt, s.y + s.vy * dt);
            if solid(x, s.y) {
                s.vx = -s.vx * 0.6;
            } else {
                s.x = x;
            }
            if solid(s.x, y) {
                s.vy = -s.vy * 0.6;
            } else {
                s.y = y;
            }
            s.turn += s.spin * dt;
            s.life -= dt;
        }
        self.scraps.retain(|s| s.life > 0.0);
        for r in self.rings.iter_mut() {
            r.t += dt;
        }
        self.rings.retain(|r| r.t < RING_FOR);
        for f in self.flashes.iter_mut() {
            f.life -= dt;
        }
        self.flashes.retain(|f| f.life > 0.0);
        for s in self.scorches.iter_mut() {
            s.age += dt;
        }
        self.scorches.retain(|s| s.age < SCORCH_FOR);
        self.shake = (self.shake - dt).max(0.0);
        for (i, p) in w.s.players.iter().enumerate().take(8) {
            for k in self.wakes[i].iter_mut() {
                k.age += dt;
            }
            while self.wakes[i].front().is_some_and(|k| k.age > WAKE_FOR) {
                self.wakes[i].pop_front();
            }
            let Some(p) = p.as_ref().filter(|p| p.alive && p.shroud <= 0.0) else { continue };
            let (hx, hy) = p.heading();
            let r = p.radius();
            // a ship in trouble smokes, for all to see
            if p.energy < p.max_energy * 0.25 && self.rand() < 0.3 {
                let span = 0.5 + 0.7 * self.rand();
                let (a, b) = (self.rand() - 0.5, self.rand() - 0.5);
                let stuff = if self.rand() < 0.25 { Stuff::Fire } else { Stuff::Smoke };
                self.parts.push(Particle { x: p.x + a * r, y: p.y + b * r, vx: p.vx * 0.3 + a * 60.0, vy: p.vy * 0.3 + b * 60.0, life: span, span, stuff });
            }
            if !p.thrusting {
                continue;
            }
            let (tx, ty) = (p.x - hx * r * 1.1, p.y - hy * r * 1.1);
            let fresh = self.wakes[i].back().is_none_or(|k| k.age > dt * 2.5 || (k.x - tx).hypot(k.y - ty) > 40.0);
            self.wakes[i].push_back(Wake { x: tx, y: ty, age: 0.0, burn: p.burning, fresh });
            for _ in 0..if p.burning { 3 } else { 1 } {
                let spread = (self.rand() - 0.5) * 0.7;
                let s = 150.0 + 130.0 * self.rand();
                let (dx, dy) = (-hx + spread * -hy, -hy + spread * hx);
                let span = (0.14 + 0.12 * self.rand()) * if p.burning { 1.5 } else { 1.0 };
                self.parts.push(Particle { x: tx, y: ty, vx: p.vx * 0.5 + dx * s, vy: p.vy * 0.5 + dy * s, life: span, span, stuff: Stuff::Fire });
            }
        }
    }
}

/// Where the camera looks: the top-left dot of the view, in world dots.
pub fn camera(centre: (f32, f32), c: &Canvas) -> (i32, i32) {
    ((centre.0 / PX_PER_DOT).round() as i32 - c.w / 2, (centre.1 / PX_PER_DOT).round() as i32 - c.h / 2)
}

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

/// Two layers of stars behind everything, drifting slower than the arena.
fn stars(c: &mut Canvas, cam: (i32, i32)) {
    for (depth, density, colour) in [(3, 31u32, STAR), (2, 47u32, STAR_BRIGHT)] {
        let (ox, oy) = (cam.0 / depth, cam.1 / depth);
        let (cx0, cy0) = (ox.div_euclid(4), oy.div_euclid(4));
        for cy in cy0..=cy0 + c.h / 4 + 1 {
            for cx in cx0..=cx0 + c.w / 4 + 1 {
                let h = hash(cx * depth, cy * 7 + depth);
                if !h.is_multiple_of(density) {
                    continue;
                }
                let (dx, dy) = (cx * 4 + (h >> 8) as i32 % 4, cy * 4 + (h >> 12) as i32 % 4);
                c.dot(dx - ox, dy - oy, colour, prio::STAR);
            }
        }
    }
}

/// Smooth noise, 0 to 1, over a lattice `size` dots wide.
fn noise(x: i32, y: i32, size: i32, salt: i32) -> f32 {
    let (gx, gy) = (x.div_euclid(size), y.div_euclid(size));
    let (fx, fy) = (x.rem_euclid(size) as f32 / size as f32, y.rem_euclid(size) as f32 / size as f32);
    let at = |i: i32, j: i32| (hash(gx + i + salt * 977, gy + j) & 1023) as f32 / 1023.0;
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(fx), s(fy));
    (at(0, 0) * (1.0 - u) + at(1, 0) * u) * (1.0 - v) + (at(0, 1) * (1.0 - u) + at(1, 1) * u) * v
}

/// Plates are ten tiles square.
const PLATE: i32 = 40;

/// The floor and the walls as background colours, with the shadow the walls
/// throw down and to the right.
fn ground(c: &mut Canvas, w: &World, cam: (i32, i32), th: &Theme, fx: &Fx) {
    let a = &w.arena;
    let cols = c.cols as i32;
    let (mw, mh) = (a.w as i32 * 4, a.h as i32 * 4);
    let solid = |x: i32, y: i32| a.wall(x >> 2, y >> 2);
    let mut bg = Vec::with_capacity(c.bits.len());
    for cy in 0..c.h / 4 {
        for cx in 0..cols {
            let (x, y) = (cx * 2 + cam.0, cy * 4 + cam.1);
            // how much of the cell is wall, in eighths
            let cover = (0..4).map(|dy| solid(x, y + dy) as i32 + solid(x + 1, y + dy) as i32).sum::<i32>();
            let mut col = [0.0; 3];
            if cover < 8 {
                let shade = match th.marks {
                    Marks::Plates | Marks::Lanes => (hash(x.div_euclid(PLATE), y.div_euclid(PLATE)) % 3) as f32 * 0.16,
                    Marks::Grid => ((x.div_euclid(PLATE) + y.div_euclid(PLATE)).rem_euclid(2)) as f32 * 0.2,
                    _ => (noise(x, y, 56, 1) * 5.0).floor() * 0.12,
                };
                col = th.floor.map(|v| v * (0.85 + shade));
                if solid(x - 3, y - 2) || solid(x - 5, y - 3) {
                    col = col.map(|v| v * 0.45);
                }
            }
            if cover > 0 {
                // rock and plate: darker further in, black outside the map
                let out = (-x).max(-y).max(x - mw).max(y - mh).max(0) as f32;
                let deep = [(6, 0), (-6, 0), (0, 6), (0, -6)].iter().all(|&(dx, dy)| solid(x + dx, y + dy));
                let k = if deep { 0.62 } else { 1.0 } * (1.0 - out / 90.0).max(0.12) * (0.94 + 0.12 * noise(x, y, 14, 2));
                col = mix(col, th.wall.map(|v| v * k), cover as f32 / 8.0);
            }
            bg.push(col);
        }
    }
    // burnt floor, glowing at first
    for s in &fx.scorches {
        let (sx, sy, r) = (s.x / PX_PER_DOT - cam.0 as f32, s.y / PX_PER_DOT - cam.1 as f32, s.r / PX_PER_DOT);
        if sx < -r || sy < -r || sx > c.w as f32 + r || sy > c.h as f32 + r {
            continue;
        }
        let fade = ((SCORCH_FOR - s.age) / 5.0).min(1.0);
        for cy in ((sy - r) / 4.0).max(0.0) as i32..(((sy + r) / 4.0).ceil() as i32).min(c.h / 4) {
            for cx in ((sx - r) / 2.0).max(0.0) as i32..(((sx + r) / 2.0).ceil() as i32).min(cols) {
                let d = (cx as f32 * 2.0 + 1.0 - sx).hypot(cy as f32 * 4.0 + 2.0 - sy) / r;
                if d < 1.0 {
                    let col = &mut bg[(cy * cols + cx) as usize];
                    *col = col.map(|v| v * (1.0 - 0.42 * fade * (1.0 - d * d)));
                }
            }
        }
        if s.age < 3.0 {
            c.glow(sx, sy, r * 1.3, [150.0, 45.0, 15.0], 0.7 * (1.0 - s.age / 3.0));
        }
    }
    c.bg = Some(bg);
}

/// The marks on the floor.
fn floor_marks(c: &mut Canvas, w: &World, cam: (i32, i32), th: &Theme) {
    let a = &w.arena;
    let (mw, mh) = (a.w as i32 * 4, a.h as i32 * 4);
    let seams = dim(colour(th.glow), 0.55);
    for sy in 0..c.h {
        let y = sy + cam.1;
        for sx in 0..c.w {
            let x = sx + cam.0;
            let (px, py) = (x.rem_euclid(PLATE), y.rem_euclid(PLATE));
            let mark = match th.marks {
                Marks::Plates => {
                    let edge = px == 0 || py == 0;
                    // rivets in the corners, a dashed joint between plates
                    (edge && (px + py) % 4 == 0) || (matches!(px, 4 | 36) && matches!(py, 4 | 36))
                }
                Marks::Grid => (px == 0 && py % 8 == 0) || (py == 0 && px % 8 == 0) || (px.min(PLATE - px) + py.min(PLATE - py) <= 3 && (px == 0 || py == 0)),
                Marks::Lanes => {
                    // chevrons pointing at the middle, every other plate
                    let bx = if x < mw / 2 { x } else { mw - 1 - x };
                    let v = bx.rem_euclid(PLATE * 2) + (py - PLATE / 2).abs();
                    matches!(v, 40 | 41 | 48 | 49) && (px + py) % 2 == 0 && (6..34).contains(&py)
                }
                Marks::Rings => {
                    let (dx, dy) = ((x - mw / 2) as f32 + 0.5, (y - mh / 2) as f32 + 0.5);
                    let r = dx.hypot(dy);
                    (r % 32.0) < 1.0 && (x + y) % 3 == 0 || (r > 24.0 && (dx.abs() < 1.0 || dy.abs() < 1.0) && (x + y) % 6 == 0)
                }
                Marks::Cracks => {
                    let n = noise(x, y, 44, 3) + noise(x, y, 13, 4) * 0.22;
                    (n - 0.6).abs() < 0.008
                }
                Marks::Pebbles => noise(x, y, 26, 5) > 0.62 && hash(x, y).is_multiple_of(9),
            };
            if mark && !a.wall(x >> 2, y >> 2) {
                c.mark(sx, sy, th.mark);
            }
        }
    }
    // Foundry's seams: some joints run hot, and breathe
    if th.marks == Marks::Plates {
        let (gx0, gy0) = (cam.0.div_euclid(PLATE), cam.1.div_euclid(PLATE));
        for gy in gy0..=gy0 + c.h / PLATE + 1 {
            for gx in gx0..=gx0 + c.w / PLATE + 1 {
                let h = hash(gx + 71, gy + 13);
                if h % 5 > 1 {
                    continue;
                }
                let breath = 0.75 + 0.25 * (w.s.time * 1.1 + (h >> 8 & 7) as f32).sin();
                for k in 0..PLATE {
                    let (x, y) = if h.is_multiple_of(5) { (gx * PLATE + k, gy * PLATE) } else { (gx * PLATE, gy * PLATE + k) };
                    if a.wall(x >> 2, y >> 2) {
                        continue;
                    }
                    c.mark(x - cam.0, y - cam.1, seams);
                    if k % 8 == 4 {
                        c.glow((x - cam.0) as f32, (y - cam.1) as f32, 11.0, th.glow, 0.13 * breath);
                    }
                }
            }
        }
    }
    // a pad under every pickup spot: four corners, lit while one is there
    for s in &w.s.spots {
        let (x, y) = (s.tile.0 as i32 * 4 + 2 - cam.0, s.tile.1 as i32 * 4 + 2 - cam.1);
        let col = if s.ready.is_some() { dim(colour(th.glow), 0.8) } else { dim(colour(th.glow), 0.4) };
        for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            for (ox, oy) in [(6, 6), (5, 6), (4, 6), (6, 5), (6, 4)] {
                c.mark(x + dx * ox, y + dy * oy, col);
            }
        }
    }
}

/// The walls' edges, bright towards the light.
fn walls(c: &mut Canvas, w: &World, cam: (i32, i32), th: &Theme) {
    let a = &w.arena;
    let (lit, unlit) = (colour(th.lit), colour(th.unlit));
    let (tx0, ty0) = (cam.0.div_euclid(4) - 1, cam.1.div_euclid(4) - 1);
    let (tx1, ty1) = (tx0 + c.w / 4 + 2, ty0 + c.h / 4 + 2);
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            if tx < 0 || ty < 0 || tx >= a.w as i32 || ty >= a.h as i32 || !a.wall(tx, ty) {
                continue;
            }
            let open = |dx: i32, dy: i32| {
                let (nx, ny) = (tx + dx, ty + dy);
                nx >= 0 && ny >= 0 && nx < a.w as i32 && ny < a.h as i32 && !a.wall(nx, ny)
            };
            let (l, r, u, d) = (open(-1, 0), open(1, 0), open(0, -1), open(0, 1));
            for dy in 0..4 {
                for dx in 0..4 {
                    let (bright, dark) = ((dx == 0 && l) || (dy == 0 && u), (dx == 3 && r) || (dy == 3 && d));
                    if bright || dark {
                        c.dot(tx * 4 + dx - cam.0, ty * 4 + dy - cam.1, if bright { lit } else { unlit }, prio::WALL);
                    }
                }
            }
        }
    }
}

/// A ship at its position and heading: a filled hull, a dark cockpit and
/// a bright nose. `sparse` draws only a few dots (a shrouded ship seen by
/// others).
pub fn ship_shape(c: &mut Canvas, p: &Player, cam: (i32, i32), colour: Color, prio: u8, sparse: bool) {
    let (hx, hy) = p.heading();
    let (rx, ry) = (-hy, hx);
    // drawn a little larger than the collision hull, so the shape reads
    let r = p.radius() * 1.65 / PX_PER_DOT;
    let (px, py) = (p.x / PX_PER_DOT - cam.0 as f32, p.y / PX_PER_DOT - cam.1 as f32);
    let place = |lx: f32, ly: f32| (px + (rx * lx - hx * ly) * r, py + (ry * lx - hy * ly) * r);
    let shape = ships::outline(p.kind);
    let pts: Vec<(f32, f32)> = shape.iter().map(|&(lx, ly)| place(lx, ly)).collect();
    if sparse {
        for &(x, y) in &pts {
            c.dot(x.round() as i32, y.round() as i32, colour, prio);
        }
        return;
    }
    let reach = (r * 1.4).ceil() as i32;
    let (cx, cy) = (px.round() as i32, py.round() as i32);
    for y in cy - reach..=cy + reach {
        for x in cx - reach..=cx + reach {
            if inside(&pts, x as f32, y as f32) {
                c.dot(x, y, colour, prio);
            }
        }
    }
    for k in 0..pts.len() {
        c.line(pts[k], pts[(k + 1) % pts.len()], colour, prio);
    }
    let (qx, qy) = place(0.0, ships::cockpit(p.kind));
    c.clear(qx.round() as i32, qy.round() as i32);
    let (qx, qy) = place(0.0, ships::cockpit(p.kind) + 0.3);
    c.clear(qx.round() as i32, qy.round() as i32);
    for &(lx, ly) in shape.iter().filter(|(_, ly)| *ly < -0.95) {
        let (x, y) = place(lx, ly);
        c.dot(x.round() as i32, y.round() as i32, self::colour(mix(rgb(colour), [255.0; 3], 0.65)), prio);
    }
}

/// Even-odd test of a point against a closed polygon.
fn inside(pts: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut hit = false;
    for k in 0..pts.len() {
        let ((x0, y0), (x1, y1)) = (pts[k], pts[(k + 1) % pts.len()]);
        if (y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0) {
            hit = !hit;
        }
    }
    hit
}

pub fn dim(c: Color, f: f32) -> Color {
    match c {
        Color::Rgb(r, g, b) => Color::Rgb((r as f32 * f) as u8, (g as f32 * f) as u8, (b as f32 * f) as u8),
        other => other,
    }
}

/// The arena around `centre` (world px), seen by player `me`.
pub fn draw_world(buf: &mut Buffer, area: Rect, w: &World, me: usize, centre: (f32, f32), fx: &Fx) -> (i32, i32) {
    let mut c = Canvas::new(area.width, area.height);
    let mut cam = camera(centre, &c);
    if fx.shake > 0.0 {
        let t = w.s.time * 40.0;
        cam.0 += (t.sin() * 2.0 * fx.shake / 0.5).round() as i32;
        cam.1 += ((t * 1.3).cos() * 2.0 * fx.shake / 0.5).round() as i32;
    }
    let time = w.s.time;
    let th = theme(&w.arena.theme);
    if matches!(th.marks, Marks::Grid | Marks::Rings) {
        stars(&mut c, cam);
    }
    ground(&mut c, w, cam, th, fx);
    walls(&mut c, w, cam, th);
    floor_marks(&mut c, w, cam, th);
    let to = |x: f32, y: f32| (x / PX_PER_DOT - cam.0 as f32, y / PX_PER_DOT - cam.1 as f32);

    // pickups: a turning ring round a core, and its light on the floor
    for s in &w.s.spots {
        let Some(kind) = s.ready else { continue };
        let (x, y) = crate::arena::Arena::centre((s.tile.0 as usize, s.tile.1 as usize));
        let (sx, sy) = to(x, y);
        let col = pickup_colour(kind);
        let beat = (time * 4.0 + s.tile.0 as f32).sin();
        c.glow(sx, sy, 15.0, rgb(col), 0.3 + 0.08 * beat);
        for k in 0..9 {
            let a = k as f32 / 9.0 * std::f32::consts::TAU + time * 2.0;
            let r = 3.0 + 0.4 * beat;
            if k % 3 != 2 {
                c.dot((sx + a.cos() * r).round() as i32, (sy + a.sin() * r).round() as i32, col, prio::PICKUP);
            }
        }
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            c.dot(sx as i32 + dx, sy as i32 + dy, col, prio::PICKUP);
        }
    }
    // wakes: where the engines burned, fading in the ship's colour
    for (i, wake) in fx.wakes.iter().enumerate() {
        let col = rgb(player_colour(w, i));
        for k in 1..wake.len() {
            let (p, q) = (&wake[k - 1], &wake[k]);
            if q.fresh {
                continue;
            }
            let k = 1.0 - q.age / WAKE_FOR;
            let hot = if q.burn { mix([255.0, 120.0, 40.0], [255.0, 230.0, 170.0], k) } else { mix(col, [255.0, 220.0, 160.0], k * k * 0.6) };
            let col = colour(hot.map(|v| v * (0.15 + 0.7 * k * k)));
            let ((x0, y0), (x1, y1)) = (to(p.x, p.y), to(q.x, q.y));
            c.line((x0, y0), (x1, y1), col, prio::MARK);
            if q.burn {
                c.line((x0 + 1.0, y0), (x1 + 1.0, y1), col, prio::MARK);
            }
        }
    }
    // mines: a spiked ball, blinking once armed
    for m in &w.s.mines {
        let (sx, sy) = to(m.x, m.y);
        let col = player_colour(w, m.owner as usize);
        let on = m.age < 0.7 || (time * 3.0).fract() < 0.7;
        if on && m.age >= 0.7 {
            c.glow(sx, sy, 9.0, rgb(col), 0.3);
        }
        let col = if on { col } else { dim(col, 0.45) };
        let (sx, sy) = (sx.round() as i32, sy.round() as i32);
        for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (2, 0), (-2, 0), (0, 2), (0, -2), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
            c.dot(sx + dx, sy + dy, col, prio::MINE);
        }
    }
    // shots with a trail and a little light
    for s in &w.s.shots {
        let col = player_colour(w, s.owner as usize);
        let (sx, sy) = to(s.x, s.y);
        let back = |k: f32| to(s.x - s.vx * k, s.y - s.vy * k);
        match s.kind {
            ShotKind::Gun => {
                c.glow(sx, sy, 6.0, rgb(col), 0.22);
                c.line(back(0.034), back(0.014), dim(col, 0.45), prio::SHOT);
                c.line(back(0.014), (sx, sy), col, prio::SHOT);
                c.dot(sx.round() as i32, sy.round() as i32, Color::Rgb(255, 255, 230), prio::SHOT + 1);
            }
            ShotKind::Bomb => {
                c.glow(sx, sy, 15.0, rgb(col), 0.4 + 0.1 * (time * 30.0).sin());
                c.line(back(0.05), (sx, sy), dim(col, 0.6), prio::SHOT);
                let (bx, by) = (sx.round() as i32, sy.round() as i32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (-1, 1), (2, 0), (2, 1), (0, -1), (1, -1), (0, 2), (1, 2)] {
                    c.dot(bx + dx, by + dy, mix_colour(col, (time * 14.0).fract() < 0.5), prio::SHOT + 1);
                }
            }
        }
    }
    // effects
    for f in &fx.flashes {
        let (sx, sy) = to(f.x, f.y);
        let k = f.life / f.span;
        c.glow(sx, sy, f.r / PX_PER_DOT, f.c, k * k);
    }
    for s in &fx.scraps {
        let (sx, sy) = to(s.x, s.y);
        let (dx, dy) = (s.turn.cos() * s.len / 2.0 / PX_PER_DOT, s.turn.sin() * s.len / 2.0 / PX_PER_DOT);
        c.line((sx - dx, sy - dy), (sx + dx, sy + dy), dim(s.colour, 0.25 + 0.55 * (s.life / SCRAP_FOR).min(1.0)), prio::FX);
    }
    for p in &fx.parts {
        let (sx, sy) = to(p.x, p.y);
        c.dot(sx.round() as i32, sy.round() as i32, p.colour(), prio::FX);
    }
    for r in &fx.rings {
        let (sx, sy) = to(r.x, r.y);
        let k = r.t / RING_FOR;
        let rad = (r.r / PX_PER_DOT) * (0.25 + 0.85 * (1.0 - (1.0 - k) * (1.0 - k)));
        let n = (rad * 6.3).max(8.0) as i32;
        let col = colour(mix([255.0, 250.0, 215.0], [190.0, 80.0, 40.0], k));
        for j in 0..n {
            // it breaks up as it goes
            if k > 0.5 && (j * 7 + 3) % 10 < ((k - 0.5) * 16.0) as i32 {
                continue;
            }
            let a = j as f32 / n as f32 * std::f32::consts::TAU;
            c.dot((sx + a.cos() * rad).round() as i32, (sy + a.sin() * rad).round() as i32, col, prio::BLAST);
        }
    }
    // ships: others first, ours on top
    for (i, p) in w.s.players.iter().enumerate() {
        let Some(p) = p else { continue };
        if !p.alive {
            continue;
        }
        let mine = i == me;
        // spawn guard: blink
        if p.guard > 0.0 && (time * 8.0).fract() < 0.35 {
            continue;
        }
        let col = player_colour(w, i);
        if p.shroud > 0.0 && !mine {
            if let Some(m) = w.player(me).filter(|m| m.alive)
                && (m.x - p.x).hypot(m.y - p.y) > 220.0 {
                    continue;
                }
            ship_shape(&mut c, p, cam, dim(col, 0.5), prio::SHIP, true);
            continue;
        }
        let col = if mine && p.shroud > 0.0 { dim(col, 0.55) } else { col };
        // a hit flashes the ship white for a moment
        let col = if p.flash > 0.0 { Color::Rgb(255, 255, 255) } else { col };
        let (sx, sy) = to(p.x, p.y);
        c.glow(sx, sy, if mine { 17.0 } else { 14.0 }, rgb(col), if p.flash > 0.0 { 0.35 } else { 0.16 });
        if p.thrusting && p.shroud <= 0.0 {
            let ((hx, hy), r) = (p.heading(), p.radius() / PX_PER_DOT * 1.8);
            let (reach, k) = if p.burning { (20.0, 0.55) } else { (12.0, 0.3) };
            c.glow(sx - hx * r, sy - hy * r, reach, [255.0, 150.0, 60.0], k);
        }
        ship_shape(&mut c, p, cam, col, if mine { prio::ME } else { prio::SHIP }, false);
    }
    c.blit(buf, area);
    cam
}

fn mix_colour(c: Color, white: bool) -> Color {
    if white { colour(mix(rgb(c), [255.0; 3], 0.6)) } else { c }
}

/// Arrows on the edge of the view towards ships just outside it.
pub fn draw_pointers(buf: &mut Buffer, area: Rect, w: &World, me: usize, cam: (i32, i32)) {
    let (vw, vh) = (area.width as f32 * 2.0, area.height as f32 * 4.0);
    for (i, p) in w.s.players.iter().enumerate() {
        let Some(p) = p.as_ref().filter(|p| i != me && p.alive && p.shroud <= 0.0) else { continue };
        let (x, y) = (p.x / PX_PER_DOT - cam.0 as f32, p.y / PX_PER_DOT - cam.1 as f32);
        if (0.0..vw).contains(&x) && (0.0..vh).contains(&y) {
            continue;
        }
        // where the line from the middle leaves the view
        let (dx, dy) = (x - vw / 2.0, y - vh / 2.0);
        let far = dx.hypot(dy) * PX_PER_DOT;
        if far > 1100.0 {
            continue;
        }
        let k = (vw / 2.0 / dx.abs().max(0.1)).min(vh / 2.0 / dy.abs().max(0.1));
        let (ex, ey) = (vw / 2.0 + dx * k, vh / 2.0 + dy * k);
        let (col, row) = (((ex / 2.0) as i32).clamp(0, area.width as i32 - 1), ((ey / 4.0) as i32).clamp(0, area.height as i32 - 1));
        let ch = if dx.abs() * vh > dy.abs() * vw { if dx > 0.0 { '▶' } else { '◀' } } else if dy > 0.0 { '▼' } else { '▲' };
        if let Some(cell) = buf.cell_mut((area.x + col as u16, area.y + row as u16)) {
            cell.set_char(ch).set_fg(dim(player_colour(w, i), (1.15 - far / 1500.0).clamp(0.4, 1.0)));
        }
    }
}

/// Names under the other ships, in plain text cells.
pub fn draw_names(buf: &mut Buffer, area: Rect, w: &World, me: usize, cam: (i32, i32)) {
    for (i, p) in w.s.players.iter().enumerate() {
        let Some(p) = p else { continue };
        if i == me || !p.alive || p.shroud > 0.0 {
            continue;
        }
        let col = ((p.x / PX_PER_DOT) as i32 - cam.0) / 2;
        let row = ((p.y / PX_PER_DOT) as i32 - cam.1) / 4 + 2;
        let name: String = p.name.chars().take(10).collect();
        let x0 = col - name.chars().count() as i32 / 2;
        if row < 0 || row >= area.height as i32 {
            continue;
        }
        for (k, ch) in name.chars().enumerate() {
            let x = x0 + k as i32;
            if x < 0 || x >= area.width as i32 {
                continue;
            }
            // the label wins over stars and walls behind it
            if let Some(cell) = buf.cell_mut((area.x + x as u16, area.y + row as u16)) {
                cell.set_char(ch).set_fg(dim(player_colour(w, i), 0.7));
            }
        }
    }
}

/// The whole arena, shrunk into `area`, with ships as dots.
pub fn draw_radar(buf: &mut Buffer, area: Rect, w: &World, me: usize, blink: bool) {
    let mut c = Canvas::new(area.width, area.height);
    let a = &w.arena;
    let wall = dim(colour(theme(&a.theme).unlit), 0.75);
    let sx = a.w as f32 / c.w as f32;
    let sy = a.h as f32 / c.h as f32;
    for y in 0..c.h {
        for x in 0..c.w {
            // a radar dot is wall when a fair share of its tiles are
            let (tx0, ty0) = ((x as f32 * sx) as i32, (y as f32 * sy) as i32);
            let (tx1, ty1) = (((x + 1) as f32 * sx).ceil() as i32, ((y + 1) as f32 * sy).ceil() as i32);
            let mut walls = 0;
            let mut all = 0;
            for ty in ty0..ty1.max(ty0 + 1) {
                for tx in tx0..tx1.max(tx0 + 1) {
                    all += 1;
                    walls += a.wall(tx, ty) as i32;
                }
            }
            if walls * 4 > all {
                c.dot(x, y, wall, 1);
            }
        }
    }
    let px = |x: f32, y: f32| ((x / TILE / sx) as i32, (y / TILE / sy) as i32);
    for s in &w.s.spots {
        if let Some(k) = s.ready {
            let (x, y) = crate::arena::Arena::centre((s.tile.0 as usize, s.tile.1 as usize));
            let (dx, dy) = px(x, y);
            c.dot(dx, dy, dim(pickup_colour(k), 0.8), 3);
        }
    }
    for (i, p) in w.s.players.iter().enumerate() {
        let Some(p) = p else { continue };
        if !p.alive || (p.shroud > 0.0 && i != me) {
            continue;
        }
        let (dx, dy) = px(p.x, p.y);
        if i == me {
            if blink {
                for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    c.dot(dx + ox, dy + oy, Color::Rgb(255, 255, 255), 9);
                }
            }
        } else {
            c.dot(dx, dy, player_colour(w, i), 8);
            c.dot(dx + 1, dy, player_colour(w, i), 8);
        }
    }
    c.blit(buf, area);
}
