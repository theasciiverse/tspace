//! Computer pilots. Each bot looks at the world as a player would (its
//! screen and the radar), then produces the same `Controls` a person's
//! keyboard does.
//!
//! - In a fight: face the target's predicted position (lead for the shot's
//!   speed and both ships' motion) and fire a burst, only at what would be
//!   on the screen of a person flying there. When the burst has eaten its
//!   energy: slide sideways round the target, in the open and off the
//!   walls, or over a pickup, until there is enough for the next one.
//! - Nearly out of energy (medium and hard): break off, to a pickup or to
//!   a spot the foes can't see, now and then dropping a mine behind, and
//!   come back once recovered.
//! - Otherwise: the last place a foe was seen, a pickup on the way, or the
//!   nearest foe on the radar, following a breadth-first path field.
//! - In a team: go for the foe a teammate is already busy with, and don't
//!   stray alone.
//! - Long trips with a full tank: afterburner.
//! - A foe's shot about to hit, or a foe's mine ahead: slip forward or back
//!   along the heading, off its line (hard always, medium on half its
//!   looks, easy never).
//! - Always: brake before flying into a wall.
//!
//! Difficulty changes reaction time, aim error, energy kept back and which
//! of the tricks above a bot knows, never ship stats.

use crate::arena::{Arena, TILE};
use crate::ships::{self, Kind};
use crate::world::{Controls, Player, World};
use std::collections::VecDeque;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Level {
    Easy,
    #[default]
    Medium,
    Hard,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Easy, Level::Medium, Level::Hard];

    pub fn name(self) -> &'static str {
        match self {
            Level::Easy => "easy",
            Level::Medium => "medium",
            Level::Hard => "hard",
        }
    }

    /// (seconds between looks, aim error in turns, energy kept in reserve)
    fn skill(self) -> (f32, f32, f32) {
        match self {
            Level::Easy => (0.55, 0.035, 0.55),
            Level::Medium => (0.25, 0.014, 0.4),
            Level::Hard => (0.08, 0.004, 0.3),
        }
    }
}

pub const NAMES: [&str; 12] = ["Vega", "Orrin", "Tamsin", "Kestrel", "Juno", "Brask", "Ilse", "Moth", "Quill", "Rook", "Sable", "Wren"];

pub struct Brain {
    pub level: Level,
    rng: u32,
    look: f32,
    target: Option<usize>,
    aim_err: f32,
    goal: Option<(usize, usize)>,
    field: Vec<u16>,
    field_age: f32,
    last_seen: Option<(f32, f32)>,
    was_alive: bool,
    /// Dodging shots this look (hard: always, medium: some looks).
    dodges: bool,
    /// The burst is spent: sliding until the tank is good for another.
    sliding: bool,
    slide_for: f32,
    /// Broken off, out of sight until recovered.
    resting: bool,
    /// Which way round a target we slide: 1 or -1.
    side: f32,
}

impl Brain {
    pub fn new(level: Level, seed: u32) -> Brain {
        Brain {
            level,
            rng: seed | 1,
            look: 0.0,
            target: None,
            aim_err: 0.0,
            goal: None,
            field: Vec::new(),
            field_age: 99.0,
            last_seen: None,
            was_alive: false,
            dodges: false,
            sliding: false,
            slide_for: 0.0,
            resting: false,
            side: 1.0,
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    /// A ship for a new bot or a respawn.
    pub fn pick_ship(&mut self) -> Kind {
        ships::ALL[((self.rand() * 4.0) as usize).min(3)]
    }

    pub fn think(&mut self, w: &World, me: usize, dt: f32) -> Controls {
        let Some(p) = w.player(me) else { return Controls::default() };
        if !p.alive {
            let mut c = Controls::default();
            if self.was_alive && self.rand() < 0.25 {
                c.ship = Some(self.pick_ship());
            }
            self.was_alive = false;
            self.target = None;
            self.goal = None;
            return c;
        }
        if !self.was_alive {
            (self.sliding, self.resting, self.last_seen) = (false, false, None);
        }
        self.was_alive = true;
        let (react, err, reserve) = self.level.skill();
        self.look -= dt;
        self.field_age += dt;
        if self.look <= 0.0 {
            self.look = react * (0.7 + 0.6 * self.rand());
            self.target = pick_target(w, me, p, self.target);
            self.aim_err = (self.rand() * 2.0 - 1.0) * err;
            self.dodges = match self.level {
                Level::Easy => false,
                Level::Medium => self.rand() < 0.5,
                Level::Hard => true,
            };
            if self.rand() < 0.06 {
                self.side = -self.side;
            }
        }
        if let Some(t) = self.target.and_then(|t| w.player(t)).filter(|t| t.alive) {
            self.last_seen = Some((t.x + t.vx * 0.5, t.y + t.vy * 0.5));
        } else {
            self.target = None;
        }

        let st = p.kind.stats();
        let tank = p.energy / p.max_energy;
        let clever = self.level != Level::Easy;
        // the burst: down to the reserve, then slide until well over it
        self.sliding = if self.sliding { tank < reserve + 0.3 } else { tank < reserve };
        // a sitting duck now and then remembers to move
        if clever && self.target.is_some() && p.speed() < 70.0 && self.rand() < dt * 1.5 {
            self.sliding = true;
            self.slide_for = 0.5;
        }
        self.slide_for -= dt;
        self.sliding |= self.slide_for > 0.0;
        // out of it altogether: hide until recovered
        let was_resting = self.resting;
        self.resting = clever && if self.resting { tank < 0.7 } else { tank < 0.2 && self.target.is_some() };
        if self.resting != was_resting {
            self.goal = None;
        }

        let mut c = Controls::default();
        let mut aim: Option<f32> = None;
        // turn to `v` (a wanted change of velocity) and push
        let push = |c: &mut Controls, aim: &mut Option<f32>, v: (f32, f32), lined: f32| {
            if v.0.hypot(v.1) > 25.0 {
                let want = turns(v.0, v.1);
                *aim = Some(want);
                c.thrust = wrap(want - p.orient).abs() < lined;
            }
        };
        if self.resting {
            if self.goal.is_none() || self.field_age > 1.2 {
                self.choose_shelter(w, me, p);
            }
            let at_rest = self.at_goal(p);
            let dir = if at_rest { None } else { self.waypoint(w, p) };
            match dir {
                Some(d) => {
                    let cruise = st.top_speed;
                    push(&mut c, &mut aim, (d.0 * cruise - p.vx, d.1 * cruise - p.vy), 0.1);
                }
                None if p.speed() > 50.0 => push(&mut c, &mut aim, (-p.vx, -p.vy), 0.1),
                // in cover: watch the way we came
                None => aim = self.last_seen.map(|(x, y)| turns(x - p.x, y - p.y)),
            }
            if let Some(t) = self.target.and_then(|t| w.player(t)) {
                let d = (t.x - p.x).hypot(t.y - p.y);
                c.mine = d < 190.0 && p.energy > st.mine_cost * 1.05 && self.rand() < 0.03;
            }
        } else if let Some(t) = self.target.and_then(|t| w.player(t)) {
            let (dx, dy) = (t.x - p.x, t.y - p.y);
            let dist = dx.hypot(dy).max(1.0);
            let (nx, ny) = (dx / dist, dy / dist);
            // keep a preferred distance
            let keep = match p.kind {
                Kind::Dart => 170.0,
                Kind::Lance => 230.0,
                Kind::Anvil => 260.0,
                Kind::Weaver => 200.0,
            };
            if self.sliding && clever {
                // round the target sideways, in or out to our distance, off
                // the walls, or by way of a pickup close at hand
                let near = nearest_pickup(w, p, 320.0).filter(|&(x, y)| w.arena.clear_line((p.x, p.y), (x, y)));
                let v = match near {
                    Some((x, y)) => {
                        let d = (x - p.x).hypot(y - p.y).max(1.0);
                        ((x - p.x) / d, (y - p.y) / d)
                    }
                    None => {
                        let radial = ((dist - keep) / 120.0).clamp(-1.0, 1.0);
                        let (wx, wy) = off_walls(&w.arena, p.x, p.y);
                        let v = (-ny * self.side + nx * radial + wx * 1.2, nx * self.side + ny * radial + wy * 1.2);
                        let l = v.0.hypot(v.1).max(0.1);
                        (v.0 / l, v.1 / l)
                    }
                };
                let cruise = st.top_speed * 0.8;
                push(&mut c, &mut aim, (v.0 * cruise - p.vx, v.1 * cruise - p.vy), 0.1);
                if aim.is_none() {
                    aim = Some(turns(dx, dy));
                }
                // an open wall ahead: the other way round
                if !w.arena.clear_line((p.x, p.y), (p.x + v.0 * 110.0, p.y + v.1 * 110.0)) && self.rand() < 0.1 {
                    self.side = -self.side;
                }
            } else {
                let (lx, ly) = lead((dx, dy), (t.vx - p.vx, t.vy - p.vy), st.gun.speed);
                let want = turns(lx, ly) + self.aim_err;
                let diff = wrap(want - p.orient);
                aim = Some(want);
                // close enough to be on a person's screen
                let reach = (st.gun.speed * st.gun.life * 0.85).min(SIGHT);
                c.fire = diff.abs() < 0.02 && dist < reach && !self.sliding && t.guard <= 0.0;
                c.bomb = diff.abs() < 0.03 && dist < 340.0 && p.energy > p.max_energy * 0.75 && p.bomb_cd <= 0.0 && t.guard <= 0.0;
                c.mine = dist < 110.0 && p.energy > p.max_energy * 0.6 && self.rand() < if p.kind == Kind::Weaver { 0.05 } else { 0.01 };
                let closing = p.vx * nx + p.vy * ny;
                if diff.abs() < 0.15 {
                    c.thrust = dist > keep + 50.0 && closing < 240.0;
                    c.reverse = dist < keep - 50.0 && closing > -160.0;
                }
                // far off: burn in
                c.burn = c.thrust && dist > SIGHT && tank > 0.85;
            }
            self.goal = None;
        } else {
            // travel
            if self.goal.is_none() || self.field_age > 2.0 || self.at_goal(p) {
                self.choose_goal(w, me, p);
            }
            if let Some(dir) = self.waypoint(w, p) {
                let cruise = st.top_speed * 0.85;
                push(&mut c, &mut aim, (dir.0 * cruise - p.vx, dir.1 * cruise - p.vy), 0.07);
                // a long way to go and energy to spare: burn
                let far = self.goal.is_some_and(|g| {
                    let (gx, gy) = Arena::centre(g);
                    (gx - p.x).hypot(gy - p.y) > 600.0
                });
                c.burn = c.thrust && far && tank > 0.8;
            }
        }
        // a shot about to hit us: slip forward or back, off its line
        if self.dodges && let Some(push) = dodge(w, me, p) {
            c.thrust = push > 0.0;
            c.reverse = push < 0.0;
        }
        // about to hit a wall: brake, unless the bounce is gentle
        let (px, py) = (p.x + p.vx * 0.4, p.y + p.vy * 0.4);
        if p.speed() > 140.0 && !w.arena.clear_line((p.x, p.y), (px, py)) {
            let want = turns(-p.vx, -p.vy);
            let lined = c.fire;
            aim = Some(want);
            c.thrust = wrap(want - p.orient).abs() < 0.1;
            c.reverse = false;
            c.fire = lined;
        }
        if let Some(want) = aim {
            let diff = wrap(want - p.orient);
            let step = st.rotation * dt;
            c.left = diff < -step * 0.5;
            c.right = diff > step * 0.5;
        }
        c
    }

    fn at_goal(&self, p: &Player) -> bool {
        self.goal.is_some_and(|g| {
            let (gx, gy) = Arena::centre(g);
            (gx - p.x).hypot(gy - p.y) < 40.0
        })
    }

    fn go(&mut self, a: &Arena, goal: (usize, usize)) {
        self.goal = Some(goal);
        self.field = path_field(a, goal);
        self.field_age = 0.0;
    }

    /// Where to when nobody is in sight.
    fn choose_goal(&mut self, w: &World, me: usize, p: &Player) {
        let a = &w.arena;
        if let Some((x, y)) = self.last_seen.take() {
            let t = ((x / TILE) as usize, (y / TILE) as usize);
            if !a.wall(t.0 as i32, t.1 as i32) {
                return self.go(a, t);
            }
        }
        // the hunt: foes as the radar shows them, those near a teammate first
        let far = |x: f32, y: f32| (x - p.x).hypot(y - p.y);
        let mates: Vec<&Player> = w.s.players.iter().enumerate().filter(|&(j, _)| j != me && w.s.teams && !w.foes(me, j)).filter_map(|(_, q)| q.as_ref()).filter(|q| q.alive).collect();
        let foe = (0..w.s.players.len())
            .filter(|&j| w.foes(me, j))
            .filter_map(|j| w.player(j))
            .filter(|q| q.alive && q.shroud <= 0.0)
            .map(|q| (far(q.x, q.y) + mates.iter().map(|m| (m.x - q.x).hypot(m.y - q.y)).fold(f32::MAX, f32::min).min(1500.0) * 0.6, q))
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, q)| q);
        let foe_far = foe.map_or(f32::MAX, |q| far(q.x, q.y));
        // easy bots wander half the time; the others always have a plan
        let wander = self.rand() < match self.level { Level::Easy => 0.5, Level::Medium => 0.15, Level::Hard => 0.0 };
        let want = if wander { 0.0 } else { foe_far * 0.5 };
        let goal = if let Some((x, y)) = nearest_pickup(w, p, want.max(300.0)) { Some((x, y)) } else { foe.filter(|_| !wander).map(|q| (q.x, q.y)) };
        if let Some((x, y)) = goal {
            return self.go(a, (((x / TILE) as usize).min(a.w - 1), ((y / TILE) as usize).min(a.h - 1)));
        }
        loop {
            let t = ((self.rand() * a.w as f32) as usize, (self.rand() * a.h as f32) as usize);
            if t.0 < a.w && t.1 < a.h && !a.wall(t.0 as i32, t.1 as i32) && open_around(a, t) {
                return self.go(a, t);
            }
        }
    }

    /// A pickup no foe is nearer to, or a spot the foes can't see.
    fn choose_shelter(&mut self, w: &World, me: usize, p: &Player) {
        let a = &w.arena;
        let mut foes: Vec<(f32, f32)> = (0..w.s.players.len()).filter(|&j| w.foes(me, j)).filter_map(|j| w.player(j)).filter(|q| q.alive && q.shroud <= 0.0).map(|q| (q.x, q.y)).collect();
        foes.sort_by(|x, y| (x.0 - p.x).hypot(x.1 - p.y).total_cmp(&(y.0 - p.x).hypot(y.1 - p.y)));
        foes.truncate(3);
        if let Some((x, y)) = nearest_pickup(w, p, 450.0)
            && foes.iter().all(|f| (f.0 - x).hypot(f.1 - y) > (p.x - x).hypot(p.y - y))
        {
            return self.go(a, ((x / TILE) as usize, (y / TILE) as usize));
        }
        let mut best: Option<(f32, (usize, usize))> = None;
        for _ in 0..70 {
            let (ang, r) = (self.rand() * TAU, 60.0 + 420.0 * self.rand());
            let (x, y) = (p.x + ang.sin() * r, p.y - ang.cos() * r);
            let t = ((x / TILE).floor() as i32, (y / TILE).floor() as i32);
            if a.wall(t.0, t.1) || !open_around(a, (t.0 as usize, t.1 as usize)) {
                continue;
            }
            let seen = foes.iter().filter(|&&f| a.clear_line(f, (x, y))).count() as f32;
            let close = foes.iter().map(|f| (f.0 - x).hypot(f.1 - y)).fold(900.0, f32::min);
            let score = seen * 600.0 + r * 1.2 - close * 0.8;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, (t.0 as usize, t.1 as usize)));
            }
        }
        match best {
            Some((_, t)) => self.go(a, t),
            None => self.go(a, ((p.x / TILE) as usize, (p.y / TILE) as usize)),
        }
    }

    /// Direction to the farthest point down the path field still in view.
    fn waypoint(&self, w: &World, p: &Player) -> Option<(f32, f32)> {
        let a = &w.arena;
        if self.field.len() != a.w * a.h {
            return None;
        }
        let mut t = ((p.x / TILE) as usize, (p.y / TILE) as usize);
        let mut best = None;
        for _ in 0..10 {
            let here = self.field[t.1 * a.w + t.0];
            if here == 0 || here == u16::MAX {
                break;
            }
            let next = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)]
                .iter()
                .map(|&(dx, dy)| (t.0 as i32 + dx, t.1 as i32 + dy))
                .filter(|&(x, y)| !a.wall(x, y))
                .min_by_key(|&(x, y)| self.field[y as usize * a.w + x as usize])?;
            t = (next.0 as usize, next.1 as usize);
            let c = Arena::centre(t);
            if wide_clear(a, (p.x, p.y), c, p.radius()) {
                best = Some(c);
            } else {
                break;
            }
        }
        let (bx, by) = best.unwrap_or_else(|| Arena::centre(t));
        let (dx, dy) = (bx - p.x, by - p.y);
        let d = dx.hypot(dy);
        (d > 1.0).then(|| (dx / d, dy / d))
    }
}

/// The most urgent foe's shot that will pass within reach in the next
/// half second, and which way along our heading gets us clear: +1 forward,
/// -1 back. None when nothing is coming, or when the shot comes along our
/// own line (moving along it would not help).
fn dodge(w: &World, me: usize, p: &Player) -> Option<f32> {
    let (hx, hy) = p.heading();
    let mut best: Option<(f32, f32)> = None;
    for s in &w.s.shots {
        if !w.foes(s.owner as usize, me) {
            continue;
        }
        // relative motion of the shot
        let (rx, ry) = (s.x - p.x, s.y - p.y);
        let (vx, vy) = (s.vx - p.vx, s.vy - p.vy);
        let v2 = vx * vx + vy * vy;
        if v2 < 1.0 {
            continue;
        }
        let t = -(rx * vx + ry * vy) / v2;
        if !(0.0..0.5).contains(&t) {
            continue;
        }
        let (cx, cy) = (rx + vx * t, ry + vy * t);
        if cx.hypot(cy) > p.radius() + 10.0 {
            continue;
        }
        // away from the shot's path: the closest point, or sideways if dead on
        let v = v2.sqrt();
        let (mut ax, mut ay) = (-cx, -cy);
        if ax.hypot(ay) < 1.0 {
            (ax, ay) = (-vy / v, vx / v);
        }
        let along = ax * hx + ay * hy;
        let side = (hx * vy - hy * vx).abs() / v;
        if side < 0.3 {
            continue;
        }
        if best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, along.signum()));
        }
    }
    if best.is_none() && p.speed() > 60.0 {
        // a foe's mine on our way
        for m in w.s.mines.iter().filter(|m| w.foes(m.owner as usize, me)) {
            let (rx, ry) = (m.x - p.x, m.y - p.y);
            let t = (rx * p.vx + ry * p.vy) / (p.speed() * p.speed());
            if (0.0..0.7).contains(&t) && (rx - p.vx * t).hypot(ry - p.vy * t) < 40.0 + p.radius() {
                return Some(if p.vx * hx + p.vy * hy > 0.0 { -1.0 } else { 1.0 });
            }
        }
    }
    best.map(|b| b.1)
}

/// The nearest pickup that is there to take, within `reach` px.
fn nearest_pickup(w: &World, p: &Player, reach: f32) -> Option<(f32, f32)> {
    let far = |c: (f32, f32)| (c.0 - p.x).hypot(c.1 - p.y);
    w.s.spots.iter().filter(|s| s.ready.is_some()).map(|s| Arena::centre((s.tile.0 as usize, s.tile.1 as usize))).filter(|&c| far(c) < reach).min_by(|&a, &b| far(a).total_cmp(&far(b)))
}

/// A push away from walls within five tiles, up to about 1 long.
fn off_walls(a: &Arena, x: f32, y: f32) -> (f32, f32) {
    let mut v = (0.0, 0.0);
    for k in 0..8 {
        let ang = k as f32 / 8.0 * TAU;
        let (dx, dy) = (ang.sin(), -ang.cos());
        if let Some(d) = (1..=5).find(|&d| a.solid_at(x + dx * TILE * d as f32, y + dy * TILE * d as f32)) {
            let f = (6 - d) as f32 / 10.0;
            v = (v.0 - dx * f, v.1 - dy * f);
        }
    }
    v
}

/// How far a bot fires: about the edge of a 100x30 screen.
const SIGHT: f32 = 420.0;

/// The foe to fight: in view, near, preferably the one we are on already
/// or one a teammate is fighting, and not one still under spawn guard.
fn pick_target(w: &World, me: usize, p: &Player, now: Option<usize>) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (j, t) in w.s.players.iter().enumerate() {
        let Some(t) = t else { continue };
        if !w.foes(me, j) || !t.alive {
            continue;
        }
        let d = (t.x - p.x).hypot(t.y - p.y);
        let seen = if t.shroud > 0.0 { 150.0 } else { 720.0 };
        if d >= seen {
            continue;
        }
        let mut score = d;
        if now == Some(j) {
            score -= 120.0;
        }
        if t.guard > 0.0 {
            score += 250.0;
        }
        if w.s.teams && w.s.players.iter().enumerate().any(|(k, q)| k != me && !w.foes(me, k) && q.as_ref().is_some_and(|q| q.alive && (q.x - t.x).hypot(q.y - t.y) < 420.0)) {
            score -= 200.0;
        }
        if best.is_none_or(|b| score < b.0) && w.arena.clear_line((p.x, p.y), (t.x, t.y)) {
            best = Some((score, j));
        }
    }
    best.map(|b| b.1)
}

/// Where to aim so a shot at `speed` meets a target at `d` moving at `v`
/// (relative velocity). Falls back to straight at it.
pub fn lead(d: (f32, f32), v: (f32, f32), speed: f32) -> (f32, f32) {
    let a = v.0 * v.0 + v.1 * v.1 - speed * speed;
    let b = 2.0 * (d.0 * v.0 + d.1 * v.1);
    let c = d.0 * d.0 + d.1 * d.1;
    let disc = b * b - 4.0 * a * c;
    if a.abs() < 1e-3 || disc < 0.0 {
        return d;
    }
    let s = disc.sqrt();
    let t = [(-b - s) / (2.0 * a), (-b + s) / (2.0 * a)].into_iter().filter(|t| *t > 0.0).fold(f32::MAX, f32::min);
    if t == f32::MAX || t > 3.0 {
        return d;
    }
    (d.0 + v.0 * t, d.1 + v.1 * t)
}

/// Orientation in turns pointing along (x, y): 0 up, clockwise.
pub fn turns(x: f32, y: f32) -> f32 {
    (x.atan2(-y) / TAU).rem_euclid(1.0)
}

/// Signed shortest turn, in (-0.5, 0.5].
pub fn wrap(d: f32) -> f32 {
    let d = d.rem_euclid(1.0);
    if d > 0.5 { d - 1.0 } else { d }
}

fn open_around(a: &Arena, t: (usize, usize)) -> bool {
    [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|&(dx, dy)| !a.wall(t.0 as i32 + dx, t.1 as i32 + dy))
}

/// A straight line wide enough for the ship: centre and both sides clear.
fn wide_clear(a: &Arena, from: (f32, f32), to: (f32, f32), r: f32) -> bool {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let d = dx.hypot(dy).max(1.0);
    let (nx, ny) = (-dy / d * r, dx / d * r);
    a.clear_line(from, to) && a.clear_line((from.0 + nx, from.1 + ny), (to.0 + nx, to.1 + ny)) && a.clear_line((from.0 - nx, from.1 - ny), (to.0 - nx, to.1 - ny))
}

/// Steps from every open tile to `goal`, 8-way without cutting corners;
/// tiles next to walls cost extra so paths keep off them.
pub fn path_field(a: &Arena, goal: (usize, usize)) -> Vec<u16> {
    let mut f = vec![u16::MAX; a.w * a.h];
    let mut q = VecDeque::new();
    f[goal.1 * a.w + goal.0] = 0;
    q.push_back(goal);
    while let Some((x, y)) = q.pop_front() {
        let here = f[y * a.w + x];
        for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
            if a.wall(nx, ny) {
                continue;
            }
            let hug = !open_around(a, (nx as usize, ny as usize));
            let cost = if hug { 3 } else { 1 };
            let i = ny as usize * a.w + nx as usize;
            if here.saturating_add(cost) < f[i] {
                f[i] = here + cost;
                q.push_back((nx as usize, ny as usize));
            }
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles() {
        assert!((turns(0.0, -1.0) - 0.0).abs() < 1e-6);
        assert!((turns(1.0, 0.0) - 0.25).abs() < 1e-6);
        assert!((turns(0.0, 1.0) - 0.5).abs() < 1e-6);
        assert!((wrap(0.9) + 0.1).abs() < 1e-6);
        assert!((wrap(-0.7) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn lead_hits_moving_target() {
        let d = (300.0, 0.0);
        let v = (0.0, 100.0);
        let speed = 800.0;
        let (ax, ay) = lead(d, v, speed);
        // fly the shot and the target for the meeting time
        let n = (ax * ax + ay * ay).sqrt();
        let t = n / speed;
        let shot = (ax / n * speed * t, ay / n * speed * t);
        let target = (d.0 + v.0 * t, d.1 + v.1 * t);
        assert!((shot.0 - target.0).abs() < 0.5 && (shot.1 - target.1).abs() < 0.5);
    }

    #[test]
    fn dodges_a_shot_from_the_side() {
        use crate::world::{Shot, ShotKind};
        let mut w = World::new("foundry", 1);
        w.add_player("a".into(), true, Kind::Lance);
        w.add_player("b".into(), true, Kind::Lance);
        for _ in 0..60 {
            w.step(1.0 / 60.0, &[]);
        }
        let (x, y) = Arena::centre((40, 36));
        {
            let p = w.s.players[0].as_mut().unwrap();
            (p.x, p.y, p.vx, p.vy, p.orient) = (x, y, 0.0, 0.0, 0.0); // facing up
        }
        // a shot from the left, aimed a little ahead of us (above)
        w.s.shots.push(Shot { owner: 1, kind: ShotKind::Gun, x: x - 200.0, y: y - 4.0, vx: 800.0, vy: 0.0, life: 1.0, bounces: 0, damage: 50.0, radius: 0.0 });
        let p = w.player(0).unwrap();
        // it passes just above our centre, so back away (down)
        assert_eq!(dodge(&w, 0, p), Some(-1.0));
        // nothing to dodge once the shot flies away from us
        w.s.shots[0].vx = -800.0;
        assert_eq!(dodge(&w, 0, w.player(0).unwrap()), None);
    }

    /// Hurt, with a foe in view: the shelter picked is out of the foe's sight.
    #[test]
    fn hurt_bots_take_cover() {
        let mut hidden = 0;
        for seed in 0..20 {
            let mut w = World::new("lattice", 5);
            w.add_player("a".into(), true, Kind::Lance);
            w.add_player("b".into(), true, Kind::Lance);
            for _ in 0..60 {
                w.step(1.0 / 60.0, &[]);
            }
            for s in w.s.spots.iter_mut() {
                s.ready = None;
            }
            for (k, tile) in [(0usize, (26usize, 23usize)), (1, (44, 23))] {
                let (x, y) = Arena::centre(tile);
                let p = w.s.players[k].as_mut().unwrap();
                (p.x, p.y, p.vx, p.vy) = (x, y, 0.0, 0.0);
            }
            w.s.players[0].as_mut().unwrap().energy = 150.0;
            let mut b = Brain::new(Level::Hard, 77 + seed);
            b.think(&w, 0, 1.0 / 60.0);
            assert!(b.resting, "still fighting");
            let foe = w.player(1).unwrap();
            hidden += !w.arena.clear_line((foe.x, foe.y), Arena::centre(b.goal.unwrap())) as u32;
        }
        assert!(hidden >= 17, "in sight {} times of 20", 20 - hidden);
    }

    /// In a team the foe a teammate is on goes before a nearer one.
    #[test]
    fn teams_gang_up() {
        let mut w = World::new("foundry", 1);
        w.set_teams(true);
        for name in &NAMES[..4] {
            w.add_player((*name).into(), true, Kind::Lance);
        }
        for _ in 0..180 {
            w.step(1.0 / 60.0, &[]);
        }
        // us at the middle, a foe on either side, a mate beyond the farther one
        for (k, dx) in [(0usize, 0.0f32), (1, -240.0), (3, 300.0), (2, 380.0)] {
            let (x, y) = Arena::centre((80, 80));
            let p = w.s.players[k].as_mut().unwrap();
            (p.x, p.y, p.guard) = (x + dx, y, 0.0);
        }
        // (the nearer foe is 620 px from the mate, the farther one 80)
        assert_eq!(pick_target(&w, 0, w.player(0).unwrap(), None), Some(3));
    }

    /// A quick look that bots fight: four of them for a simulated two
    /// minutes should shoot each other down a few times and take pickups.
    #[test]
    fn bots_fight() {
        let mut w = World::new("foundry", 3);
        let mut brains: Vec<Brain> = (0..4).map(|k| Brain::new(Level::Hard, 11 + k)).collect();
        for (k, b) in brains.iter_mut().enumerate() {
            let ship = b.pick_ship();
            w.add_player(NAMES[k].into(), true, ship);
        }
        let (mut pickups, mut pulses) = (0, 0);
        for _ in 0..60 * 120 {
            let c: Vec<Controls> = brains.iter_mut().enumerate().map(|(i, b)| b.think(&w, i, 1.0 / 60.0)).collect();
            w.step(1.0 / 60.0, &c);
            for e in w.events.drain(..) {
                match e {
                    crate::world::Event::Pickup { .. } => pickups += 1,
                    crate::world::Event::Pulse { .. } => pulses += 1,
                    _ => {}
                }
            }
        }
        let kills: u32 = w.s.players.iter().flatten().map(|p| p.kills).sum();
        assert!(kills >= 3, "only {kills} kills in two minutes");
        // they go for pickups too, and a Repulsor goes off now and then
        assert!(pickups >= 5, "only {pickups} pickups taken");
        println!("kills {kills} pickups {pickups} repulsor pulses {pulses}");
    }
}

#[cfg(test)]
mod soak {
    use super::*;

    /// Every arena, both modes, eight hard bots for three simulated
    /// minutes each: no ship ever inside a wall or off the map, every
    /// position finite, matches can end and restart.
    #[test]
    fn bots_play_every_arena_and_mode() {
        for (n, (arena, _)) in crate::arena::BUILTIN.iter().enumerate() {
            for teams in [false, true] {
                let mut w = World::new(arena, 40 + n as u64);
                w.set_teams(teams);
                w.s.kill_limit = 6; // a few match ends along the way
                let mut brains: Vec<Brain> = (0..8).map(|k| Brain::new(Level::Hard, 900 + k + n as u32 * 17)).collect();
                for (k, b) in brains.iter_mut().enumerate() {
                    let ship = b.pick_ship();
                    w.add_player(NAMES[k].into(), true, ship);
                }
                let mut matches = 0;
                for step in 0..60 * 180 {
                    let c: Vec<Controls> = brains.iter_mut().enumerate().map(|(i, b)| b.think(&w, i, 1.0 / 60.0)).collect();
                    w.step(1.0 / 60.0, &c);
                    for e in w.events.drain(..) {
                        if matches!(e, crate::world::Event::Won { .. } | crate::world::Event::TeamWon { .. }) {
                            matches += 1;
                        }
                    }
                    for p in w.s.players.iter().flatten().filter(|p| p.alive) {
                        assert!(p.x.is_finite() && p.y.is_finite() && p.vx.is_finite() && p.vy.is_finite(), "{arena} step {step}: {} not finite", p.name);
                        assert!(!w.arena.solid_at(p.x, p.y), "{arena} teams {teams} step {step}: {} inside a wall at {:.0},{:.0}", p.name, p.x, p.y);
                    }
                }
                assert!(matches >= 1, "{arena} teams {teams}: no match ended in three minutes");
            }
        }
    }
}
