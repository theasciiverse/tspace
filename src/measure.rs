//! Measuring runs for tuning, all ignored in a normal test run:
//!
//! ```text
//! cargo test --release measure -- --ignored --nocapture --test-threads 4
//! ```
//!
//! `ship_table` flies each ship by the clock; `bot_table` watches bots play
//! every arena and says how lively the games are; `ladder` sets the bot
//! levels against each other.

use crate::arena::{Arena, BUILTIN};
use crate::bots::{Brain, Level, NAMES};
use crate::ships;
use crate::world::{Controls, Event, World};

const DT: f32 = 1.0 / 60.0;

pub type Pilot = Box<dyn FnMut(&World, usize, f32) -> Controls>;

pub fn pilot(level: Level, seed: u32) -> Pilot {
    let mut b = Brain::new(level, seed);
    Box::new(move |w, i, dt| Controls { ship: None, ..b.think(w, i, dt) })
}

#[derive(Default, Debug, Clone)]
pub struct Tally {
    pub minutes: f32,
    alive: f32,
    /// Pilot-seconds with a foe on a 100x30 screen (400x232 px either way).
    company: f32,
    /// Pilot-seconds slower than a walk.
    parked: f32,
    pub kills: u32,
    pub helped: u32,
    pub pickups: u32,
    fires: u32,
    hits: u32,
    bumps: u32,
    pub ship_kills: [u32; 4],
    pub ship_deaths: [u32; 4],
    pub team_kills: [u32; 2],
}

impl Tally {
    pub fn add(&mut self, o: &Tally) {
        self.minutes += o.minutes;
        self.alive += o.alive;
        self.company += o.company;
        self.parked += o.parked;
        self.kills += o.kills;
        self.helped += o.helped;
        self.pickups += o.pickups;
        self.fires += o.fires;
        self.hits += o.hits;
        self.bumps += o.bumps;
        for k in 0..4 {
            self.ship_kills[k] += o.ship_kills[k];
            self.ship_deaths[k] += o.ship_deaths[k];
        }
        for k in 0..2 {
            self.team_kills[k] += o.team_kills[k];
        }
    }

    pub fn row(&self) -> String {
        let kd = |k: usize| self.ship_kills[k] as f32 / self.ship_deaths[k].max(1) as f32;
        format!(
            "kills/min {:>5.1}  foe on screen {:>3.0}%  parked {:>3.0}%  pickups/min {:>4.1}  hits/shot {:>4.2}  bumps/min {:>4.0}  helped {:>3.0}%  k/d D {:.2} L {:.2} A {:.2} W {:.2}",
            self.kills as f32 / self.minutes,
            100.0 * self.company / self.alive,
            100.0 * self.parked / self.alive,
            self.pickups as f32 / self.minutes,
            self.hits as f32 / self.fires.max(1) as f32,
            self.bumps as f32 / self.minutes,
            100.0 * self.helped as f32 / self.kills.max(1) as f32,
            kd(0),
            kd(1),
            kd(2),
            kd(3)
        )
    }
}

/// One endless match; ships are dealt so both teams get the same mix.
pub fn play(arena: &str, teams: bool, seed: u64, minutes: f32, mut pilots: Vec<Pilot>) -> Tally {
    let mut w = World::new(arena, seed);
    w.set_teams(teams);
    w.s.kill_limit = u32::MAX;
    for (k, name) in NAMES.iter().enumerate().take(pilots.len()) {
        let ship = if teams { k / 2 + seed as usize } else { k + seed as usize };
        w.add_player((*name).into(), true, ships::ALL[ship % 4]);
    }
    let mut t = Tally { minutes, ..Default::default() };
    for _ in 0..(minutes * 3600.0) as usize {
        let c: Vec<Controls> = pilots.iter_mut().enumerate().map(|(i, p)| p(&w, i, DT)).collect();
        w.step(DT, &c);
        let events: Vec<Event> = w.events.drain(..).collect();
        for e in events {
            match e {
                Event::Fire { .. } => t.fires += 1,
                Event::Hit { .. } => t.hits += 1,
                Event::Pickup { .. } => t.pickups += 1,
                Event::Bounce { .. } => t.bumps += 1,
                Event::Died { by: Some(by), x, y, .. } => {
                    t.kills += 1;
                    let mate = |j: usize| j != by as usize && w.player(j).is_some_and(|p| p.alive && p.team == w.player(by as usize).unwrap().team && (p.x - x).hypot(p.y - y) < 450.0);
                    if teams && (0..8).any(mate) {
                        t.helped += 1;
                    }
                }
                _ => {}
            }
        }
        for (i, p) in w.s.players.iter().enumerate() {
            let Some(p) = p.as_ref().filter(|p| p.alive) else { continue };
            t.alive += DT;
            t.parked += if p.speed() < 60.0 { DT } else { 0.0 };
            let seen = w.s.players.iter().enumerate().any(|(j, q)| w.foes(i, j) && q.as_ref().is_some_and(|q| q.alive && (q.x - p.x).abs() < 400.0 && (q.y - p.y).abs() < 232.0));
            t.company += if seen { DT } else { 0.0 };
        }
    }
    for p in w.s.players.iter().flatten() {
        t.ship_kills[p.kind.index()] += p.kills;
        t.ship_deaths[p.kind.index()] += p.deaths;
    }
    t.team_kills = [w.team_kills(0), w.team_kills(1)];
    t
}

pub fn crowd(arena: &str) -> usize {
    let a = Arena::builtin(arena);
    if a.w * a.h < 9000 { 4 } else if a.w * a.h < 16000 { 6 } else { 8 }
}

/// How each ship flies, by the clock, in empty space.
#[test]
#[ignore]
fn ship_table() {
    println!("{:<7} {:>9} {:>9} {:>9} {:>9} {:>10} {:>10} {:>9} {:>9}", "ship", "180 turn", "to top", "to stop", "top px/s", "screen", "from rest", "burning", "full tank");
    for k in ships::ALL {
        let s = k.stats();
        // seconds to cross a 100x30 screen (800 px) at top speed, from rest, and burning
        let rest = |a: f32, v: f32| {
            let d = v * v / (2.0 * a);
            if d > 800.0 { (1600.0 / a).sqrt() } else { v / a + (800.0 - d) / v }
        };
        println!(
            "{:<7} {:>8.2}s {:>8.2}s {:>8.2}s {:>9.0} {:>9.2}s {:>9.2}s {:>8.2}s {:>8.1}s",
            s.name,
            0.5 / s.rotation,
            s.top_speed / s.thrust,
            s.top_speed / s.thrust,
            s.top_speed,
            800.0 / s.top_speed,
            rest(s.thrust, s.top_speed),
            rest(s.burn_thrust, s.burn_speed),
            s.energy / s.recharge
        );
    }
}

const SEEDS: u64 = 8;
const MINUTES: f32 = 4.0;

#[test]
#[ignore]
fn bot_table() {
    for teams in [false, true] {
        let mut all = Tally::default();
        for (arena, _) in BUILTIN {
            let mut sum = Tally::default();
            for seed in 0..SEEDS {
                let pilots = (0..crowd(arena)).map(|k| pilot(Level::Hard, 7 + seed as u32 * 31 + k as u32)).collect();
                sum.add(&play(arena, teams, 100 + seed, MINUTES, pilots));
            }
            println!("{:<9} {} {}", arena, if teams { "teams" } else { "ffa  " }, sum.row());
            all.add(&sum);
        }
        println!("{:<9} {} {}", "ALL", if teams { "teams" } else { "ffa  " }, all.row());
    }
}

/// Share of the kills when one level's team meets another's.
#[test]
#[ignore]
fn ladder() {
    use Level::*;
    for (a, b) in [(Medium, Easy), (Hard, Medium), (Hard, Easy)] {
        let mut t = Tally::default();
        for (arena, _) in BUILTIN {
            for seed in 0..SEEDS {
                let pilots = (0..crowd(arena) as u32).map(|k| pilot(if k % 2 == 0 { a } else { b }, 7 + seed as u32 * 31 + k)).collect();
                t.add(&play(arena, true, 200 + seed, MINUTES, pilots));
            }
        }
        println!("{:>6} takes {:>3.0}% of the kills against {}", a.name(), 100.0 * t.team_kills[0] as f32 / (t.team_kills[0] + t.team_kills[1]).max(1) as f32, b.name());
    }
}
