//! Supervised training flights: bounded legs on normal thrust, watched continuously and logged.
use crate::{
    continuity::ready_leap_id,
    flight_path::{
        CAST_STOPPED, CastTarget, FlightPath, LEAP_MISFIRE, Lane, PLOT_CHANGED, brake_input,
        point_flight,
    },
    ghost_protocol::call,
    home,
    mining::Mining,
    route_safety::{
        Destination, Point, Send, TOO_NEAR, Traffic, add, cross, dot, is_hostile, norm, scale,
        ship_position, sub, unit, vector,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File},
    io::Write,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::WebviewWindow;

/// Room kept from every surface seen on this flight.
const KEEP_CLEAR: f64 = 10_000.;
/// Surfaces this close ahead end the leg.
const LOOK_AHEAD: f64 = 5_000.;
const LOOP_LEG: f64 = 5_000.;
const APPROACH_LEG: f64 = 20_000.;
const PRACTICE_LEG: f64 = 2_000.;
const ARRIVAL: f64 = 100.;
const MAX_KELVIN: f64 = 400.;
const STALE: Duration = Duration::from_secs(3);
const TURN_TIMEOUT: Duration = Duration::from_secs(40);
/// Controls can read as held for a moment after guided flight, so only a longer hold is the pilot.
const HELD: Duration = Duration::from_secs(2);
/// Leap holds in milliseconds and the distance each covered from rest to rest, measured live on
/// one ship with two boosters.
const LEAPS: &[(f64, f64)] = &[
    (250., 270.),
    (500., 1_300.),
    (750., 2_000.),
    (1_000., 3_700.),
    (1_300., 6_800.),
    (2_000., 8_000.),
    (3_000., 15_500.),
    (5_000., 27_000.),
    (12_000., 73_100.),
    (15_800., 101_500.),
];
/// The scan reaches this far, so a Leap and the space kept clear beyond it must fit inside.
const SIGHT: f64 = 50_000.;
/// How far around the group of structures to look for the next hop, widest first.
const HOPS: &[f64] = &[75., 65., 55., 45., 35., 25., 15.];
const MOST_HOPS: usize = 24;
/// Reverse holds, longest first, with the speed each needs so that it does not send the ship back.
/// With the throttle already open, Leap acts about twice as strongly as it does from rest.
const REVERSE_LEAPS: &[(u64, f64)] = &[(500, 1_500.), (250, 900.), (0, 450.)];
/// Below this speed the brake alone is quick enough.
const FLIP_SPEED: f64 = 300.;
const FLIP_TIMEOUT: Duration = Duration::from_secs(12);
/// How long to Leap away from an attack, and how far that can carry the ship.
const ESCAPE_HOLD: u64 = 20_000;
const ESCAPE_RANGE: f64 = 150_000.;
/// Lets go of an escape Leap when something is this close ahead. Stopping takes up to 27 km.
const ESCAPE_SIGHT: f64 = 40_000.;
/// Asteroids are looked for this far out.
const PROSPECT: f64 = 300_000.;
/// The gap to hold to an asteroid. Beams and scooping reach 2.5 km.
const MINING_GAP: f64 = 1_500.;
const MINING_TIME: Duration = Duration::from_secs(300);
/// Time after that to scoop the last ore. Refining is finished at Home.
const FINISH_TIME: Duration = Duration::from_secs(150);

/// Refines a trip's ore until told to stop, and reports its progress.
type Refiner = fn(&Mining, &dyn Fn() -> bool, &dyn Fn(String)) -> Result<String, String>;

const REPAIR_TIMEOUT: Duration = Duration::from_secs(180);
const LEAP_BOOSTER: u64 = 98_873;
/// A Leap still unconfirmed this long after its hold is ended with Stop.
const LEAP_OVERDUE: Duration = Duration::from_millis(1_500);
const BRAKE_TIMEOUT: Duration = Duration::from_secs(45);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exercise {
    /// One short leg in open space, without casting.
    Practice,
    /// Cast out, approach the structure and return.
    Approach,
    /// Leaps around the structures near the ship, without casting.
    Circuit,
    /// Cast out, fly to the nearest asteroid, mine, scoop and refine, then return.
    Mine,
    /// The approach, then a short loop beside the structure.
    Loop,
}

impl Exercise {
    fn casts(self) -> bool {
        matches!(self, Self::Approach | Self::Loop | Self::Mine)
    }
}

/// The distance a Leap is expected to cover, from rest to rest.
fn leap_covers(hold: u64) -> f64 {
    let hold = hold as f64;
    let above = LEAPS
        .partition_point(|(measured, _)| *measured < hold)
        .clamp(1, LEAPS.len() - 1);
    let ((h0, d0), (h1, d1)) = (LEAPS[above - 1], LEAPS[above]);
    d0 + (d1 - d0) * (hold - h0) / (h1 - h0)
}

/// The speed at release after a hold from rest, fitted to two long live Leaps.
fn leap_speed(hold: Duration) -> f64 {
    7_000. * (1. - (-(hold.as_secs_f64() - 0.35).max(0.) / 5.03).exp())
}

/// How Leap moves that ship, fitted to live flights: the top speed, how quickly the ship nears it, and
/// how many seconds' worth of its speed the ship still travels when it coasts, or flips and brakes.
const TOP_SPEED: f64 = 7_000.;
const RISE: f64 = 5.03;
const COAST: f64 = 4.6;
const FLIP_STOP: f64 = 3.95;
/// Seconds between the decision to let go of Leap and its end.
const RELEASE_LAG: f64 = 0.35;
/// Normal thrust stays below this speed, and a Leap passes it within a second.
const NOT_LEAPING: f64 = 150.;
/// How long Leap may take to show in the ship's speed.
const LEAP_TAKES_HOLD: Duration = Duration::from_secs(2);
/// Shorter flights than this are left to normal thrust.
const SHORTEST_CRUISE: f64 = 4_500.;
/// Up to this distance a Leap is timed from the live trials, since readings come too slowly.
const TIMED: f64 = 20_000.;
/// Room to other structures on such a short Leap. Live, one ended 0.4 km from its planned stop.
const SHORT_CLEAR: f64 = 4_000.;

/// Home is reached by Leap from nearer than this, and by a cast from farther away.
pub const LEAP_HOME: f64 = 300_000.;
/// Close enough to a point to need no further flight.
const AT_POINT: f64 = 2_000.;

/// Where a flight goes: an object and the gap to leave, or a point in open space.
#[derive(Clone, Copy)]
enum To<'a> {
    Object(&'a str, f64),
    Point(Point),
}

/// Directions at an angle to an axis, a full turn in steps of 30 degrees.
fn cone(axis: Point, degrees: f64) -> Vec<Point> {
    let basis = if axis[1].abs() < 0.8 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let Some(side) = unit(cross(axis, basis)) else {
        return Vec::new();
    };
    let up = cross(axis, side);
    let (lean, along) = degrees.to_radians().sin_cos();
    (0..12)
        .map(|turn| {
            let (sin, cos) = (f64::from(turn) * 30.).to_radians().sin_cos();
            let across = add(scale(side, cos), scale(up, sin));
            add(scale(axis, along), scale(across, lean))
        })
        .collect()
}

/// Something to keep away from: its centre, and the least distance to it.
#[derive(Clone, Copy, Debug)]
struct Obstacle {
    centre: Point,
    room: f64,
    /// A listed structure, which a short Leap may pass more closely.
    eases: bool,
}

/// Follows a route of Leaps the way the ship would fly it, turning at speed between legs. Each
/// waypoint is where the ship would coast to. Returns its path and the time.
fn fly_through(start: Point, waypoints: &[Point]) -> (Vec<Point>, f64) {
    const STEP: f64 = 0.1;
    let (mut position, mut velocity, mut time) = (start, [0.; 3], 0.);
    let mut path = vec![start];
    let mut heading = None;
    for (index, &waypoint) in waypoints.iter().enumerate() {
        let last = index + 1 == waypoints.len();
        let rest = if last { FLIP_STOP } else { COAST };
        let Some(course) = unit(sub(waypoint, add(position, scale(velocity, COAST)))) else {
            continue;
        };
        if let Some(before) = heading.replace(course) {
            let angle = dot(before, course).clamp(-1., 1.).acos().to_degrees();
            let turned = time + 1.5 + angle / 35.;
            while time < turned {
                velocity = scale(velocity, 1. - STEP / COAST);
                position = add(position, scale(velocity, STEP));
                path.push(position);
                time += STEP;
            }
        }
        while dot(sub(waypoint, add(position, scale(velocity, rest))), course) > 0. && time < 200. {
            let pull = sub(scale(course, TOP_SPEED), velocity);
            velocity = add(velocity, scale(pull, STEP / RISE));
            position = add(position, scale(velocity, STEP));
            path.push(position);
            time += STEP;
        }
    }
    // Braking takes about 12 seconds from any speed.
    path.push(add(position, scale(velocity, FLIP_STOP)));
    (path, time + 12.)
}

/// The quickest route to a goal that keeps clear: straight, or with one bend.
fn plan_route(start: Point, goal: Point, obstacles: &[Obstacle]) -> Option<Vec<Point>> {
    let clear = |path: &[Point]| {
        obstacles.iter().all(|obstacle| {
            // From inside the room, only allow a path that does not go closer.
            let room = obstacle.room.min(norm(sub(obstacle.centre, start)) - 1.);
            path.windows(2)
                .all(|step| segment_gap(obstacle.centre, step[0], step[1]) >= room)
        })
    };
    let time = |waypoints: &[Point]| {
        let (path, time) = fly_through(start, waypoints);
        clear(&path).then_some(time)
    };
    if time(&[goal]).is_some() {
        return Some(vec![goal]);
    }
    let line = sub(goal, start);
    let along = unit(line)?;
    let basis = if along[1].abs() < 0.8 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let side = unit(cross(along, basis))?;
    let up = cross(along, side);
    let mut best: Option<(f64, Vec<Point>)> = None;
    for share in [0.2, 0.35, 0.5, 0.65, 0.8] {
        for off in [5_000., 10_000., 15_000., 20_000., 30_000., 45_000.] {
            for turn in 0..12 {
                let (sin, cos) = (f64::from(turn) * 30.).to_radians().sin_cos();
                let bend = add(
                    add(start, scale(line, share)),
                    add(scale(side, cos * off), scale(up, sin * off)),
                );
                let route = vec![bend, goal];
                if let Some(time) = time(&route)
                    && best.as_ref().is_none_or(|(quickest, _)| time < *quickest)
                {
                    best = Some((time, route));
                }
            }
        }
    }
    best.map(|(_, route)| route)
}

/// The room a Leap must have, with a release half a second late and weaker braking.
fn leap_room(hold: u64) -> f64 {
    leap_covers(hold + 500) * 1.15
}

/// Holds that fit the scan's reach, longest first.
fn leap_holds() -> impl Iterator<Item = u64> {
    (500..=15_000)
        .rev()
        .step_by(50)
        .filter(|&hold| leap_room(hold) <= SIGHT - KEEP_CLEAR)
}

/// The hold that covers the most of a distance, stops short of its end, and has room to do so.
fn leap_hold(distance: f64, space: f64) -> Option<u64> {
    leap_holds().find(|&hold| leap_covers(hold) <= distance && leap_room(hold) <= space)
}

fn ship_speed(send: Send) -> Option<f64> {
    send("get_ship_state", json!({})).ok()?["speed"].as_f64()
}

/// Flies to an object with Leaps where they help, for Fly to. Escapes an attack and casts Home.
pub fn fly_to_object(
    path: &FlightPath,
    send: Send,
    log: &dyn Fn(&str, Value),
    ball: &str,
    gap: f64,
    home: Option<Point>,
) -> Result<Value, String> {
    let flight = Flight::new(path, send, log, Duration::from_millis(250));
    fly_with(flight, To::Object(ball, gap), home)
}

/// Returns to a Home within Leap range without a cast.
pub fn fly_home(
    path: &FlightPath,
    send: Send,
    log: &dyn Fn(&str, Value),
    home: Point,
) -> Result<Value, String> {
    let flight = Flight::new(path, send, log, Duration::from_millis(250));
    fly_with(flight, To::Point(home), Some(home))
}

/// Gets away from danger at the pilot's request.
pub fn flee(
    path: &FlightPath,
    send: Send,
    log: &dyn Fn(&str, Value),
    home: Option<Point>,
) -> Result<Value, String> {
    flee_with(
        Flight::new(path, send, log, Duration::from_millis(250)),
        home,
    )
}

fn flee_with(mut flight: Flight, home: Option<Point>) -> Result<Value, String> {
    let result = flight.break_away(home);
    if !matches!(result, Err(End::Taken(_))) {
        flight.finish_repair();
    }
    match result {
        Ok(text) => Ok(json!({"text": text})),
        Err(End::Taken(reason)) => Err(format!("{reason} You have control.")),
        Err(
            End::Lost(reason) | End::Blocked(reason) | End::Unsafe(reason) | End::Attacked(reason),
        ) => Err(reason),
    }
}

fn fly_with(flight: Flight, to: To<'_>, home: Option<Point>) -> Result<Value, String> {
    let note = RefCell::new(String::new());
    let outer = flight.log;
    let log = |kind: &str, data: Value| {
        if kind == "note"
            && let Some(text) = data.as_str()
        {
            *note.borrow_mut() = text.to_owned();
        }
        outer(kind, data);
    };
    let mut flight = Flight {
        log: &log,
        ..flight
    };
    let mut leaps = 0;
    let mut reason = String::new();
    let mut result = flight.cruise(to).and_then(|(count, complete)| {
        leaps = count;
        if !complete {
            reason = note.borrow().clone();
        }
        flight.close_in(to)
    });
    if let (Err(End::Attacked(reason)), Some(home)) = (&result, home) {
        let reason = reason.clone();
        result = flight.flee(home, &reason);
    }
    if !matches!(result, Err(End::Taken(_))) {
        flight.finish_repair();
    }
    match result {
        Ok(()) => Ok(json!({"leap": leaps > 0, "hops": leaps, "note": reason, "resumed": true})),
        Err(End::Taken(reason)) => Err(format!("{reason} You have control.")),
        // Back at Home, or still moving away from an attack.
        Err(
            End::Lost(reason) | End::Blocked(reason) | End::Unsafe(reason) | End::Attacked(reason),
        ) if flight.fleeing.get() => Err(reason),
        Err(
            End::Lost(reason) | End::Blocked(reason) | End::Unsafe(reason) | End::Attacked(reason),
        ) => Err(match (flight.send)("stop", json!({})) {
            Ok(_) => format!("{reason} Stop was requested."),
            Err(_) => format!("{reason} Stop was unconfirmed. Stop the ship in-game."),
        }),
    }
}

/// Why a flight stopped early.
#[derive(Debug, PartialEq)]
enum End {
    /// The ship is under attack, or a hostile is too close.
    Attacked(String),
    /// The pilot has control. Send nothing more.
    Taken(String),
    /// The ship's state is unclear. Stop and hand over.
    Lost(String),
    /// This leg is obstructed. Another may be clear.
    Blocked(String),
    /// Leave the area.
    Unsafe(String),
}

type Step<T> = Result<T, End>;

fn lost(reason: impl Into<String>) -> End {
    End::Lost(reason.into())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

struct Look {
    direction: Point,
    distance: Option<f64>,
    ball: Option<String>,
}

fn looks(scan: &Value) -> Option<Vec<Look>> {
    let rows = scan["looks"].as_array()?;
    rows.iter()
        .map(|row| {
            Some(Look {
                direction: vector(&row["direction"]).and_then(unit)?,
                distance: match row.get("distance")? {
                    Value::Null => None,
                    distance => Some(distance.as_f64()?),
                },
                ball: row["ball_id"].as_str().map(str::to_owned),
            })
        })
        .collect()
}

/// The nearest a point comes to the straight line between two others.
fn segment_gap(point: Point, from: Point, to: Point) -> f64 {
    let leg = sub(to, from);
    let along = (dot(sub(point, from), leg) / dot(leg, leg).max(1.)).clamp(0., 1.);
    norm(sub(point, add(from, scale(leg, along))))
}

fn too_close(traffic: &Traffic) -> End {
    let contact = traffic.nearest().map_or(String::new(), |(kind, range)| {
        format!(" Nearest · {kind} at {:.1} km.", range / 1000.)
    });
    End::Attacked(format!("Hostile contacts are too close.{contact}"))
}

fn steering(flight: &Value) -> bool {
    [
        "pitch",
        "yaw",
        "roll",
        "vertical_strafe",
        "horizontal_strafe",
    ]
    .iter()
    .any(|key| {
        flight[*key]
            .as_f64()
            .is_some_and(|value| value.abs() > 0.01)
    })
}

/// What ended a held Leap.
#[derive(Default)]
struct LegWatch {
    began: Cell<Option<Instant>>,
    /// The first and the best speed along the leg.
    first: Cell<Option<f64>>,
    best: Cell<f64>,
    done: Cell<bool>,
    /// Leap went off before its time.
    off: Cell<bool>,
    steered: Cell<bool>,
    blocked: Cell<bool>,
    hurt: RefCell<Option<String>>,
}

impl LegWatch {
    fn check(&self) -> Step<()> {
        if self.steered.get() {
            return Err(End::Taken("The pilot is flying.".to_owned()));
        }
        match self.hurt.borrow_mut().take() {
            Some(reason) => Err(End::Attacked(reason)),
            None => Ok(()),
        }
    }
}

struct Survey {
    position: Point,
    looks: Vec<Look>,
}

pub struct Flight<'a> {
    path: &'a FlightPath,
    send: Send<'a>,
    log: &'a dyn Fn(&str, Value),
    /// Shortest time between readings.
    pace: Duration,
    /// How long the reported heading may take to match a leg.
    turn: Duration,
    /// How long the ship may then point off its leg.
    drift: Duration,
    /// Divides Leap holds, so that fixtures need not wait.
    hurry: u32,
    /// Sends Stop from a second thread when a Leap release is overdue.
    emergency: fn(&str, Value) -> Result<Value, String>,
    /// Every surface point seen on this flight.
    surfaces: Vec<Point>,
    closest: Option<f64>,
    away: bool,
    /// The hull was hit during this flight, even if it is whole again.
    hurt: Cell<bool>,
    /// Whether an escape may end at the site, without the cast Home.
    stays: bool,
    /// How long Leap may take to show in the ship's speed.
    grip: Duration,
    /// Waits for a moment. Fixtures move their own clock instead.
    wait: &'a dyn Fn(Duration),
    /// Mines one asteroid until cancelled.
    miner: fn(&Mining, &str) -> Result<String, String>,
    refiner: Refiner,
    /// The kind of asteroid the pilot chose, if any.
    wanted: Option<String>,
    /// The kind that was mined, and the cargo from before it.
    mined: Option<(String, HashMap<String, f64>)>,
    /// The last mining run, for refining its ore at Home.
    mining: Mining,
    mining_time: Duration,
    /// Hull damage at the last reading.
    damage: Cell<f64>,
    /// The repairer that training switched on.
    repairer: RefCell<Option<Value>>,
    repair_tried: Cell<Option<Instant>>,
    /// Getting away already, so new damage changes nothing.
    fleeing: Cell<bool>,
}

impl<'a> Flight<'a> {
    fn new(
        path: &'a FlightPath,
        send: Send<'a>,
        log: &'a dyn Fn(&str, Value),
        pace: Duration,
    ) -> Self {
        Self {
            path,
            send,
            log,
            pace,
            turn: TURN_TIMEOUT,
            drift: STALE,
            hurry: 1,
            emergency: call,
            surfaces: Vec::new(),
            closest: None,
            away: false,
            hurt: Cell::new(false),
            stays: false,
            grip: LEAP_TAKES_HOLD,
            wait: &|time| thread::sleep(time),
            miner: crate::mining::run,
            refiner: crate::mining::refine_left,
            wanted: None,
            mined: None,
            mining: Mining::default(),
            mining_time: MINING_TIME,
            damage: Cell::new(f64::INFINITY),
            repairer: RefCell::new(None),
            repair_tried: Cell::new(None),
            fleeing: Cell::new(false),
        }
    }

    fn note(&self, text: impl Into<String>) {
        (self.log)("note", json!(text.into()));
    }

    fn read(&self, name: &str, arguments: Value) -> Step<Value> {
        (self.send)(name, arguments).map_err(End::Lost)
    }

    fn order(&self, name: &str, arguments: Value) -> Step<Value> {
        self.path
            .write(self.send, name, arguments)
            .map_err(|reason| {
                if self.path.cancelled() {
                    End::Taken("Stopped by the pilot.".to_owned())
                } else {
                    End::Lost(reason)
                }
            })
    }

    fn uncancelled(&self) -> Step<()> {
        if self.path.cancelled() {
            Err(End::Taken("Stopped by the pilot.".to_owned()))
        } else {
            Ok(())
        }
    }

    /// Whether the pilot is casting for themselves.
    fn pilots_cast(&self, cast: &Value) -> Step<()> {
        if cast["plotted"] == true || cast["charging"] == true {
            Err(End::Taken("The pilot plotted a cast.".to_owned()))
        } else {
            Ok(())
        }
    }

    /// Stops the ship and waits for it to come to rest with the controls released.
    fn settle(&self) -> Step<()> {
        self.settle_below(1.)
    }

    fn settle_below(&self, limit: f64) -> Step<()> {
        self.order("stop", json!({}))?;
        let until = Instant::now() + SETTLE_TIMEOUT;
        let mut free = Instant::now();
        while Instant::now() < until {
            self.uncancelled()?;
            self.watch_hull()?;
            let flight = self.read("get_flight_input", json!({}))?;
            // Braking can use reverse throttle.
            let held = steering(&flight)
                || flight["throttle"]
                    .as_f64()
                    .is_some_and(|value| value > 0.01);
            if !held {
                free = Instant::now();
            }
            if free.elapsed() >= HELD || !flight["guided"]["flight"].is_null() {
                return Err(End::Taken("The pilot is flying.".to_owned()));
            }
            let ship = self.read("get_ship_state", json!({}))?;
            if !held && ship["speed"].as_f64().is_some_and(|speed| speed < limit) {
                return Ok(());
            }
            thread::sleep(self.pace);
        }
        Err(lost("The ship did not come to rest."))
    }

    /// Reads the hull. Repairs it while it is damaged, and reports new damage as an attack.
    fn watch_hull(&self) -> Step<()> {
        let Some(damage) = (self.send)("get_vitals", json!({}))
            .ok()
            .and_then(|vitals| vitals["hull_damage"].as_f64())
        else {
            return Ok(());
        };
        let before = self.damage.replace(damage);
        if damage > 0. {
            self.start_repair();
        } else if let Some(module) = self.repairer.borrow_mut().take() {
            match self.order("deactivate_module", json!({"module_id": module})) {
                Ok(_) => self.note("Hull repaired. The repairer is off."),
                // It can also stop by itself at the end of a cycle.
                Err(End::Lost(reason)) if reason.contains("not active") => {
                    self.note("Hull repaired. The repairer is off.");
                }
                Err(_) => self.note("The hull repairer could not be switched off."),
            }
        }
        if damage > before + 0.01 {
            (self.log)("hull", json!({"damage": damage}));
            self.hurt.set(true);
        }
        if damage > before + 0.01 && !self.fleeing.get() {
            return Err(End::Attacked("The hull is taking damage.".to_owned()));
        }
        Ok(())
    }

    /// Switches the hull repairer on, unless it runs already or the ship is hot.
    fn start_repair(&self) {
        let recent = |tried: Instant| tried.elapsed() < Duration::from_secs(5);
        if self.repairer.borrow().is_some() || self.repair_tried.get().is_some_and(recent) {
            return;
        }
        self.repair_tried.set(Some(Instant::now()));
        let cool = (self.send)("get_temperature", json!({}))
            .ok()
            .and_then(|heat| heat["internal"].as_f64())
            .is_some_and(|kelvin| kelvin < MAX_KELVIN);
        let Ok(modules) = (self.send)("list_modules", json!({})) else {
            return;
        };
        let ready = modules["modules"].as_array().and_then(|rows| {
            rows.iter().find(|row| {
                row["group_name"] == "Repairer" && row["online"] == true && row["active"] == false
            })
        });
        if let Some(module) = ready.filter(|_| cool)
            && self
                .order("activate_module", json!({"module_id": module["module_id"]}))
                .is_ok()
        {
            *self.repairer.borrow_mut() = Some(module["module_id"].clone());
            self.note("The hull is damaged. The repairer is on.");
        }
    }

    /// Waits for the hull to be repaired, then switches the repairer off.
    fn finish_repair(&self) {
        let until = Instant::now() + REPAIR_TIMEOUT;
        while self.repairer.borrow().is_some() && Instant::now() < until && !self.path.cancelled() {
            self.path.set_phase("Repairing the hull");
            let _ = self.watch_hull();
            thread::sleep(self.pace);
        }
    }

    fn temperature(&self) -> Step<()> {
        self.watch_hull()?;
        let reading = self.read("get_temperature", json!({}))?;
        let outside = reading["external"]
            .as_f64()
            .ok_or_else(|| lost("The outside temperature is unavailable."))?;
        if outside >= MAX_KELVIN {
            return Err(End::Unsafe(format!("It is {outside:.0} K outside.")));
        }
        if let (Some(inside), Some(limit)) = (
            reading["internal"].as_f64(),
            reading["overheat_at"].as_f64(),
        ) && inside >= 0.8 * limit
        {
            return Err(End::Unsafe(format!(
                "The ship is heating up · {inside:.0} K."
            )));
        }
        Ok(())
    }

    fn survey(&mut self) -> Step<Survey> {
        let ship = self.read("get_ship_state", json!({}))?;
        let (Some(position), Some(radius)) = (vector(&ship["position"]), ship["radius"].as_f64())
        else {
            return Err(lost("The ship's position is unavailable."));
        };
        let scan = self.read(
            "look_around",
            json!({"directions": "all", "reach": 50_000, "width": radius + 225.}),
        )?;
        let looks = looks(&scan).ok_or_else(|| lost("The surroundings scan is unavailable."))?;
        self.remember(position, &looks);
        Ok(Survey { position, looks })
    }

    fn remember(&mut self, position: Point, looks: &[Look]) {
        for look in looks {
            if let Some(distance) = look.distance {
                self.surfaces
                    .push(add(position, scale(look.direction, distance)));
                self.closest = Some(self.closest.map_or(distance, |gap| gap.min(distance)));
            }
        }
    }

    fn surface_gap(&self, from: Point, to: Point) -> f64 {
        self.surfaces
            .iter()
            .map(|&surface| segment_gap(surface, from, to))
            .fold(f64::INFINITY, f64::min)
    }

    /// The scanned beam nearest the wanted direction whose leg is clear of surfaces and hostiles.
    fn choose_leg(&mut self, wanted: Point, length: f64, spread: f64) -> Step<Option<Point>> {
        let survey = self.survey()?;
        let from = survey.position;
        let traffic = Traffic::scan(self.send, from, from, length).map_err(End::Lost)?;
        // From inside the usual margin, only accept a leg that never goes closer.
        let room = KEEP_CLEAR.min(self.surface_gap(from, from) - 1.);
        let mut choices: Vec<_> = survey
            .looks
            .iter()
            .filter(|look| dot(look.direction, wanted) >= spread)
            .filter(|look| look.distance.is_none_or(|gap| gap >= length + KEEP_CLEAR))
            .map(|look| (look, add(from, scale(look.direction, length))))
            .filter(|&(_, to)| self.surface_gap(from, to) >= room && traffic.clear(from, to))
            .collect();
        choices.sort_by(|a, b| dot(b.0.direction, wanted).total_cmp(&dot(a.0.direction, wanted)));
        Ok(choices.first().map(|&(_, to)| to))
    }

    /// Flies one straight leg on normal thrust and watches it until the ship arrives.
    fn fly_leg(&mut self, to: Point) -> Step<()> {
        self.uncancelled()?;
        let origin = ship_position(self.send).map_err(End::Lost)?;
        let start_gap = self.surface_gap(origin, origin);
        self.path
            .start_point_leg(self.send, "", ARRIVAL, to, ARRIVAL)
            .map_err(|reason| {
                if self.path.cancelled() {
                    End::Taken("Stopped by the pilot.".to_owned())
                } else {
                    End::Lost(reason)
                }
            })?;
        let started = Instant::now();
        let mut fresh = Instant::now();
        let mut heading = false;
        let mut on_line = Instant::now();
        for cycle in 0_u32.. {
            self.uncancelled()?;
            let cycle_start = Instant::now();
            let reading = self.leg_reading();
            self.uncancelled()?;
            let (flight, ship, cast, around) = match reading {
                Ok(reading) if cycle_start.elapsed() <= STALE => reading,
                Ok(_) => return Err(lost("Readings from the game are too slow.")),
                Err(_) if fresh.elapsed() <= STALE => {
                    thread::sleep(self.pace);
                    continue;
                }
                Err(_) => return Err(lost("Readings from the game stopped.")),
            };
            fresh = Instant::now();
            self.watch_hull()?;
            self.pilots_cast(&cast)?;
            let position = vector(&ship["position"])
                .ok_or_else(|| lost("The ship's position is unavailable."))?;
            let around =
                looks(&around).ok_or_else(|| lost("The surroundings scan is unavailable."))?;
            self.remember(position, &around);
            let remaining = norm(sub(to, position));
            (self.log)(
                "telemetry",
                json!({
                    "position": position, "speed": ship["speed"], "forward": flight["forward"],
                    "remaining": remaining,
                    "looks": around.iter().map(|look| look.distance).collect::<Vec<_>>(),
                }),
            );
            if !point_flight(&flight) {
                let end = flight["guided"]["last_end"].as_str().unwrap_or("unknown");
                if !flight["guided"]["flight"].is_null() {
                    return Err(End::Taken("Another guided flight started.".to_owned()));
                }
                if end.starts_with("arrived") && remaining <= 5. * ARRIVAL {
                    if !heading {
                        self.note("The reported heading never matched the leg.");
                    }
                    return Ok(());
                }
                // Just after the order, the game can still describe the previous flight.
                if started.elapsed() <= STALE && cycle < 3 {
                    thread::sleep(self.pace);
                    continue;
                }
                return Err(if end.starts_with("blocked") {
                    End::Blocked(format!("The game stopped the leg · {end}"))
                } else if ["pilot", "leap", "stopped"]
                    .iter()
                    .any(|word| end.starts_with(word))
                {
                    End::Taken(format!("Guided flight ended · {end}."))
                } else {
                    lost(format!("Guided flight ended · {end}."))
                });
            }

            let course = unit(sub(to, position));
            if remaining > 5. * ARRIVAL
                && let Some(course) = course
            {
                if !heading
                    && vector(&flight["forward"])
                        .and_then(unit)
                        .is_some_and(|forward| dot(forward, course) >= 0.995)
                {
                    // Allow for drift from here. The scan can be a moment older than the heading.
                    heading = true;
                    on_line = Instant::now();
                }
                let lane = around
                    .iter()
                    .find(|look| dot(look.direction, course) >= 0.995);
                if let Some(lane) = lane {
                    on_line = Instant::now();
                    if let Some(gap) = lane.distance.filter(|gap| *gap < LOOK_AHEAD) {
                        return Err(End::Blocked(format!("Something is {gap:.0} m ahead.")));
                    }
                } else if on_line.elapsed() > if heading { self.drift } else { self.turn } {
                    return Err(lost(
                        "No scan beam lines up with the leg, so the way ahead cannot be checked.",
                    ));
                }
            }
            let gap = self.surface_gap(position, position);
            if gap < (KEEP_CLEAR - 1_000.).min(start_gap - 500.) {
                return Err(End::Blocked(format!("A surface is {gap:.0} m away.")));
            }
            let ahead = course.map_or(to, |course| {
                add(position, scale(course, remaining.min(KEEP_CLEAR)))
            });
            let traffic = Traffic::scan(self.send, position, ahead, norm(sub(ahead, position)))
                .map_err(End::Lost)?;
            if traffic.crowded() || !traffic.clear(position, ahead) {
                return Err(too_close(&traffic));
            }
            if cycle % 10 == 9 {
                self.temperature()?;
            }
            thread::sleep(self.pace.saturating_sub(cycle_start.elapsed()));
        }
        unreachable!("the leg watch only ends by returning")
    }

    fn leg_reading(&self) -> Result<(Value, Value, Value, Value), String> {
        let ship = (self.send)("get_ship_state", json!({}))?;
        let width = ship["radius"]
            .as_f64()
            .ok_or("Ship radius is unavailable.")?
            + 225.;
        let around = (self.send)(
            "look_around",
            json!({"directions": "six", "reach": 20_000, "width": width}),
        )?;
        let cast = (self.send)("get_cast_status", json!({}))?;
        // Read last, so the newest reading is the one that shows a pilot takeover.
        let flight = (self.send)("get_flight_input", json!({}))?;
        Ok((flight, ship, cast, around))
    }

    /// The fitted Leap, when it is ready and its measured distances apply to this ship.
    fn leap(&self) -> Option<Value> {
        let ship = (self.send)("get_ship_state", json!({})).ok()?;
        let abilities = (self.send)("list_abilities", json!({})).ok()?;
        let boosters = abilities["modules"]
            .as_array()?
            .iter()
            .filter(|module| module["type_id"] == LEAP_BOOSTER && module["online"] == true)
            .count();
        (crate::pilot::calibrated(&ship) && boosters == 2)
            .then(|| ready_leap_id(&abilities))
            .flatten()
    }

    /// Turns the nose toward a point and stops, leaving at most a slow drift.
    fn aim(&self, to: Point) -> Step<()> {
        self.turn_to(to, 0.9995)?;
        self.settle_below(5.)
    }

    /// Turns toward a point and leaves the guided flight running.
    fn turn_to(&self, to: Point, along: f64) -> Step<()> {
        let from = ship_position(self.send).map_err(End::Lost)?;
        let course = unit(sub(to, from)).ok_or_else(|| lost("The leg has no direction."))?;
        self.path
            .start_point_leg(self.send, "", ARRIVAL, to, ARRIVAL)
            .map_err(End::Lost)?;
        let started = Instant::now();
        loop {
            self.uncancelled()?;
            if started.elapsed() > self.turn {
                return Err(lost("The ship did not turn onto the leg."));
            }
            self.watch_hull()?;
            self.pilots_cast(&self.read("get_cast_status", json!({}))?)?;
            let flight = self.read("get_flight_input", json!({}))?;
            if !point_flight(&flight) {
                if started.elapsed() <= STALE.min(self.turn) && !steering(&flight) {
                    thread::sleep(self.pace);
                    continue;
                }
                let end = flight["guided"]["last_end"].as_str().unwrap_or("unknown");
                return Err(End::Taken(format!("Guided flight ended · {end}.")));
            }
            if vector(&flight["forward"])
                .and_then(unit)
                .is_some_and(|forward| dot(forward, course) >= along)
            {
                return Ok(());
            }
            thread::sleep(self.pace);
        }
    }

    /// One Leap close to the wanted direction, sized to cover the distance within the given space.
    /// Returns whether the ship moved.
    fn boost(&mut self, wanted: Point, distance: f64, space: f64, spread: f64) -> Step<bool> {
        let Some(hold) = leap_hold(distance, space) else {
            return Ok(false);
        };
        if self.leap().is_none() {
            self.note("Leap is not ready. Using normal thrust.");
            return Ok(false);
        }
        let room = leap_room(hold);
        let Some(to) = self.choose_leg(wanted, room, spread)? else {
            return Ok(false);
        };
        self.leap_toward(to, hold, room)
    }

    /// Aims at a point the given room away, checks the way again, leaps and stops within the room.
    fn leap_toward(&mut self, to: Point, hold: u64, room: f64) -> Step<bool> {
        let Some(module) = self.leap() else {
            self.note("Leap is not ready. Using normal thrust.");
            return Ok(false);
        };
        (self.log)("leap", json!({"to": to, "hold_ms": hold, "room": room}));

        // The nose can swing on after the turn is stopped, and Leap follows the nose.
        let mut aims = 0;
        let (from, nose, ahead) = loop {
            self.aim(to)?;
            aims += 1;
            // Look again from where the ship now points, just before committing.
            let survey = self.survey()?;
            let nose = vector(&self.read("get_flight_input", json!({}))?["forward"])
                .and_then(unit)
                .ok_or_else(|| lost("The ship's heading is unavailable."))?;
            let course =
                unit(sub(to, survey.position)).ok_or_else(|| lost("The leg has no direction."))?;
            let ahead = survey
                .looks
                .iter()
                .find(|look| dot(look.direction, nose) >= 0.9995)
                .map(|look| look.distance);
            let off = dot(nose, course).clamp(-1., 1.).acos().to_degrees();
            (self.log)(
                "aimed",
                json!({"off_degrees": off, "scanned": ahead.is_some(), "ahead": ahead.flatten()}),
            );
            if dot(nose, course) >= 0.9995 && ahead.is_some() {
                break (survey.position, nose, ahead.flatten());
            }
            if aims >= 3 {
                self.note("The ship did not hold its heading for a Leap.");
                return Ok(false);
            }
        };
        let end = add(from, scale(nose, room));
        if ahead.is_some_and(|gap| gap < room + KEEP_CLEAR) {
            self.note("The way ahead is not clear for a Leap.");
            return Ok(false);
        }
        let traffic = Traffic::scan(self.send, from, end, room).map_err(End::Lost)?;
        if traffic.crowded() || !traffic.clear(from, end) {
            return Err(too_close(&traffic));
        }
        self.pilots_cast(&self.read("get_cast_status", json!({}))?)?;
        let flight = self.read("get_flight_input", json!({}))?;
        if steering(&flight) || !flight["guided"]["flight"].is_null() {
            return Err(End::Taken("The pilot is flying.".to_owned()));
        }

        self.path.set_phase("Leaping");
        let started = Instant::now();
        let pulse = self.watched_pulse(&module, hold);
        if pulse.as_ref().is_err_and(|reason| reason == LEAP_MISFIRE) {
            return Err(End::Taken("Leap was released early.".to_owned()));
        }
        self.path.set_phase("Braking");
        let braked = if pulse.is_ok() {
            self.flip_brake()
        } else {
            self.brake()
        };
        self.uncancelled()?;
        braked?;
        pulse.map_err(End::Lost)?;
        self.settle()?;
        let travelled = norm(sub(ship_position(self.send).map_err(End::Lost)?, from));
        self.note(format!(
            "Leap covered {:.1} km in {:.0} s.",
            travelled / 1000.,
            started.elapsed().as_secs_f64()
        ));
        if travelled > room {
            return Err(End::Unsafe(
                "The Leap went further than planned.".to_owned(),
            ));
        }
        Ok(true)
    }

    /// Holds Leap for a time, and has a second thread send Stop if its release is overdue.
    fn watched_pulse(&self, module: &Value, hold: u64) -> Result<Value, String> {
        self.watched_hold(module, hold, &|| true)
    }

    fn watched_hold(
        &self,
        module: &Value,
        hold: u64,
        keep: &dyn Fn() -> bool,
    ) -> Result<Value, String> {
        let hold = Duration::from_millis(hold) / self.hurry;
        let before = ship_speed(self.send);
        for attempt in 0.. {
            let started = Instant::now();
            let pulse = self.watched_press(module, hold, keep);
            if !pulse.as_ref().is_err_and(|reason| reason == LEAP_MISFIRE) {
                return pulse;
            }
            // Leap was already off. The speed tells whether it ran, never started, or was let go.
            let speed = ship_speed(self.send);
            let held = started.elapsed().min(hold) * self.hurry;
            (self.log)(
                "already_off",
                json!({"speed": speed, "speed_before": before, "held_s": held.as_secs_f64()}),
            );
            let slow = |speed: Option<f64>| speed.is_some_and(|speed| speed < NOT_LEAPING);
            let tries = if self.fleeing.get() { 4 } else { 1 };
            if attempt < tries && slow(before) && slow(speed) {
                self.note("Leap did not engage. Trying once more.");
                if !self.fleeing.get() {
                    thread::sleep(Duration::from_secs(2).min(self.turn));
                }
                continue;
            }
            return if speed.is_some_and(|speed| speed >= 0.75 * leap_speed(held)) {
                Ok(json!({"held": false}))
            } else {
                pulse
            };
        }
        unreachable!("the last press always returns")
    }

    fn watched_press(
        &self,
        module: &Value,
        hold: Duration,
        keep: &dyn Fn() -> bool,
    ) -> Result<Value, String> {
        let emergency = self.emergency;
        thread::scope(|scope| {
            let (done, released) = std::sync::mpsc::channel::<()>();
            scope.spawn(move || {
                let mut wait = hold + LEAP_OVERDUE;
                while released.recv_timeout(wait) == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                {
                    let _ = emergency("stop", json!({}));
                    wait = Duration::from_secs(1);
                }
            });
            let pulse = self.path.hold(self.send, module, hold, keep);
            drop(done);
            pulse
        })
    }

    /// Turns against the ship's travel and taps Leap to slow down, then brakes to a stop.
    fn flip_brake(&self) -> Step<()> {
        let ship = self.read("get_ship_state", json!({}))?;
        let (Some(position), Some(speed), Some(travel)) = (
            vector(&ship["position"]),
            ship["speed"].as_f64(),
            vector(&ship["velocity"]).and_then(unit),
        ) else {
            return self.brake();
        };
        if speed < FLIP_SPEED {
            return self.brake();
        }
        let back = scale(travel, -1.);
        let to = add(position, scale(back, APPROACH_LEG));
        if self
            .path
            .start_point_leg(self.send, "", ARRIVAL, to, ARRIVAL)
            .is_err()
        {
            return self.brake();
        }
        let started = Instant::now();
        while started.elapsed() < FLIP_TIMEOUT.min(self.turn) {
            self.uncancelled()?;
            self.watch_hull()?;
            let (Ok(ship), Ok(flight)) = (
                (self.send)("get_ship_state", json!({})),
                (self.send)("get_flight_input", json!({})),
            ) else {
                return self.brake();
            };
            (self.log)(
                "flip",
                json!({"position": ship["position"], "speed": ship["speed"], "velocity": ship["velocity"], "brake": flight["brake"], "forward": flight["forward"]}),
            );
            if !point_flight(&flight) {
                if started.elapsed() < Duration::from_secs(1).min(self.turn) {
                    continue;
                }
                let end = flight["guided"]["last_end"].as_str().unwrap_or("unknown");
                return Err(End::Taken(format!("Guided flight ended · {end}.")));
            }
            let speed = ship["speed"].as_f64().unwrap_or(0.);
            if speed < FLIP_SPEED {
                break;
            }
            let turned = vector(&flight["forward"])
                .and_then(unit)
                .is_some_and(|forward| dot(forward, back) >= 0.97);
            if turned {
                if let Some(&(hold, _)) = REVERSE_LEAPS.iter().find(|(_, least)| speed >= *least)
                    && let Some(module) = self.leap()
                {
                    (self.log)("reverse", json!({"hold_ms": hold, "speed": speed}));
                    self.watched_pulse(&module, hold).map_err(End::Lost)?;
                }
                break;
            }
        }
        // End the turning flight first, so it is not mistaken for the pilot's.
        self.order("stop", json!({}))?;
        self.brake()
    }

    /// Holds the brake until the ship is nearly at rest, and always lets go of it.
    fn brake(&self) -> Step<()> {
        self.order("set_flight_input", brake_input(1))?;
        let started = Instant::now();
        let mut fresh = Instant::now();
        let result = loop {
            if self.path.cancelled() {
                break Err(End::Taken("Stopped by the pilot.".to_owned()));
            }
            if started.elapsed() > BRAKE_TIMEOUT {
                break Err(lost("Braking did not finish."));
            }
            if let Err(end) = self.watch_hull() {
                break Err(end);
            }
            let (Ok(ship), Ok(flight)) = (
                (self.send)("get_ship_state", json!({})),
                (self.send)("get_flight_input", json!({})),
            ) else {
                if fresh.elapsed() > STALE {
                    break Err(lost("Readings from the game stopped."));
                }
                thread::sleep(self.pace);
                continue;
            };
            fresh = Instant::now();
            (self.log)(
                "braking",
                json!({"position": ship["position"], "speed": ship["speed"], "velocity": ship["velocity"], "brake": flight["brake"], "forward": flight["forward"]}),
            );
            if flight["brake"].as_f64().is_none_or(|brake| brake < 0.9) {
                // The pilot's own key already let go of the brake.
                return Err(End::Taken("The pilot is flying.".to_owned()));
            }
            if steering(&flight) || !flight["guided"]["flight"].is_null() {
                break Err(End::Taken("The pilot is flying.".to_owned()));
            }
            if ship["speed"].as_f64().is_some_and(|speed| speed < 5.) {
                break Ok(());
            }
            thread::sleep(self.pace);
        };
        // Sent directly, since the held key must be released even after a cancelled run.
        let released = (self.send)("set_flight_input", brake_input(0));
        result?;
        released.map(|_| ()).map_err(End::Lost)
    }

    /// The direction of the nearest surface in sight, and the space before its 10 km line.
    fn nearest(&mut self) -> Step<(Point, f64)> {
        let survey = self.survey()?;
        let (toward, range) = survey
            .looks
            .iter()
            .filter_map(|look| Some((look.direction, look.distance?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(|| End::Unsafe("No structure was found within 50 km.".to_owned()))?;
        self.note(format!("Nearest structure · {:.1} km", range / 1000.));
        Ok((toward, range - KEEP_CLEAR))
    }

    /// Flies a leg close to the wanted direction, replanning when it is obstructed.
    fn travel(&mut self, wanted: Point, length: f64, spread: f64) -> Step<bool> {
        for attempt in 0..3 {
            let Some(to) = self.choose_leg(wanted, length, spread)? else {
                self.note("No clear leg in that direction.");
                return Ok(false);
            };
            (self.log)(
                "leg",
                json!({"to": to, "length": length, "attempt": attempt}),
            );
            match self.fly_leg(to) {
                Err(End::Blocked(reason)) => {
                    self.note(format!("{reason} Looking for another way."));
                    self.settle()?;
                }
                result => {
                    result?;
                    self.settle()?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Casts from a settled ship, keeping a failed cast distinct from the pilot stepping in.
    fn cast_or_yield(&self, target: &CastTarget, lane: Lane) -> Step<Result<(), String>> {
        let failure = match self.path.cast(self.send, target, true, lane) {
            Ok(result) if result["arrival"]["outcome"] == "arrived" => return Ok(Ok(())),
            Ok(result) => {
                let text = result["arrival"]["text"]
                    .as_str()
                    .unwrap_or("unknown landing");
                return Err(lost(format!("The cast ended away from its aim · {text}")));
            }
            Err(reason) => reason,
        };
        self.uncancelled()?;
        if failure == CAST_STOPPED || failure == PLOT_CHANGED {
            return Err(End::Taken(failure));
        }
        let status = self.read("get_cast_status", json!({}))?;
        if status["charging"] == true {
            return Err(lost(failure));
        }
        if status["plotted"] == true {
            self.order("cast_abort", json!({}))?;
        }
        Ok(Err(failure))
    }

    /// Waits out the time the cast drive needs after a landing, when nothing is castable.
    fn await_drive(&self) -> Step<()> {
        let map = self.read("get_map_info", json!({}))?;
        let body = map["celestials"]
            .as_array()
            .and_then(|bodies| bodies.iter().find(|body| body["kind"] == "planet"))
            .ok_or_else(|| lost("The system map is unavailable."))?;
        let until = Instant::now() + SETTLE_TIMEOUT;
        while Instant::now() < until {
            self.uncancelled()?;
            self.watch_hull()?;
            self.pilots_cast(&self.read("get_cast_status", json!({}))?)?;
            let quote = self.read("get_cast_quote", json!({"target_id": body["item_id"]}))?;
            let waiting = ["settle_left_s", "cooldown_s"]
                .iter()
                .any(|key| quote[*key].as_f64().is_some_and(|left| left > 0.));
            if !waiting {
                return Ok(());
            }
            thread::sleep(self.pace);
        }
        Err(lost("The cast drive did not become ready."))
    }

    /// Gets away from an attack, then casts Home without stopping.
    fn flee(&mut self, home: Point, reason: &str) -> Step<()> {
        self.fleeing.set(true);
        self.note(format!("{reason} Escaping."));
        self.dash()?;
        if self.stays && self.calm() {
            self.fleeing.set(false);
            self.settle()?;
            return Ok(());
        }
        self.leave(home)?;
        Err(End::Unsafe(format!("{reason} Returned Home.")))
    }

    /// Leaps away, or stops for the cast when no Leap is possible.
    fn dash(&mut self) -> Step<()> {
        // Now this only looks after the repairer.
        let _ = self.watch_hull();
        match self.leap_away() {
            Err(End::Taken(reason)) => return Err(End::Taken(reason)),
            Err(End::Lost(reason) | End::Blocked(reason) | End::Unsafe(reason)) => {
                self.note(format!("No escape Leap · {reason}"));
                // End any guided flight, since a cast cannot be plotted over it.
                self.order("stop", json!({}))?;
            }
            Err(End::Attacked(_)) | Ok(()) => {}
        }
        Ok(())
    }

    /// Leaps away because the pilot asked. Stays there when nothing follows, and otherwise casts
    /// Home, or to a planet or moon when there is no Home in this system.
    fn break_away(&mut self, home: Option<Point>) -> Step<&'static str> {
        self.fleeing.set(true);
        self.note("Fleeing at the pilot's request.");
        self.dash()?;
        self.path.set_phase("Checking for pursuers");
        if !self.pursued() {
            self.fleeing.set(false);
            match self.brake() {
                Err(End::Attacked(_)) => self.fleeing.set(true),
                end => {
                    end?;
                    self.note("Nobody followed.");
                    return Ok("Clear. Nobody followed, so the ship stayed here.");
                }
            }
        }
        self.note("Still in danger.");
        match home {
            Some(home) => self.leave(home)?,
            None => {
                self.await_drive()?;
                self.bail()?;
            }
        }
        Ok("Back at Home.")
    }

    /// Whether hostiles are near, hold a lock or still do damage. Unreadable counts as danger.
    fn pursued(&self) -> bool {
        let damage = || {
            (self.send)("get_vitals", json!({}))
                .ok()
                .and_then(|vitals| vitals["hull_damage"].as_f64())
        };
        let before = damage();
        (self.wait)(Duration::from_secs(1));
        let hurting = before
            .zip(damage())
            .is_none_or(|(before, now)| now > before + 0.01);
        // Not confirmed live yet, so a missing answer leaves the decision to the distance.
        let locked = (self.send)("list_targets", json!({})).is_ok_and(|targets| {
            ["targeted_by", "attacking_me"].iter().any(|key| {
                targets[*key]
                    .as_array()
                    .is_some_and(|ships| !ships.is_empty())
            })
        });
        let near = ship_position(self.send)
            .and_then(|here| Traffic::scan(self.send, here, here, KEEP_CLEAR))
            .map_or(true, |traffic| traffic.crowded());
        hurting || locked || near
    }

    /// Whether the hull is whole and every hostile is far away, so there is no need to leave.
    fn calm(&self) -> bool {
        let whole = (self.send)("get_vitals", json!({}))
            .is_ok_and(|vitals| vitals["hull_damage"].as_f64() == Some(0.));
        let far = ship_position(self.send)
            .and_then(|here| Traffic::scan(self.send, here, here, KEEP_CLEAR))
            .is_ok_and(|traffic| !traffic.crowded());
        whole && far && !self.hurt.get()
    }

    /// A long Leap along a clear line that does not lead toward the hostiles.
    fn leap_away(&mut self) -> Step<()> {
        self.path.set_phase("Leaping away");
        let module = self.leap().ok_or_else(|| lost("Leap is not ready."))?;
        let survey = self.survey()?;
        let here = survey.position;
        let forward = vector(&self.read("get_flight_input", json!({}))?["forward"])
            .and_then(unit)
            .ok_or_else(|| lost("The ship's heading is unavailable."))?;
        let hostiles = Traffic::scan(self.send, here, here, ESCAPE_RANGE)
            .map(|traffic| traffic.bearings())
            .unwrap_or_default();
        // Without the list of structures, stay within what the scan can see.
        let known = self.contacts().ok();
        let (hold, range) = match known {
            Some(_) => (ESCAPE_HOLD, ESCAPE_RANGE),
            None => leap_holds()
                .next()
                .map(|hold| (hold, leap_room(hold)))
                .ok_or_else(|| lost("No Leap fits."))?,
        };
        let structures = known.unwrap_or_default();
        let gap = |to: Point| {
            structures
                .iter()
                .map(|&point| segment_gap(point, here, to))
                .fold(f64::INFINITY, f64::min)
        };
        let margin = KEEP_CLEAR.min(gap(here) - 1.);
        let to = |look: &Look| add(here, scale(look.direction, range));
        let clear: Vec<_> = survey
            .looks
            .iter()
            .filter(|look| look.distance.is_none() && gap(to(look)) >= margin)
            .collect();
        // At least 60 degrees from every hostile, or 30 when nothing better is open. The way with
        // the shortest turn comes first.
        let choice = [0.5, 0.866]
            .iter()
            .find_map(|&limit| {
                clear
                    .iter()
                    .filter(|look| {
                        hostiles
                            .iter()
                            .all(|&way| dot(way, look.direction) <= limit)
                    })
                    .max_by(|a, b| dot(a.direction, forward).total_cmp(&dot(b.direction, forward)))
            })
            .ok_or_else(|| lost("No clear way was found."))?;
        let to = to(choice);
        (self.log)(
            "escape",
            json!({"to": to, "hold_ms": hold, "hostiles": hostiles.len()}),
        );
        self.turn_to(to, 0.995)?;

        let steered = Cell::new(false);
        let began = Cell::new(None::<Instant>);
        let keep = || {
            let pressed = began.get().unwrap_or_else(Instant::now);
            began.set(Some(pressed));
            if pressed.elapsed() > self.grip
                && ship_speed(self.send).is_some_and(|speed| speed < NOT_LEAPING)
            {
                // The press was accepted without starting Leap. Letting go leads to another.
                began.set(None);
                return false;
            }
            let (Ok(flight), Ok(scan)) = (
                (self.send)("get_flight_input", json!({})),
                (self.send)(
                    "look_around",
                    json!({"directions": "six", "reach": 50_000, "width": 300.}),
                ),
            ) else {
                return false;
            };
            steered.set(steering(&flight));
            let ahead = vector(&flight["forward"]).and_then(unit).and_then(|nose| {
                looks(&scan)?
                    .into_iter()
                    .find(|look| dot(look.direction, nose) >= 0.995)
            });
            !steered.get()
                && ahead.is_some_and(|look| look.distance.is_none_or(|gap| gap > ESCAPE_SIGHT))
        };
        if !keep() {
            return Err(if steered.get() {
                End::Taken("The pilot is flying.".to_owned())
            } else {
                lost("The way ahead is not clear.")
            });
        }
        began.set(None);
        let started = Instant::now();
        let held = self.watched_hold(&module, hold, &keep);
        self.uncancelled()?;
        let misfired = held.as_ref().is_err_and(|reason| reason == LEAP_MISFIRE);
        if misfired
            && !steered.get()
            && ship_speed(self.send).is_none_or(|speed| speed < NOT_LEAPING)
        {
            return Err(lost("Leap did not engage."));
        }
        if steered.get() {
            return Err(End::Taken("The pilot is flying.".to_owned()));
        }
        // A Leap that went off early still moved the ship, and the cast Home comes next.
        if let Err(reason) = held
            && !misfired
        {
            return Err(End::Lost(reason));
        }
        self.note(format!(
            "Leapt away for {:.0} s.",
            started.elapsed().as_secs_f64()
        ));
        Ok(())
    }

    /// Returns to Home, or to a planet or moon when Home cannot be reached.
    fn leave(&mut self, home: Point) -> Step<()> {
        self.path.set_phase("Returning Home");
        // A cast can start at speed, and stopping under attack only costs time.
        if !self.fleeing.get() {
            self.settle()?;
        }
        // The pilot wants no cast for a short way Home. An escape is different: it always casts.
        let here = ship_position(self.send).map_err(End::Lost)?;
        if !self.fleeing.get() && norm(sub(home, here)) < LEAP_HOME {
            match self.leap_home(home) {
                Ok(()) => {
                    self.away = false;
                    self.note("Back at Home.");
                    return Ok(());
                }
                Err(End::Blocked(reason) | End::Unsafe(reason)) => {
                    self.note(format!("Home was not reached by Leap · {reason}"));
                }
                Err(end) => return Err(end),
            }
        }
        self.await_drive()?;
        match self.cast_or_yield(&CastTarget::Point(home), Lane::Escape)? {
            Ok(()) => {
                self.away = false;
                self.note("Back at Home.");
                return Ok(());
            }
            Err(reason) => self.note(format!("Home is unavailable · {reason}")),
        }
        self.bail()
    }

    /// Casts to the nearest planet or moon that is safe to reach.
    fn bail(&mut self) -> Step<()> {
        self.path.set_phase("Leaving for a planet or moon");
        for (target, name) in self.bail_outs()? {
            self.note(format!("Bailing out to {name}."));
            match self.cast_or_yield(&target, Lane::Escape)? {
                Ok(()) => {
                    self.away = false;
                    return Err(lost(format!("Bailed out to {name}. Home was not reached.")));
                }
                Err(reason) => self.note(reason),
            }
        }
        Err(lost("No planet or moon can be reached from here."))
    }

    /// Up to three planets or moons the ship can reach that are cool enough, nearest first.
    /// Never a sun.
    fn bail_outs(&self) -> Step<Vec<(CastTarget, String)>> {
        let map = self.read("get_map_info", json!({}))?;
        let celestials = map["celestials"]
            .as_array()
            .ok_or_else(|| lost("The system map is unavailable."))?;
        let mut choices = Vec::new();
        for body in celestials
            .iter()
            .filter(|body| body["kind"] == "planet" || body["kind"] == "moon")
        {
            let Some(id) = body["item_id"].as_u64() else {
                continue;
            };
            let Ok(quote) = (self.send)("get_cast_quote", json!({"target_id": id})) else {
                continue;
            };
            let safe = quote["castable"] == true
                && quote["break_warning"] != true
                && !quote["warning"].is_string()
                && quote["arrival"]
                    .as_f64()
                    .is_some_and(|chance| chance >= 0.9);
            if safe && let Some(distance) = quote["distance"].as_f64() {
                let name = body["name"].as_str().unwrap_or("planet").to_owned();
                choices.push((distance, id, name));
            }
        }
        choices.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(choices
            .into_iter()
            .filter(|(_, id, _)| {
                site_temperature(self.send, &json!(id)).is_some_and(|kelvin| kelvin < MAX_KELVIN)
            })
            .map(|(distance, id, name)| (CastTarget::Site(id.to_string(), Some(distance)), name))
            .take(3)
            .collect())
    }

    /// The structures and ships around, by position. Read afresh each time, since they can move.
    fn contacts(&self) -> Step<Vec<Point>> {
        let scan = self.read(
            "list_nearby",
            json!({"category_ids": [6], "distance": 200_000}),
        )?;
        let objects = scan["objects"]
            .as_array()
            .filter(|_| scan["truncated"] != true)
            .ok_or_else(|| lost("The nearby structures cannot all be listed."))?;
        let here = ship_position(self.send).map_err(End::Lost)?;
        let mut contacts = Vec::new();
        for object in objects {
            let id = object["ball_id"]
                .as_str()
                .ok_or_else(|| lost("A nearby structure has no ID."))?;
            let bearing = self.read("get_direction", json!({"ball_id": id}))?;
            let (Some(direction), Some(range)) = (
                vector(&bearing["direction"]).and_then(unit),
                bearing["centre_distance"].as_f64(),
            ) else {
                return Err(lost("A nearby structure has no position."));
            };
            let point = add(here, scale(direction, range));
            contacts.push(point);
        }
        Ok(contacts)
    }

    /// What to keep away from on the way to an object, from readings taken now.
    fn obstacles(&mut self, ball: &str, reach: f64) -> Step<Vec<Obstacle>> {
        let scan = self.read(
            "list_nearby",
            json!({"category_ids": [6, 11, 25], "distance": reach}),
        )?;
        let objects = scan["objects"]
            .as_array()
            .filter(|_| scan["truncated"] != true)
            .ok_or_else(|| lost("The nearby objects cannot all be listed."))?;
        let here = ship_position(self.send).map_err(End::Lost)?;
        let mut obstacles = Vec::new();
        let mut listed = vec![ball.to_owned()];
        for object in objects.iter().filter(|object| object["ball_id"] != ball) {
            let id = object["ball_id"]
                .as_str()
                .ok_or_else(|| lost("A nearby object has no ID."))?;
            let bearing = self.read("get_direction", json!({"ball_id": id}))?;
            let (Some(direction), Some(centre), Some(surface)) = (
                vector(&bearing["direction"]).and_then(unit),
                bearing["centre_distance"].as_f64(),
                bearing["distance"].as_f64(),
            ) else {
                return Err(lost("A nearby object has no position."));
            };
            let margin = if is_hostile(object) {
                TOO_NEAR + 5_000.
            } else if object["category_id"] == 25 {
                // Rocks are often close together, and nobody owns them.
                3_000.
            } else {
                KEEP_CLEAR + 1_300.
            };
            obstacles.push(Obstacle {
                centre: add(here, scale(direction, centre)),
                room: centre - surface + margin,
                eases: object["category_id"] == 6 && !is_hostile(object),
            });
            listed.push(id.to_owned());
        }
        // Large structures can be missing from the list, but the scan sees their surfaces.
        let survey = self.survey()?;
        for look in &survey.looks {
            if let Some(distance) = look.distance
                && look.ball.as_ref().is_none_or(|id| !listed.contains(id))
            {
                obstacles.push(Obstacle {
                    centre: add(survey.position, scale(look.direction, distance)),
                    room: KEEP_CLEAR + 1_300.,
                    eases: false,
                });
            }
        }
        Ok(obstacles)
    }

    /// Flies most of the way to an object on one planned route, with Leap held on each leg and no
    /// stop at a bend. Returns the number of Leaps, and whether the ship got as close as planned.
    fn cruise(&mut self, to: To<'_>) -> Step<(usize, bool)> {
        let mut leaps = 0;
        let mut arrived = false;
        let ball = match to {
            To::Object(ball, _) => ball,
            To::Point(_) => "",
        };
        // Another route follows when something ended the last one, or when it ended too far off.
        for _ in 0..4 {
            self.temperature()?;
            self.path.set_phase("Planning the route");
            // Best first. The first goal shows how far there is to go.
            let (here, goals, own) = self.goals(to)?;
            let far = norm(sub(goals[0], here));
            if far < SHORTEST_CRUISE {
                return Ok((leaps, true));
            }
            if self.leap().is_none() {
                self.note("Leap is not ready. Flying on normal thrust.");
                return Ok((leaps, false));
            }
            let traffic = Traffic::scan(self.send, here, here, KEEP_CLEAR).map_err(End::Lost)?;
            if traffic.too_near() {
                return Err(too_close(&traffic));
            }
            let mut obstacles = self.obstacles(ball, far + 80_000.)?;
            let short = far < TIMED;
            if short {
                for obstacle in &mut obstacles {
                    // Only structures have this much room to give.
                    if obstacle.eases {
                        obstacle.room -= KEEP_CLEAR + 1_300. - SHORT_CLEAR;
                    }
                }
            }
            obstacles.extend(own);
            // A stop must not be too close to anything either.
            let open = |goal: &&Point| {
                obstacles
                    .iter()
                    .all(|obstacle| norm(sub(obstacle.centre, **goal)) >= obstacle.room + 500.)
            };
            let open: Vec<_> = goals.iter().filter(open).take(6).collect();
            if open
                .iter()
                .any(|goal| norm(sub(**goal, here)) < SHORTEST_CRUISE)
            {
                return Ok((leaps, true));
            }
            let route = open
                .into_iter()
                .find_map(|&goal| plan_route(here, goal, &obstacles))
                // A bend needs more speed than a short flight has.
                .filter(|route| !short || route.len() == 1);
            let Some(route) = route else {
                self.note("No clear route was found for Leap. Flying on normal thrust.");
                return Ok((leaps, false));
            };
            (self.log)(
                "route",
                json!({"from": here, "waypoints": route, "obstacles": obstacles.len(),
                       "seconds": fly_through(here, &route).1}),
            );
            let (flown, complete) = self.fly_route(&route, ball)?;
            leaps += flown;
            arrived = complete;
        }
        if arrived {
            return Ok((leaps, true));
        }
        self.note("The route kept being blocked. Flying on normal thrust.");
        Ok((leaps, false))
    }

    /// The ship's position, the points where a cruise may end, best first, and the target itself as
    /// something to keep away from.
    fn goals(&self, to: To<'_>) -> Step<(Point, Vec<Point>, Option<Obstacle>)> {
        let (ball, gap) = match to {
            To::Object(ball, gap) => (ball, gap),
            To::Point(point) => {
                let here = ship_position(self.send).map_err(End::Lost)?;
                return Ok((here, vec![point], None));
            }
        };
        let bearing = self.read("get_direction", json!({"ball_id": ball}))?;
        let (Some(toward), Some(range), Some(centre)) = (
            vector(&bearing["direction"]).and_then(unit),
            bearing["distance"].as_f64(),
            bearing["centre_distance"].as_f64(),
        ) else {
            return Err(lost("The target's position is unavailable."));
        };
        let here = ship_position(self.send).map_err(End::Lost)?;
        let size = centre - range;
        let target = add(here, scale(toward, centre));
        if self.is_rock(ball, range)? {
            // Beside the rock and just short of it, so that stopping late does not hit it.
            let short = sub(target, scale(toward, size + gap.max(3_000.)));
            let goals = cone(toward, 90.)
                .into_iter()
                .map(|side| add(short, scale(side, size + 3_500.)))
                .collect();
            let room = size + 2_500.;
            return Ok((
                here,
                goals,
                Some(Obstacle {
                    centre: target,
                    room,
                    eases: false,
                }),
            ));
        }
        let back = scale(toward, -1.);
        let mut ways = vec![back];
        for degrees in [20., 40., 60., 80., 100., 120., 140.] {
            ways.extend(cone(back, degrees));
        }
        // A long flight stops well short. From there a short Leap goes closer.
        let (stop, room) = if range <= TIMED {
            (gap.max(1_000.) + 3_000., gap.max(1_000.) + 1_500.)
        } else {
            (gap.max(KEEP_CLEAR) + 3_000., KEEP_CLEAR)
        };
        let goals = ways
            .into_iter()
            .map(|way| add(target, scale(way, size + stop)))
            .collect();
        let room = size + room;
        Ok((
            here,
            goals,
            Some(Obstacle {
                centre: target,
                room,
                eases: false,
            }),
        ))
    }

    /// Flies to a nearby Home by Leap and comes to rest there.
    fn leap_home(&mut self, home: Point) -> Step<()> {
        self.settle()?;
        self.cruise(To::Point(home))?;
        self.close_in(To::Point(home))?;
        self.settle()
    }

    fn is_rock(&self, ball: &str, range: f64) -> Step<bool> {
        let scan = self.read(
            "list_nearby",
            json!({"category_ids": [25], "distance": range + 10_000.}),
        )?;
        Ok(scan["objects"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["ball_id"] == ball)))
    }

    /// Flies the legs of a route. Returns the number of Leaps, and whether it was flown to its end.
    fn fly_route(&mut self, route: &[Point], ball: &str) -> Step<(usize, bool)> {
        let start = ship_position(self.send).map_err(End::Lost)?;
        let began = Instant::now();
        let mut leaps = 0;
        let mut complete = true;
        for (index, &waypoint) in route.iter().enumerate() {
            let last = index + 1 == route.len();
            let rest = if last { FLIP_STOP } else { COAST };
            let (position, velocity) = self.motion()?;
            let Some(course) = unit(sub(waypoint, add(position, scale(velocity, COAST)))) else {
                break;
            };
            // Far away, so that the bearing barely changes while the ship moves.
            let far = add(position, scale(course, 2_000_000.));
            if index == 0 {
                self.aim(far)?;
            } else {
                self.path.set_phase("Turning at speed");
                self.turn_to(far, 0.9995)?;
            }
            let Some(module) = self.leap() else {
                complete = false;
                break;
            };
            self.path.set_phase("Leaping");
            let watch = LegWatch::default();
            let length = norm(sub(waypoint, position));
            // Only from rest. The table already includes the way the ship drifts while it stops.
            let timed = (last && index == 0 && length < TIMED)
                .then(|| leap_holds().find(|&hold| leap_covers(hold) <= length))
                .flatten();
            (self.log)(
                "leap",
                json!({"to": waypoint, "leg": index + 1, "of": route.len(), "hold_ms": timed}),
            );
            let keep = || match timed {
                Some(_) => self.keep_steady(&watch),
                None => self.keep_leaping(&watch, waypoint, course, rest, ball),
            };
            if timed.is_some() && !self.open_ahead(course, length + 3_000.)? {
                self.note("The way ahead is not clear for a short Leap.");
                complete = false;
                break;
            }
            // Look once before committing.
            if !keep() {
                watch.check()?;
                if watch.done.get() {
                    continue;
                }
                self.note("The way ahead is not clear. Stopping to plan again.");
                complete = false;
                break;
            }
            watch.began.set(None);
            let limit = timed.unwrap_or(((length / 5_000. + 6.) * 1_000.) as u64);
            let held = self.watched_hold(&module, limit * u64::from(self.hurry), &keep);
            if timed.is_some() && held.is_ok() && !watch.steered.get() {
                watch.done.set(true);
            }
            leaps += 1;
            self.uncancelled()?;
            watch.check()?;
            if let Err(reason) = held
                && reason != LEAP_MISFIRE
            {
                let _ = self.brake();
                return Err(End::Lost(reason));
            }
            if !watch.done.get() {
                // Live, the game drops a held Leap now and then while nobody touches the controls.
                self.note(if watch.off.get() {
                    "Leap went off early. Stopping to plan again."
                } else {
                    "The leg was cut short. Stopping to plan again."
                });
                complete = false;
                break;
            }
        }
        self.path.set_phase("Braking");
        self.flip_brake()?;
        self.settle()?;
        let there = ship_position(self.send).map_err(End::Lost)?;
        let miss = route.last().map_or(0., |&goal| norm(sub(goal, there)));
        self.note(format!(
            "{leaps} Leap{} · {:.1} km in {:.0} s, {:.1} km from the planned stop.",
            if leaps == 1 { "" } else { "s" },
            norm(sub(there, start)) / 1000.,
            began.elapsed().as_secs_f64(),
            miss / 1000.
        ));
        Ok((leaps, complete))
    }

    fn motion(&self) -> Step<(Point, Point)> {
        let ship = self.read("get_ship_state", json!({}))?;
        vector(&ship["position"])
            .zip(vector(&ship["velocity"]))
            .ok_or_else(|| lost("The ship's motion is unavailable."))
    }

    /// For a short, timed Leap: only the pilot ends it early.
    fn keep_steady(&self, watch: &LegWatch) -> bool {
        let steered =
            (self.send)("get_flight_input", json!({})).is_ok_and(|flight| steering(&flight));
        watch.steered.set(steered);
        !steered
    }

    /// Whether nothing is within a distance along the course the nose is on.
    fn open_ahead(&self, course: Point, needed: f64) -> Step<bool> {
        let scan = self.read(
            "look_around",
            json!({"directions": "six", "reach": SIGHT, "width": 270.}),
        )?;
        Ok(looks(&scan)
            .and_then(|looks| {
                looks
                    .into_iter()
                    .find(|look| dot(look.direction, course) >= 0.995)
            })
            .is_some_and(|look| look.distance.is_none_or(|gap| gap > needed)))
    }

    /// Whether to go on holding Leap: until the ship would come to rest at the waypoint, unless
    /// something is ahead, the hull is hit or the pilot steers.
    fn keep_leaping(
        &self,
        watch: &LegWatch,
        waypoint: Point,
        course: Point,
        rest: f64,
        ball: &str,
    ) -> bool {
        let (Ok(flight), Ok(scan)) = (
            (self.send)("get_flight_input", json!({})),
            (self.send)(
                "look_around",
                json!({"directions": "six", "reach": SIGHT, "width": 270.}),
            ),
        ) else {
            watch.blocked.set(true);
            return false;
        };
        if steering(&flight) {
            watch.steered.set(true);
            return false;
        }
        // Only read here. Sending an order, such as for the repairer, would wait for the held Leap.
        let damage =
            (self.send)("get_vitals", json!({})).map(|vitals| vitals["hull_damage"].as_f64());
        if let Ok(Some(damage)) = damage
            && damage > self.damage.get() + 0.01
        {
            self.hurt.set(true);
            *watch.hurt.borrow_mut() = Some("The hull is taking damage.".to_owned());
            return false;
        }
        // Read last, since the moment to let go depends on it.
        let read = Instant::now();
        let Ok((position, velocity)) = self.motion() else {
            watch.blocked.set(true);
            return false;
        };
        let speed = norm(velocity);
        (self.log)(
            "cruise",
            json!({"position": position, "velocity": velocity, "speed": speed, "forward": flight["forward"]}),
        );
        let began = watch.began.get().unwrap_or(read);
        watch.began.set(Some(began));
        // Leap needs a moment to take hold. After that the speed along the leg only grows.
        if began.elapsed() > self.grip {
            if speed < NOT_LEAPING {
                // It never engaged. Letting go here leads to one more press.
                watch.began.set(None);
                return false;
            }
            let along = dot(velocity, course);
            let first = watch.first.get().unwrap_or(along);
            watch.first.set(Some(first));
            watch.best.set(watch.best.get().max(along));
            if along < 0.95 * watch.best.get() {
                // A Leap that never sped the ship up did not engage, so nobody let go of it.
                watch.off.set(watch.best.get() > 1.05 * first);
                return false;
            }
        }
        let nose = vector(&flight["forward"]).and_then(unit).unwrap_or(course);
        let ahead = looks(&scan).and_then(|looks| {
            looks
                .into_iter()
                .find(|look| dot(look.direction, nose) >= 0.995)
        });
        let stopping = (FLIP_STOP + 1.) * speed + 5_000.;
        let open = ahead.is_some_and(|look| {
            // The route already ends short of the target.
            let needed = if look.ball.as_deref() == Some(ball) {
                FLIP_STOP * speed + 2_000.
            } else {
                // Something beyond the planned stop is no reason to stop short of it.
                let planned = norm(sub(waypoint, position)) + 3_000.;
                stopping.min(planned.max(FLIP_STOP * speed + 2_000.))
            };
            look.distance.is_none_or(|gap| gap > needed)
        });
        if !open {
            (self.log)("ahead", json!({"looks": scan["looks"], "needed": stopping}));
            watch.blocked.set(true);
            return false;
        }
        let left = dot(sub(waypoint, add(position, scale(velocity, rest))), course);
        let closing = speed + rest * (TOP_SPEED - speed).max(0.) / RISE;
        let wait = left / closing - RELEASE_LAG;
        if wait < 0.8 {
            // The next reading would come too late, so wait out the rest here.
            let wait = Duration::from_secs_f64(wait.max(0.)).saturating_sub(read.elapsed());
            (self.wait)(wait);
            watch.done.set(true);
            return false;
        }
        true
    }

    /// Circles the structures near the ship    /// Circles the structures near the ship in long hops that never come within the margin.
    fn circuit(&mut self) -> Step<()> {
        self.path.set_phase("Mapping the structures");
        let first = self.contacts()?;
        if first.is_empty() {
            return Err(End::Unsafe("No structures are nearby.".to_owned()));
        }
        let centre = scale(
            first.iter().fold([0.; 3], |sum, &point| add(sum, point)),
            1. / first.len() as f64,
        );
        let start = ship_position(self.send).map_err(End::Lost)?;
        let spread = first
            .iter()
            .map(|&point| norm(sub(point, centre)))
            .fold(0., f64::max);
        let radius = spread + KEEP_CLEAR + 3_000.;
        self.note(format!(
            "{} structures within {:.0} km of their centre.",
            first.len(),
            spread / 1000.
        ));
        let out = unit(sub(start, centre)).ok_or_else(|| lost("No circuit was found."))?;
        let basis = if out[1].abs() < 0.8 {
            [0., 1., 0.]
        } else {
            [1., 0., 0.]
        };
        let side = unit(cross(out, basis)).ok_or_else(|| lost("No circuit was found."))?;
        let angle = |point: Point| {
            let from = sub(point, centre);
            dot(from, side).atan2(dot(from, out))
        };

        let mut swept: f64 = 0.;
        let mut hops = 0;
        let mut closest = f64::INFINITY;
        while swept < std::f64::consts::TAU && hops < MOST_HOPS {
            self.temperature()?;
            self.path.set_phase("Planning the next hop");
            let contacts = self.contacts()?;
            let gap = |from: Point, to: Point| {
                contacts
                    .iter()
                    .map(|&point| segment_gap(point, from, to))
                    .fold(f64::INFINITY, f64::min)
            };
            let here = ship_position(self.send).map_err(End::Lost)?;
            let bearing = angle(here);
            // Leave room for a structure's hull and for a nose up to 1.8 degrees off course.
            let margin = (KEEP_CLEAR + 1_300.).min(gap(here, here) - 1.);
            let plan = HOPS.iter().find_map(|ahead| {
                let next = bearing + ahead.to_radians();
                let aim = add(
                    centre,
                    scale(add(scale(out, next.cos()), scale(side, next.sin())), radius),
                );
                let course = unit(sub(aim, here))?;
                leap_holds()
                    .take_while(|&hold| hold >= 1_000)
                    .find_map(|hold| {
                        let room = leap_room(hold);
                        let to = add(here, scale(course, room));
                        (gap(here, to) >= margin).then_some((to, hold, room))
                    })
            });
            let Some((to, hold, room)) = plan else {
                return Err(End::Unsafe("No clear hop was found.".to_owned()));
            };
            if !self.leap_toward(to, hold, room)? {
                return Err(End::Unsafe("The next hop was not flown.".to_owned()));
            }
            let there = ship_position(self.send).map_err(End::Lost)?;
            closest = closest.min(gap(here, there));
            let turned = angle(there) - bearing;
            swept += turned.sin().atan2(turned.cos());
            hops += 1;
        }
        self.note(format!(
            "{hops} hops · {:.0}° around · nearest structure {:.1} km.",
            swept.to_degrees(),
            closest / 1000.
        ));
        if swept < std::f64::consts::TAU {
            return Err(End::Unsafe("The circuit was not completed.".to_owned()));
        }
        Ok(())
    }

    fn practice(&mut self) -> Step<()> {
        self.path.set_phase("Flying a practice leg");
        let flight = self.read("get_flight_input", json!({}))?;
        let up = vector(&flight["up"])
            .and_then(unit)
            .ok_or_else(|| lost("The ship's heading is unavailable."))?;
        // Leave sideways, so the run shows whether the reported heading follows the ship.
        if self.travel(up, PRACTICE_LEG, -1.)? {
            Ok(())
        } else {
            Err(lost("No clear practice leg was found."))
        }
    }

    /// The nearest asteroid's ID, name, direction and distance.
    fn asteroid(&self) -> Step<(String, String, f64)> {
        let scan = self.read(
            "list_nearby",
            json!({"category_ids": [25], "distance": PROSPECT}),
        )?;
        let mut rocks: Vec<_> = scan["objects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| Some((row["distance"].as_f64()?, row)))
            .collect();
        // The chosen kind comes first, then the nearest.
        let other = |rock: &Value| {
            self.wanted
                .as_deref()
                .is_some_and(|name| rock["type_name"] != name)
        };
        rocks.sort_by(|a, b| other(a.1).cmp(&other(b.1)).then(a.0.total_cmp(&b.0)));
        let here = ship_position(self.send).map_err(End::Lost)?;
        let hostiles = Traffic::scan(self.send, here, here, PROSPECT)
            .map_err(End::Lost)?
            .centres();
        let kinds = crate::survey::count(scan["objects"].as_array().map_or(&[], Vec::as_slice));
        (self.log)("rocks", json!({"kinds": kinds, "hostiles": hostiles.len()}));
        for (_, rock) in rocks.into_iter().take(10) {
            let id = rock["ball_id"]
                .as_str()
                .ok_or_else(|| lost("The asteroid has no ID."))?;
            let bearing = self.read("get_direction", json!({"ball_id": id}))?;
            let (Some(direction), Some(range), Some(centre)) = (
                vector(&bearing["direction"]).and_then(unit),
                bearing["distance"].as_f64(),
                bearing["centre_distance"].as_f64(),
            ) else {
                return Err(lost("The asteroid has no bearing."));
            };
            let place = add(here, scale(direction, centre));
            if hostiles
                .iter()
                .all(|&hostile| norm(sub(hostile, place)) > TOO_NEAR + 5_000.)
            {
                let name = rock["type_name"].as_str().unwrap_or("Asteroid").to_owned();
                return Ok((id.to_owned(), name, range));
            }
        }
        Err(End::Unsafe(
            "No asteroid was found away from hostiles.".to_owned(),
        ))
    }

    /// Flies to the nearest asteroid and mines it for a while.
    fn mine(&mut self) -> Step<()> {
        let (id, name, range) = self.asteroid()?;
        if let Some(wanted) = self.wanted.as_ref().filter(|wanted| **wanted != name) {
            self.note(format!("No {wanted} can be reached safely. Taking {name}."));
        }
        self.note(format!(
            "Nearest asteroid · {name} at {:.1} km",
            range / 1000.
        ));
        let rock = To::Object(&id, MINING_GAP);
        self.cruise(rock)?;
        let bearing = self.read("get_direction", json!({"ball_id": id}))?;
        let range = bearing["distance"]
            .as_f64()
            .ok_or_else(|| lost("The asteroid has no bearing."))?;
        if range > 40_000. {
            return Err(End::Unsafe(format!(
                "{name} is still {:.0} km away.",
                range / 1000.
            )));
        }
        self.close_in(rock)?;
        self.settle()?;
        self.dig(&id, &name)
    }

    /// Flies the last stretch on normal thrust. The game steers around what is in the way.
    fn close_in(&self, to: To<'_>) -> Step<()> {
        self.path.set_phase("Closing in");
        let order = match to {
            To::Object(ball, gap) => {
                json!({"ball_id": ball, "distance": gap, "go_around": true})
            }
            To::Point(point) => {
                let here = ship_position(self.send).map_err(End::Lost)?;
                if norm(sub(point, here)) < AT_POINT {
                    return Ok(());
                }
                let mut order = Destination::Position(point, 500.).order();
                order["go_around"] = json!(true);
                order
            }
        };
        self.order("fly_to", order)?;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(900) {
            self.temperature()?;
            self.uncancelled()?;
            self.pilots_cast(&self.read("get_cast_status", json!({}))?)?;
            let here = ship_position(self.send).map_err(End::Lost)?;
            let traffic = Traffic::scan(self.send, here, here, KEEP_CLEAR).map_err(End::Lost)?;
            if traffic.too_near() {
                return Err(too_close(&traffic));
            }
            let guided = self.read("get_flight_input", json!({}))?["guided"].take();
            // Just after the order, the game can still describe the previous flight.
            if guided["flight"].is_null() && started.elapsed() > STALE.min(self.turn) {
                let end = guided["last_end"].as_str().unwrap_or("unknown");
                return if end.starts_with("arrived") {
                    Ok(())
                } else if end.starts_with("blocked") {
                    Err(End::Unsafe(format!("The target was not reached · {end}.")))
                } else {
                    Err(End::Taken(format!("Guided flight ended · {end}.")))
                };
            }
            thread::sleep(self.pace);
        }
        Err(lost("The target was not reached in time."))
    }

    /// Mines, scoops and refines on a second thread, while this one watches the hull and pilot.
    fn dig(&mut self, id: &str, name: &str) -> Step<()> {
        self.path.set_phase("Mining");
        self.note(format!("Mining {name}."));
        self.mined = materials(self.send).map(|cargo| (name.to_owned(), cargo));
        self.mining = Mining::default();
        let mining = &self.mining;
        mining.refine_later();
        let miner = self.miner;
        let mut watched_hostiles = None::<Instant>;
        let mut last = String::new();
        let started = Instant::now();
        let (watched, mined) = thread::scope(|scope| {
            let work = scope.spawn(|| miner(mining, id));
            let watched = loop {
                if work.is_finished() {
                    break Ok(());
                }
                if started.elapsed() >= self.mining_time && !mining.finishing() {
                    mining.finish();
                }
                if started.elapsed() >= self.mining_time + FINISH_TIME {
                    break Ok(());
                }
                if let Err(end) = self.uncancelled().and_then(|()| self.temperature()) {
                    break Err(end);
                }
                if watched_hostiles.is_none_or(|at| at.elapsed() >= Duration::from_secs(10)) {
                    watched_hostiles = Some(Instant::now());
                    if let Ok(traffic) = ship_position(self.send)
                        .and_then(|here| Traffic::scan(self.send, here, here, 70_000.))
                        && let Some((kind, range)) = traffic.nearest()
                    {
                        (self.log)(
                            "hostile",
                            json!({"nearest": kind, "distance": range, "count": traffic.centres().len()}),
                        );
                    }
                }
                let latest = mining.latest();
                if latest != last && !latest.is_empty() {
                    self.note(latest.clone());
                    last = latest;
                }
                thread::sleep(self.pace);
            };
            mining.cancel();
            let mined = work
                .join()
                .unwrap_or_else(|_| Err("Mining failed.".to_owned()));
            (watched, mined)
        });
        watched?;
        match mined {
            Ok(text) => {
                self.note(text);
                Ok(())
            }
            Err(reason) if reason.contains("Hostile") => Err(End::Attacked(reason)),
            Err(reason) => Err(End::Unsafe(reason)),
        }
    }

    fn sortie(&mut self, exercise: Exercise, site: &CastTarget) -> Step<()> {
        self.path.set_phase("Casting to the training site");
        match self.cast_or_yield(site, Lane::Hold)? {
            Ok(()) => {}
            Err(reason) => return Err(lost(reason)),
        }
        self.away = true;
        self.path.set_phase("Checking the training site");
        self.temperature()?;
        let here = ship_position(self.send).map_err(End::Lost)?;
        let traffic = Traffic::scan(self.send, here, here, KEEP_CLEAR).map_err(End::Lost)?;
        if let Some((kind, range)) = traffic.nearest() {
            (self.log)(
                "hostile",
                json!({"nearest": kind, "distance": range, "count": traffic.centres().len()}),
            );
        }
        if traffic.too_near() {
            return Err(too_close(&traffic));
        }
        self.await_drive()?;
        match self.bail_outs()?.first() {
            Some((_, name)) => self.note(format!("Bail-out from here · {name}")),
            None => {
                return Err(End::Unsafe(
                    "No planet or moon can be reached from here.".to_owned(),
                ));
            }
        }

        if exercise == Exercise::Mine {
            return self.mine();
        }

        self.path.set_phase("Approaching the structure");
        let (mut toward, mut space) = self.nearest()?;
        for _ in 0..6 {
            // Close enough once the ship is within 15 km of the structure. The ship drifts while it
            // turns, so plan with a little room to spare.
            if space < 5_000. || !self.boost(toward, space - 2_000., space - 500., 0.99)? {
                break;
            }
            self.temperature()?;
            self.path.set_phase("Approaching the structure");
            (toward, space) = self.nearest()?;
        }
        let mut length = APPROACH_LEG.min(space - 2_000.);
        let mut arrived = length < 3_000.;
        while !arrived && length >= 1_000. {
            arrived = self.travel(toward, length, 0.99)?;
            length -= 5_000.;
        }
        if !arrived {
            return Err(End::Unsafe("No clear approach was found.".to_owned()));
        }
        if exercise == Exercise::Loop {
            self.path.set_phase("Flying the loop");
            let basis = if toward[1].abs() < 0.8 {
                [0., 1., 0.]
            } else {
                [1., 0., 0.]
            };
            let side = unit(cross(toward, basis)).ok_or_else(|| lost("No loop was found."))?;
            let up = cross(toward, side);
            let mut flown = 0;
            for wanted in [side, up, scale(side, -1.), scale(up, -1.)] {
                self.temperature()?;
                let leapt = self.boost(wanted, LOOP_LEG, f64::INFINITY, 0.8)?;
                self.path.set_phase("Flying the loop");
                flown += u32::from(leapt || self.travel(wanted, LOOP_LEG, 0.8)?);
            }
            self.note(format!("{flown} of 4 loop legs flown."));
            if flown == 0 {
                return Err(End::Unsafe("No clear loop was found.".to_owned()));
            }
        }
        Ok(())
    }

    /// Runs an exercise and returns a closing message for the pilot.
    fn run(
        &mut self,
        exercise: Exercise,
        site: Option<&CastTarget>,
        home: Option<Point>,
    ) -> String {
        let mut result = match (exercise, site, home) {
            (Exercise::Practice, ..) => self.practice(),
            (Exercise::Circuit, _, Some(_)) => {
                // If something goes wrong, leave the area by casting.
                self.away = true;
                let flown = self.circuit();
                self.away = flown.is_err();
                flown
            }
            (_, Some(site), Some(_)) => self.sortie(exercise, site),
            _ => Err(lost("Choose a training site and set Home first.")),
        };
        if let (true, Some(home)) = (self.away, home) {
            match result {
                Ok(()) => result = self.leave(home),
                Err(End::Unsafe(reason) | End::Blocked(reason)) => {
                    self.note(format!("{reason} Leaving."));
                    result = self
                        .leave(home)
                        .and_then(|()| Err(End::Unsafe(format!("{reason} Returned Home."))));
                }
                _ => {}
            }
        }
        if let (true, Some(home), Err(End::Attacked(reason))) = (self.away, home, &result) {
            let reason = reason.clone();
            // Once per trip, go on mining when the hostiles are left behind and did no harm.
            self.stays = exercise == Exercise::Mine;
            result = self.flee(home, &reason);
            self.stays = false;
            if result.is_ok() {
                self.note("The hostiles are far away and did no damage. Staying.");
                result = match self.mine() {
                    Ok(()) => self.leave(home),
                    Err(End::Attacked(reason)) => self.flee(home, &reason),
                    Err(End::Unsafe(reason) | End::Blocked(reason)) => self
                        .leave(home)
                        .and_then(|()| Err(End::Unsafe(format!("{reason} Returned Home.")))),
                    Err(end) => Err(end),
                };
            }
        }
        if matches!(result, Err(End::Taken(_))) && self.repairer.borrow().is_some() {
            self.note("The hull repairer is still on.");
        } else {
            self.finish_repair();
        }
        if exercise == Exercise::Mine && !self.away && !matches!(result, Err(End::Taken(_))) {
            self.path.set_phase("Refining at Home");
            self.note(
                match (self.refiner)(&self.mining, &|| self.path.cancelled(), &|text| {
                    self.note(text);
                }) {
                    Ok(text) => text,
                    Err(reason) => format!("Refining stopped · {reason}"),
                },
            );
            if let (Some((rock, before)), Some(after)) = (self.mined.take(), materials(self.send)) {
                let (ore, gained): (BTreeMap<_, _>, BTreeMap<_, _>) = after
                    .into_iter()
                    .map(|(name, amount)| {
                        let more = amount - before.get(&name).unwrap_or(&0.);
                        (name, more)
                    })
                    .filter(|(_, more)| *more > 1.)
                    .partition(|(name, _)| raw(name));
                (self.log)(
                    "yield",
                    json!({"rock": rock, "materials": gained, "ore_left": ore.values().sum::<f64>()}),
                );
            }
        }
        if let Some(gap) = self.closest {
            self.note(format!("Closest surface seen · {:.1} km", gap / 1000.));
        }
        match result {
            Ok(()) => "Exercise complete.".to_owned(),
            Err(End::Taken(reason)) => format!("{reason} You have control."),
            Err(End::Unsafe(reason) | End::Attacked(reason)) if !self.away => {
                format!("Exercise ended early · {reason}")
            }
            Err(
                End::Lost(reason)
                | End::Blocked(reason)
                | End::Unsafe(reason)
                | End::Attacked(reason),
            ) if self.fleeing.get() => {
                // Keep the speed, since a hostile may be close.
                format!("{reason} The ship was not stopped. You have control.")
            }
            Err(
                End::Lost(reason)
                | End::Blocked(reason)
                | End::Unsafe(reason)
                | End::Attacked(reason),
            ) => {
                let stopped = self.order("stop", json!({})).is_ok();
                let stop = if stopped {
                    "Stop was sent."
                } else {
                    "Stop was unconfirmed. Stop the ship in-game."
                };
                format!("{reason} {stop} You have control.")
            }
        }
    }
}

fn raw(name: &str) -> bool {
    name.to_ascii_lowercase()
        .split_whitespace()
        .any(|part| ["ore", "chunk", "chunks", "regolith"].contains(&part))
}

/// Ore and refined materials in the cargo by name, in kg. Fuel and counted items are left out.
fn materials(send: Send) -> Option<HashMap<String, f64>> {
    let cargo = send("list_cargo", json!({})).ok()?;
    let mut held = HashMap::new();
    for item in cargo["items"].as_array()? {
        if let Some(name) = item["type_name"].as_str()
            && item["unit"] == "kg"
            && item["is_fuel"] != true
        {
            *held.entry(name.to_owned()).or_insert(0.) += item["quantity"].as_f64().unwrap_or(0.);
        }
    }
    Some(held)
}

/// What a trip brought and met, gathered from its log.
#[derive(Default, Clone, Debug, PartialEq, serde::Serialize)]
struct Summary {
    seconds: f64,
    rock: Option<String>,
    /// Refined materials in kg, or None if the trip did not get as far as counting them.
    gained: Option<BTreeMap<String, f64>>,
    ore_left: f64,
    hostiles: BTreeSet<String>,
    most: u64,
    nearest: Option<f64>,
    damage: f64,
}

impl Summary {
    fn add(&mut self, kind: &str, data: &Value) {
        match kind {
            "hostile" => {
                self.hostiles
                    .extend(data["nearest"].as_str().map(str::to_owned));
                self.most = self.most.max(data["count"].as_u64().unwrap_or(1));
                if let Some(range) = data["distance"].as_f64() {
                    self.nearest = Some(self.nearest.map_or(range, |near| near.min(range)));
                }
            }
            "hull" => self.damage = self.damage.max(data["damage"].as_f64().unwrap_or(0.)),
            "yield" => {
                self.rock = data["rock"].as_str().map(str::to_owned);
                self.gained = serde_json::from_value(data["materials"].clone()).ok();
                self.ore_left = data["ore_left"].as_f64().unwrap_or(0.);
            }
            _ => {}
        }
    }
}

/// Keeps what a trip learned about its site. A failure is logged and does not end the trip.
fn remember(file: &Path, site: i64, kind: &str, data: &Value) -> Result<(), String> {
    if !["rocks", "hostile", "yield"].contains(&kind) {
        return Ok(());
    }
    let survey = crate::survey::Survey::open(file)?;
    let hostiles = |key: &str| data[key].as_i64().unwrap_or(0);
    match kind {
        "rocks" => {
            let kinds = serde_json::from_value(data["kinds"].clone()).map_err(|e| e.to_string())?;
            survey.rocks(site, &kinds)?;
            survey.danger(site, hostiles("hostiles"))
        }
        "hostile" => survey.danger(site, hostiles("count")),
        "yield" => {
            let rock = data["rock"].as_str().unwrap_or("");
            let mut names = data["materials"].as_object().into_iter().flatten();
            names.try_for_each(|(name, _)| survey.yields(rock, name))
        }
        _ => Ok(()),
    }
}

pub fn site_temperature(send: Send, id: &Value) -> Option<f64> {
    let info = send("get_map_info", json!({"item_id": id})).ok()?;
    let row = info["body"]
        .as_array()?
        .iter()
        .find(|row| row["caption"] == "Local Temperature")?;
    let text = row["text"].as_str()?.strip_suffix('K')?.replace(',', "");
    text.trim().parse().ok()
}

/// Confirms the ship and site are ready before anything moves.
fn preflight(send: Send, exercise: Exercise, site: Option<&CastTarget>) -> Result<(), String> {
    let ship = send("get_ship_state", json!({}))?;
    if ship["in_space"] != true
        || ship["berthed"] == true
        || send("get_dock_status", json!({}))?["docked"] == true
    {
        return Err("Undock before starting a training flight.".to_owned());
    }
    if ship["speed"].as_f64().is_none_or(|speed| speed >= 1.) {
        return Err("Stop the ship before starting a training flight.".to_owned());
    }
    if !send("get_flight_input", json!({}))?["guided"]["flight"].is_null() {
        return Err("Stop the current guided flight first.".to_owned());
    }
    let cast = send("get_cast_status", json!({}))?;
    if cast["charging"] == true {
        return Err("Cancel the current cast first.".to_owned());
    }
    // An idle plot can outlast its cast without the game showing it.
    if cast["plotted"] == true {
        send("cast_abort", json!({}))?;
    }
    if !exercise.casts() {
        return Ok(());
    }
    let Some(CastTarget::Site(id, _)) = site else {
        return Err("Choose a training site.".to_owned());
    };
    let kelvin =
        site_temperature(send, &json!(id)).ok_or("The map gives no temperature for this site.")?;
    if kelvin >= MAX_KELVIN {
        return Err(format!("This site is too hot · {kelvin:.0} K."));
    }
    let quote = send("get_cast_quote", json!({"target_id": id}))?;
    if quote["castable"] != true || quote["arrival"].as_f64().is_none_or(|chance| chance < 0.9) {
        return Err("The game does not expect a cast to this site to arrive.".to_owned());
    }
    match (quote["fuel_held_kg"].as_f64(), quote["fuel_kg"].as_f64()) {
        // Allow for the trip out, the trip back and a bail-out, with some to spare.
        (Some(held), Some(cost)) if held >= 5. * cost => Ok(()),
        _ => Err("There is not enough fuel for a training flight.".to_owned()),
    }
}

#[derive(Default)]
pub struct Training(Mutex<Report>);

#[derive(Default, Clone, serde::Serialize)]
pub struct Report {
    running: bool,
    outcome: Option<String>,
    summary: Option<Summary>,
    notes: Vec<String>,
    log: Option<String>,
}

impl Training {
    pub fn running(&self) -> bool {
        lock(&self.0).running
    }
}

#[tauri::command]
pub fn continuity_training_status(
    window: WebviewWindow,
    training: tauri::State<'_, Arc<Training>>,
) -> Result<Report, String> {
    if window.label() != "continuity" {
        return Err("Open Continuity to follow training.".to_owned());
    }
    Ok(lock(&training.0).clone())
}

#[tauri::command]
pub async fn continuity_start_training(
    window: WebviewWindow,
    training: tauri::State<'_, Arc<Training>>,
    flight: tauri::State<'_, Arc<FlightPath>>,
    mining: tauri::State<'_, Arc<Mining>>,
    exercise: Exercise,
    target_id: Option<String>,
    rock: Option<String>,
) -> Result<(), String> {
    if window.label() != "continuity" {
        return Err("Open Continuity to start training.".to_owned());
    }
    if mining.running() {
        return Err("Stop automatic mining before training.".to_owned());
    }
    let home_file = home::file(&window)?;
    let folder = home_file.with_file_name("training");
    let training = Arc::clone(&training);
    let flight = Arc::clone(&flight);
    {
        let mut report = lock(&training.0);
        if report.running {
            return Err("A training flight is already running.".to_owned());
        }
        *report = Report {
            running: true,
            ..Report::default()
        };
    }
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = supervise(
            &training, &flight, &home_file, &folder, exercise, target_id, rock,
        )
        .unwrap_or_else(|reason| reason);
        let mut report = lock(&training.0);
        report.outcome = Some(outcome);
        report.running = false;
    });
    Ok(())
}

/// A log for one Fly to, beside the training logs.
pub fn flight_log(folder: &Path) -> impl Fn(&str, Value) + use<> {
    let file = open_log(folder).ok().map(|(file, _)| Mutex::new(file));
    let start = Instant::now();
    move |kind: &str, data: Value| {
        if let Some(file) = &file {
            let entry = json!({"t": start.elapsed().as_secs_f64(), "kind": kind, "data": data});
            let _ = writeln!(lock(file), "{entry}");
        }
    }
}

fn open_log(folder: &Path) -> Result<(File, String), String> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let path = folder.join(format!("{time}.jsonl"));
    fs::create_dir_all(folder)
        .and_then(|()| File::create_new(&path))
        .map(|file| (file, path.display().to_string()))
        .map_err(|error| format!("Could not start the training log: {error}"))
}

fn supervise(
    training: &Training,
    path: &FlightPath,
    home_file: &Path,
    folder: &Path,
    exercise: Exercise,
    target_id: Option<String>,
    rock: Option<String>,
) -> Result<String, String> {
    let _active = path.begin()?;
    let (file, name) = open_log(folder)?;
    lock(&training.0).log = Some(name);
    let file = Mutex::new(file);
    let start = Instant::now();
    let survey_file = home_file.with_file_name("survey.db");
    let place = target_id.as_ref().filter(|_| exercise.casts());
    let place: Option<i64> = place.and_then(|id| id.parse().ok());
    let summary = Mutex::new(Summary::default());
    let log = |kind: &str, data: Value| {
        lock(&summary).add(kind, &data);
        if let Some(place) = place
            && let Err(reason) = remember(&survey_file, place, kind, &data)
        {
            let _ = writeln!(lock(&file), "{}", json!({"kind": "survey", "data": reason}));
        }
        if kind == "note"
            && let Some(text) = data.as_str()
        {
            lock(&training.0).notes.push(text.to_owned());
        }
        let entry = json!({"t": start.elapsed().as_secs_f64(), "kind": kind, "data": data});
        let _ = writeln!(lock(&file), "{entry}");
    };
    // Record every order given to the ship, with the game's answer.
    let send = |name: &str, arguments: Value| {
        let acts = matches!(
            name,
            "fly_to"
                | "stop"
                | "cast_plot"
                | "cast_commit"
                | "cast_abort"
                | "activate_module"
                | "deactivate_module"
                | "set_flight_input"
        );
        let sent = acts.then(|| arguments.clone());
        let reply = call(name, arguments);
        if let Some(arguments) = sent {
            let (ok, detail) = match &reply {
                Ok(value) => (true, value.clone()),
                Err(reason) => (false, json!(reason)),
            };
            log(
                "order",
                json!({"command": name, "arguments": arguments, "ok": ok, "reply": detail}),
            );
        }
        reply
    };
    let site = match target_id.filter(|_| exercise.casts()) {
        Some(id) => Some(crate::continuity::cast_site(&send, id)?),
        None => None,
    };
    preflight(&send, exercise, site.as_ref())?;
    let home = if exercise == Exercise::Practice {
        None
    } else {
        let ship = send("get_ship_state", json!({}))?;
        let home = home::load(home_file)?.ok_or("Set Home before this exercise.")?;
        Some(if exercise.casts() {
            // The exercise starts and ends at Home.
            home.start(&ship)?
        } else {
            home.position_in(&ship)?
        })
    };
    log(
        "start",
        json!({
            "exercise": format!("{exercise:?}"), "site": format!("{site:?}"), "home": home,
            "ship": send("get_ship_state", json!({}))?, "modules": call("list_modules", json!({})).ok(),
        }),
    );
    let mut flight = Flight::new(path, &send, &log, Duration::from_millis(500));
    flight.wanted = rock;
    let outcome = flight.run(exercise, site.as_ref(), home);
    log("outcome", json!(outcome));
    if exercise.casts() {
        let mut summary = lock(&summary).clone();
        summary.seconds = start.elapsed().as_secs_f64();
        log("summary", json!(summary));
        lock(&training.0).summary = Some(summary);
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::RefCell,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const HOME: Point = [1e12, 0., 0.];
    const SITE: Point = [2e12, 0., 0.];
    /// The structure's surface is 33 km from the landing point.
    const STRUCTURE: Point = [2e12 + 41_000., 0., 0.];
    /// A moon with nothing in the way. The nearer planet at 5e12 is behind the structure.
    const CLEAR: Point = [2e12, -4e12, 0.];
    /// An asteroid 90 km from the landing point, away from the structure.
    const ROCK: Point = [2e12, 90_000., 0.];
    const STRUCTURE_RADIUS: f64 = 8_000.;

    type Event = fn(&mut Game);
    static OVERDUE_STOPS: AtomicUsize = AtomicUsize::new(0);

    /// A small stand-in for the game. The ship moves each time its state is read.
    struct Game {
        position: Point,
        forward: Point,
        leg: Option<Point>,
        last_end: &'static str,
        plot: Option<Point>,
        charging: u32,
        legs: usize,
        steps: usize,
        orders: Vec<String>,
        kelvin: f64,
        hostile: Option<Point>,
        home_open: bool,
        heading_follows: bool,
        obstacle: Option<Point>,
        /// Changes the scene when the ship has taken this many steps.
        event: Option<(usize, Event)>,
        silent: bool,
        throttle: f64,
        /// Quotes left until the cast drive is ready again.
        settling: u32,
        turn_time: Duration,
        leap_ready: bool,
        coast: u32,
        stride: f64,
        hold: u64,
        brake: f64,
        brake_event: Option<Event>,
        stop_event: Option<Event>,
        release_time: Duration,
        /// Leap presses that the game accepts without engaging.
        misfires: u32,
        /// The pilot lets go of the first Leap while the ship is moving.
        pilot_releases: bool,
        /// The first release finds Leap off already, though it ran its full time.
        ends_itself: bool,
        release_speed: f64,
        /// Happens once the ship has rested beside the asteroid for a few readings.
        at_rock: Option<Event>,
        rested: u32,
        damage: f64,
        repairing: bool,
        repairs: Vec<bool>,
        structures: Vec<Point>,
        /// The nearest the ship has come to any structure in that list.
        passed: f64,
        /// Leap builds up speed that the ship keeps, as in the live game.
        glides: bool,
        velocity: Point,
        leaping: bool,
        /// Where Leap was let go, and how fast the ship was.
        released: Option<(Point, Point)>,
        steers: bool,
        /// Happens once the ship is faster than this.
        at_speed: Option<(f64, Event)>,
        /// Ships that hold a lock on this one.
        lockers: Vec<u64>,
    }

    impl Game {
        fn at(position: Point) -> Self {
            Self {
                position,
                forward: [0., 0., 1.],
                leg: None,
                last_end: "stopped",
                plot: None,
                charging: 0,
                legs: 0,
                steps: 0,
                orders: Vec::new(),
                kelvin: 200.,
                hostile: None,
                home_open: true,
                lockers: Vec::new(),
                heading_follows: true,
                obstacle: None,
                event: None,
                silent: false,
                throttle: 0.,
                settling: 0,
                turn_time: Duration::ZERO,
                leap_ready: false,
                coast: 0,
                stride: 0.,
                hold: 0,
                brake: 0.,
                brake_event: None,
                stop_event: None,
                release_time: Duration::ZERO,
                misfires: 0,
                pilot_releases: false,
                ends_itself: false,
                release_speed: 1_500.,
                at_rock: None,
                rested: 0,
                damage: 0.,
                repairing: false,
                repairs: Vec::new(),
                structures: Vec::new(),
                passed: f64::INFINITY,
                glides: false,
                velocity: [0.; 3],
                leaping: false,
                released: None,
                steers: false,
                at_speed: None,
            }
        }

        /// Moves a gliding ship on in time.
        fn glide(&mut self, seconds: f64) {
            if self.leaping && self.hold > 0 {
                // A timed Leap moves the ship once, when it ends.
                return;
            }
            for _ in 0..(seconds / 0.05).ceil() as u32 {
                let pull = if self.leaping {
                    scale(
                        sub(scale(self.forward, TOP_SPEED), self.velocity),
                        1. / RISE,
                    )
                } else {
                    scale(
                        self.velocity,
                        if self.brake > 0. { -1. } else { -1. / COAST },
                    )
                };
                self.velocity = add(self.velocity, scale(pull, 0.05));
                self.position = add(self.position, scale(self.velocity, 0.05));
                for &point in &self.structures {
                    self.passed = self.passed.min(norm(sub(point, self.position)));
                }
            }
            if let Some((speed, event)) = self.at_speed
                && norm(self.velocity) > speed
            {
                self.at_speed = None;
                event(self);
            }
        }

        fn end_leg(&mut self, reason: &'static str) {
            self.leg = None;
            self.last_end = reason;
        }

        fn quote(&self, to: Point, open: bool) -> Value {
            json!({
                "castable": self.settling == 0, "settle_left_s": self.settling,
                "cooldown_s": 0., "arrival": if open { 1. } else { 0. }, "break_warning": !open,
                "distance": norm(sub(to, self.position)), "fuel_kg": 200., "fuel_held_kg": 80_000.,
            })
        }

        fn beam(&self, direction: Point) -> Option<f64> {
            let hit = |centre: Point, radius: f64| {
                let to = sub(centre, self.position);
                let along = dot(to, direction);
                let miss = norm(sub(to, scale(direction, along)));
                (along > 0. && miss < radius)
                    .then(|| along - (radius * radius - miss * miss).sqrt())
                    .filter(|range| *range < 50_000.)
            };
            [
                hit(STRUCTURE, STRUCTURE_RADIUS),
                self.obstacle.and_then(|centre| hit(centre, 400.)),
            ]
            .into_iter()
            .flatten()
            .min_by(f64::total_cmp)
        }

        fn up(&self) -> Point {
            let basis = if self.forward[1].abs() < 0.8 {
                [0., 1., 0.]
            } else {
                [1., 0., 0.]
            };
            unit(cross(self.forward, basis)).unwrap()
        }

        /// Turns up to half a radian toward the course.
        fn turn(&mut self, course: Point) {
            let along = dot(self.forward, course);
            if along >= 0.5_f64.cos() {
                self.forward = course;
                return;
            }
            let side = unit(sub(course, scale(self.forward, along))).unwrap_or_else(|| self.up());
            self.forward = add(
                scale(self.forward, 0.5_f64.cos()),
                scale(side, 0.5_f64.sin()),
            );
        }

        fn advance(&mut self) {
            let Some(to) = self.leg else { return };
            if self.heading_follows
                && dot(self.forward, unit(sub(to, self.position)).unwrap()) < 0.9999
            {
                return;
            }
            self.steps += 1;
            if let Some((step, event)) = self.event
                && self.steps == step
            {
                event(self);
            }
            if self.leg.is_none() {
                return;
            }
            let rest = sub(to, self.position);
            if norm(rest) <= 800. {
                self.position = to;
                self.end_leg("arrived");
            } else {
                self.position = add(self.position, scale(unit(rest).unwrap(), 800.));
            }
        }

        fn answer(&mut self, name: &str, args: &Value) -> Result<Value, String> {
            if self.silent && name != "stop" {
                return Err("No reply.".to_owned());
            }
            for &point in &self.structures {
                self.passed = self.passed.min(norm(sub(point, self.position)));
            }
            if self.brake > 0. && name == "get_ship_state" {
                // Each reading covers a third of the braking distance.
                self.position = add(self.position, scale(self.forward, self.stride));
                self.coast = self.coast.saturating_sub(1);
                if let Some(event) = self.brake_event.take() {
                    event(self);
                }
            }
            if [
                "activate_module",
                "fly_to",
                "stop",
                "cast_plot",
                "cast_commit",
                "cast_abort",
            ]
            .contains(&name)
            {
                self.orders.push(name.to_owned());
            }
            let point = || [args["x"].as_f64(), args["y"].as_f64(), args["z"].as_f64()];
            Ok(match name {
                "get_ship_state" => {
                    let moving = self.leaping || norm(self.velocity) > 0.5;
                    if moving {
                        self.glide(0.2);
                    } else {
                        self.velocity = [0.; 3];
                        self.advance();
                    }
                    json!({
                        "in_space": true, "berthed": false, "radius": 45., "position": self.position,
                        "velocity": if self.glides { json!(self.velocity) } else { Value::Null },
                        "speed": if moving { norm(self.velocity) } else if self.coast > 0 { self.release_speed } else if self.leg.is_some() { 78. } else { 0. },
                        "ship_item_id": crate::pilot::TEST_SHIP, "solar_system_id": 7,
                    })
                }
                "get_dock_status" => json!({"docked": false}),
                "get_temperature" => {
                    json!({"external": self.kelvin, "internal": 100., "overheat_at": 500.})
                }
                // Read after the scan, so the nose can be on course before a beam is.
                "get_flight_input" => {
                    self.glide(if self.glides { 0.2 } else { 0. });
                    if let Some(to) = self.leg.filter(|_| self.heading_follows) {
                        thread::sleep(self.turn_time);
                        self.turn(unit(sub(to, self.position)).unwrap());
                    }
                    json!({
                        "forward": self.forward, "up": self.up(), "throttle": self.throttle, "brake": self.brake,
                        "pitch": if self.steers { 0.5 } else { 0. },
                        "guided": {"flight": self.leg.map(|_| "fly_to"), "target": null,
                                   "last_end": self.last_end},
                    })
                }
                "fly_to" => {
                    self.leg = Some(if args["ball_id"] == "25" {
                        let back = unit(sub(self.position, ROCK)).unwrap();
                        add(ROCK, scale(back, 500. + args["distance"].as_f64().unwrap()))
                    } else if let Some(index) = args["ball_id"].as_str() {
                        let target = self.structures[index.parse::<usize>().unwrap()];
                        let back = unit(sub(self.position, target)).unwrap();
                        add(target, scale(back, args["distance"].as_f64().unwrap()))
                    } else {
                        let [Some(x), Some(y), Some(z)] = point() else {
                            panic!("Training only flies to points")
                        };
                        [x, y, z]
                    });
                    self.legs += 1;
                    json!({"issued": true})
                }
                "stop" => {
                    if let Some(event) = self.stop_event.take() {
                        event(self);
                    }
                    if self.leg.is_some() {
                        self.end_leg("stopped");
                    }
                    json!({})
                }
                "list_abilities" => json!({"modules": [
                    {"slot_mode": "leap", "module_id": 5, "active": false,
                     "abilities": [{"commands": ["activate_module"], "usable": self.leap_ready}]},
                    {"type_id": LEAP_BOOSTER, "online": true},
                    {"type_id": LEAP_BOOSTER, "online": true},
                ]}),
                "list_targets" => json!({"targeted_by": self.lockers, "attacking_me": []}),
                "get_vitals" => {
                    if self.orders.last().is_some_and(|order| order == "stop")
                        && norm(sub(ROCK, self.position)) < 2_500.
                    {
                        self.rested += 1;
                        if self.rested == 10
                            && let Some(event) = self.at_rock.take()
                        {
                            event(self);
                        }
                    }
                    // Two readings of repair mend the hull.
                    if self.repairing {
                        self.damage = (self.damage - 50.).max(0.);
                    }
                    json!({"hull_damage": self.damage})
                }
                "list_modules" => json!({"modules": [{"module_id": 555, "group_name": "Repairer",
                    "online": true, "active": self.repairing}]}),
                "activate_module" | "deactivate_module" if args["module_id"] == 555 => {
                    self.repairing = name == "activate_module";
                    self.repairs.push(self.repairing);
                    json!({})
                }
                "activate_module" => {
                    if self.leg.is_some() {
                        assert!(
                            self.glides || self.hostile.is_some() || !self.repairs.is_empty(),
                            "Leap only follows a settled turn."
                        );
                        self.end_leg("leap engaged");
                    }
                    // A tap against the ship's travel cancels it.
                    if self.glides && dot(self.forward, self.velocity) < 0. {
                        // The measured stopping distance, whatever the pace of this fixture.
                        if let Some((from, speed)) = self.released.take() {
                            self.position = add(from, scale(speed, FLIP_STOP));
                        }
                        self.velocity = [0.; 3];
                    } else {
                        self.leaping = self.glides && self.misfires == 0;
                    }
                    json!({"held": true})
                }
                "deactivate_module" => {
                    thread::sleep(self.release_time);
                    if self.misfires > 0 {
                        self.misfires -= 1;
                        return Err(
                            "No fitted module can be stopped right now: not active".to_owned()
                        );
                    }
                    if self.glides {
                        // A short, timed Leap covers what the live trials measured.
                        let hold = std::mem::take(&mut self.hold);
                        if self.leaping && hold > 0 {
                            self.leaping = false;
                            self.velocity = [0.; 3];
                            self.position =
                                add(self.position, scale(self.forward, leap_covers(hold)));
                            return Ok(json!({}));
                        }
                        if self.leaping {
                            self.released = Some((self.position, self.velocity));
                        }
                        self.leaping = false;
                        return if std::mem::take(&mut self.ends_itself) {
                            Err("No fitted module can be stopped right now: not active".to_owned())
                        } else {
                            Ok(json!({}))
                        };
                    }
                    if self.pilot_releases {
                        self.coast = 3;
                        return Err(
                            "No fitted module can be stopped right now: not active".to_owned()
                        );
                    }
                    self.stride = leap_covers(self.hold) / 4.;
                    self.coast = 3;
                    self.position = add(self.position, scale(self.forward, self.stride));
                    if std::mem::take(&mut self.ends_itself) {
                        return Err(
                            "No fitted module can be stopped right now: not active".to_owned()
                        );
                    }
                    json!({})
                }
                "set_flight_input" => {
                    self.brake = args["brake"].as_f64().unwrap();
                    json!({})
                }
                "look_around" => {
                    let (forward, up) = (self.forward, self.up());
                    let right = cross(forward, up);
                    let mut rows = Vec::new();
                    for a in -1..=1 {
                        for b in -1..=1 {
                            for c in -1..=1_i32 {
                                let axes = i32::abs(a) + i32::abs(b) + c.abs();
                                if axes == 0 || args["directions"] == "six" && axes != 1 {
                                    continue;
                                }
                                let mix = |v: Point, n: i32| scale(v, f64::from(n));
                                let direction =
                                    unit(add(mix(forward, a), add(mix(right, b), mix(up, c))))
                                        .unwrap();
                                let reach = args["reach"].as_f64().unwrap();
                                let distance = self.beam(direction).filter(|gap| *gap < reach);
                                rows.push(json!({"direction": direction, "distance": distance}));
                            }
                        }
                    }
                    json!({"looks": rows})
                }
                "list_nearby" => {
                    let wanted = args["category_ids"]
                        .as_array()
                        .is_none_or(|ids| ids.contains(&json!(11)));
                    let near = self.hostile.filter(|enemy| {
                        wanted
                            && norm(sub(*enemy, self.position)) < args["distance"].as_f64().unwrap()
                    });
                    if args["category_ids"] == json!([25]) {
                        let rock = json!({"ball_id": "25", "category_id": 25, "type_name": "Flint",
                            "distance": norm(sub(ROCK, self.position)) - 500.});
                        return Ok(json!({"objects": [rock]}));
                    }
                    let structures = self.structures.iter().enumerate().map(|(index, _)| {
                        json!({"ball_id": format!("{index}"), "category_id": 6, "type_name": "Assembly"})
                    });
                    json!({"objects": near
                        .map(|_| json!({"ball_id": "91", "category_id": 11, "type_name": "Drone"}))
                        .into_iter().chain(structures).collect::<Vec<_>>()})
                }
                "list_cargo" => json!({"items": [
                    {"type_name": "Olivine", "unit": "kg", "is_fuel": false, "quantity": self.orders.len()},
                    {"type_name": "Flint Ore", "unit": "kg", "is_fuel": false, "quantity": self.orders.len()},
                    {"type_name": "Pyroxene", "unit": "kg", "is_fuel": false, "quantity": 9},
                ]}),
                "get_direction" => {
                    let point = match args["ball_id"].as_str() {
                        Some("91") => self.hostile.unwrap(),
                        Some("25") => ROCK,
                        index => self.structures[index.unwrap().parse::<usize>().unwrap()],
                    };
                    let to = sub(point, self.position);
                    json!({"direction": unit(to), "centre_distance": norm(to), "distance": norm(to)})
                }
                "get_cast_status" => {
                    if self.charging > 0 {
                        self.charging -= 1;
                        let charging = self.charging > 0;
                        if !charging {
                            self.position = self.plot.take().unwrap();
                            self.settling = 3;
                        }
                        let phase = if charging { "charge" } else { "landing" };
                        return Ok(json!({
                            "charging": charging, "plotted": false, "plot": null,
                            "phase": {"name": phase, "left_s": f64::from(self.charging)},
                            "arrival": {"outcome": "arrived", "text": "Cast successful"},
                        }));
                    }
                    let plot = self.plot.map(|to| json!({
                        "aligned": true, "off_rad": 0., "direction": unit(sub(to, self.position)),
                        "quote": self.quote(to, to != HOME || self.home_open),
                    }));
                    json!({"charging": false, "plotted": plot.is_some(), "plot": plot})
                }
                "cast_plot" => {
                    let to = match args["target_id"].as_str() {
                        Some("77") => SITE,
                        Some("40") => [5e12, 0., 0.],
                        Some("50") => CLEAR,
                        Some(other) => panic!("Unexpected cast target {other}"),
                        None => point().map(Option::unwrap),
                    };
                    self.plot = Some(to);
                    self.forward = scale(unit(sub(to, self.position)).unwrap(), -1.);
                    json!({})
                }
                "cast_commit" => {
                    self.charging = 2;
                    json!({"committed": true})
                }
                "cast_abort" => {
                    self.plot = None;
                    json!({})
                }
                "get_map_info" => match args["item_id"].as_u64() {
                    None if args["item_id"] == "77" => {
                        json!({"body": [{"caption": "Local Temperature", "text": "200 K"}]})
                    }
                    None => json!({"celestials": [
                        {"item_id": 10, "kind": "stellar_object", "name": "Sun"},
                        {"item_id": 20, "kind": "planet", "name": "Hot"},
                        {"item_id": 30, "kind": "moon", "name": "Unreachable"},
                        {"item_id": 40, "kind": "planet", "name": "Behind"},
                        {"item_id": 50, "kind": "moon", "name": "Clear"},
                    ]}),
                    Some(20) => {
                        json!({"body": [{"caption": "Local Temperature", "text": "1,535 K"}]})
                    }
                    Some(_) => json!({"body": [{"caption": "Local Temperature", "text": "20 K"}]}),
                },
                "get_cast_quote" => {
                    self.settling = self.settling.saturating_sub(1);
                    match args["target_id"].as_u64() {
                        Some(10) => panic!("A sun is never a bail-out"),
                        Some(20) => self.quote([2.1e12, 0., 0.], true),
                        Some(30) => self.quote([2.2e12, 0., 0.], false),
                        Some(40) => self.quote([5e12, 0., 0.], true),
                        Some(50) => self.quote(CLEAR, true),
                        _ => self.quote(SITE, true),
                    }
                }
                _ => panic!("Unexpected training command {name}"),
            })
        }
    }

    fn fly(exercise: Exercise, game: Game) -> (String, Game, Vec<String>) {
        let (outcome, game, notes, _) = fly_logged(exercise, game);
        (outcome, game, notes)
    }

    type Logged = Vec<(String, Value)>;

    fn fly_logged(exercise: Exercise, game: Game) -> (String, Game, Vec<String>, Logged) {
        let logged = RefCell::new(Vec::new());
        let game = RefCell::new(game);
        let notes = RefCell::new(Vec::new());
        let path = FlightPath::default();
        let outcome = {
            let _active = path.begin().unwrap();
            let send = |name: &str, args: Value| game.borrow_mut().answer(name, &args);
            let log = |kind: &str, data: Value| {
                logged.borrow_mut().push((kind.to_owned(), data.clone()));
                if kind == "leap" {
                    game.borrow_mut().hold = data["hold_ms"].as_u64().unwrap_or(0);
                }
                if kind == "note" {
                    notes.borrow_mut().push(data.as_str().unwrap().to_owned());
                }
            };
            let site = CastTarget::Site("77".to_owned(), Some(1e12));
            let wait = |time: Duration| game.borrow_mut().glide(time.as_secs_f64());
            let mut flight = Flight::new(&path, &send, &log, Duration::ZERO);
            flight.wait = &wait;
            flight.turn = Duration::from_secs(2);
            flight.drift = Duration::from_millis(200);
            flight.hurry = 1_000;
            flight.mining_time = Duration::from_millis(200);
            flight.refiner = |_, stop, _| {
                assert!(!stop());
                Ok("Refined at Home.".to_owned())
            };
            flight.miner = |mining, id| {
                assert_eq!(id, "25");
                while !mining.cancelled() && !mining.finishing() {
                    thread::sleep(Duration::from_millis(1));
                }
                Ok("Mining stopped.".to_owned())
            };
            flight.emergency = |name, _| {
                assert_eq!(name, "stop");
                OVERDUE_STOPS.fetch_add(1, Ordering::SeqCst);
                Ok(json!({}))
            };
            flight.run(exercise, Some(&site), Some(HOME))
        };
        (
            outcome,
            game.into_inner(),
            notes.into_inner(),
            logged.into_inner(),
        )
    }

    fn near(game: &Game, point: Point) -> bool {
        norm(sub(game.position, point)) < 1_000.
    }

    #[test]
    fn the_loop_keeps_clear_of_the_structure_and_ends_at_home() {
        let (outcome, game, notes) = fly(Exercise::Loop, Game::at(HOME));
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(near(&game, HOME));
        assert_eq!(game.legs, 5, "{notes:?}");
        assert!(
            notes
                .iter()
                .any(|note| note == "Bail-out from here · Behind")
        );
        assert!(notes.iter().any(|note| note == "4 of 4 loop legs flown."));
        let closest = notes.last().unwrap();
        let gap: f64 = closest
            .trim_start_matches("Closest surface seen · ")
            .trim_end_matches(" km")
            .parse()
            .unwrap();
        assert!(gap >= 10., "{closest}");
        assert_eq!(
            game.orders
                .iter()
                .filter(|name| *name == "cast_commit")
                .count(),
            2
        );
    }

    #[test]
    fn leaps_shorten_the_approach_and_keeps_the_margin() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        let (outcome, game, notes) = fly(Exercise::Approach, game);
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(near(&game, HOME));
        assert_eq!(game.brake, 0.);
        let count = |name: &str| game.orders.iter().filter(|order| *order == name).count();
        assert_eq!((count("activate_module"), count("cast_commit")), (2, 2));
        // Each Leap has one turn, so there was no leg on normal thrust.
        assert_eq!(game.legs, 2, "{notes:?}");
        let gap: f64 = notes
            .last()
            .unwrap()
            .trim_start_matches("Closest surface seen · ")
            .trim_end_matches(" km")
            .parse()
            .unwrap();
        assert!((12.0..15.0).contains(&gap), "{gap}");
    }

    #[test]
    fn the_loop_is_flown_with_leaps() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        let (outcome, game, notes) = fly(Exercise::Loop, game);
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(notes.iter().any(|note| note == "4 of 4 loop legs flown."));
        assert_eq!((presses(&game), game.legs), (6, 6), "{notes:?}");
        assert!(near(&game, HOME));
    }

    #[test]
    fn a_leap_is_sized_from_the_distance() {
        for (distance, low, high) in [
            (5_000., 4_500., 5_000.),
            (12_000., 11_000., 12_000.),
            (25_000., 24_000., 25_000.),
        ] {
            let covered = leap_covers(leap_hold(distance, f64::INFINITY).unwrap());
            assert!((low..=high).contains(&covered), "{distance} {covered}");
        }
        for space in [5_000., 9_000., 20_000., 200_000.] {
            let room = leap_room(leap_hold(f64::INFINITY, space).unwrap());
            assert!(room <= space.min(SIGHT - KEEP_CLEAR), "{space} {room}");
        }
        assert!(leap_hold(1_000., 1e6).is_none() && leap_hold(1e6, 1_000.).is_none());
        // The room covers what each hold did live, even without the flip.
        for (hold, live) in [
            (500, 1_300.),
            (1_000, 4_145.),
            (1_300, 7_300.),
            (1_500, 7_244.),
            (2_000, 12_099.),
            (2_500, 13_424.),
            (3_000, 16_375.),
            (5_000, 27_937.),
        ] {
            assert!(leap_room(hold) >= live, "{hold} {}", leap_room(hold));
        }
        assert!((leap_covers(15_800) - 101_500.).abs() < 1.);
    }

    fn cluster() -> Vec<Point> {
        [
            [0., -50_000., 0.],
            [15_000., -55_000., -9_000.],
            [-6_000., -62_000., 12_000.],
        ]
        .map(|offset| add(HOME, offset))
        .to_vec()
    }

    #[test]
    fn the_circuit_goes_all_the_way_round_and_keeps_clear() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.structures = cluster();
        let (outcome, game, notes) = fly(Exercise::Circuit, game);
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(
            (KEEP_CLEAR..30_000.).contains(&game.passed),
            "{}",
            game.passed
        );
        assert!(!game.orders.iter().any(|name| name.starts_with("cast")));
    }

    fn presses(game: &Game) -> usize {
        let press = |name: &&String| *name == "activate_module";
        game.orders.iter().filter(press).count()
    }

    #[test]
    fn a_leap_that_does_not_engage_is_pressed_once_more() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.structures = cluster();
        game.misfires = 1;
        let (outcome, _, notes) = fly(Exercise::Circuit, game);
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(notes.iter().any(|note| note.contains("did not engage")));
    }

    #[test]
    fn a_leap_the_pilot_releases_is_never_pressed_again() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.structures = cluster();
        game.pilot_releases = true;
        let (outcome, game, _) = fly(Exercise::Circuit, game);
        assert!(outcome.contains("Leap was released early"), "{outcome}");
        assert_eq!(presses(&game), 1);
        assert!(!game.orders.iter().any(|name| name.starts_with("cast")));
    }

    #[test]
    fn a_nose_that_swings_past_the_course_is_aimed_again() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.structures = cluster();
        game.stop_event = Some(|game| {
            let across = game.up();
            game.forward = unit(add(game.forward, scale(across, 0.06))).unwrap();
        });
        let (outcome, game, notes) = fly(Exercise::Circuit, game);
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(game.passed >= KEEP_CLEAR, "{}", game.passed);
    }

    fn mining_trip(event: Option<Event>) -> (String, Game, Vec<String>) {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.glides = true;
        game.at_rock = event;
        fly(Exercise::Mine, game)
    }

    #[test]
    fn mining_reaches_the_asteroid_works_and_returns_home() {
        let (outcome, game, notes) = mining_trip(None);
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(
            notes.iter().any(|note| note == "Mining Flint."),
            "{notes:?}"
        );
        assert!(
            notes.iter().any(|note| note == "Mining stopped."),
            "{notes:?}"
        );
        let place = |text: &str| notes.iter().position(|note| note == text);
        assert!(
            place("Refined at Home.") > place("Back at Home."),
            "{notes:?}"
        );
        assert!(presses(&game) >= 1, "{notes:?}");
        assert!(near(&game, HOME));
    }

    #[test]
    fn the_chosen_kind_of_asteroid_comes_before_a_nearer_one() {
        for (wanted, expected) in [(None, "1"), (Some("Char"), "2"), (Some("Mire"), "1")] {
            let send = |name: &str, _: Value| {
                Ok(match name {
                    "list_nearby" => json!({"objects": [
                        {"ball_id": "1", "category_id": 25, "type_name": "Flint", "distance": 10_000.},
                        {"ball_id": "2", "category_id": 25, "type_name": "Char", "distance": 90_000.},
                    ]}),
                    "get_direction" => {
                        json!({"direction": [1., 0., 0.], "distance": 5., "centre_distance": 6.})
                    }
                    _ => json!({"position": [0., 0., 0.]}),
                })
            };
            let path = FlightPath::default();
            let logged = RefCell::new(Vec::new());
            let log = |kind: &str, data: Value| logged.borrow_mut().push((kind.to_owned(), data));
            let mut flight = Flight::new(&path, &send, &log, Duration::ZERO);
            flight.wanted = wanted.map(str::to_owned);
            assert_eq!(flight.asteroid().unwrap().0, expected, "{wanted:?}");
            let kinds = json!({"kinds": {"Flint": 1, "Char": 1}, "hostiles": 0});
            assert_eq!(logged.borrow()[0], ("rocks".to_owned(), kinds));
        }
    }

    #[test]
    fn a_trip_remembers_only_refined_materials_that_were_gained() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.glides = true;
        let (outcome, _, _, logged) = fly_logged(Exercise::Mine, game);
        assert_eq!(outcome, "Exercise complete.");
        let gained = logged.iter().find(|(kind, _)| kind == "yield").unwrap();
        let mut summary = Summary::default();
        for (kind, data) in &logged {
            summary.add(kind, data);
        }
        assert_eq!(summary.rock.as_deref(), Some("Flint"));
        let kinds: Vec<_> = summary.gained.as_ref().unwrap().keys().collect();
        assert_eq!(kinds, ["Olivine"]);
        assert!(summary.ore_left > 0.);
        assert_eq!((summary.most, summary.damage), (0, 0.));
        assert_eq!(gained.1["materials"], json!(summary.gained));
    }

    #[test]
    fn a_summary_keeps_the_worst_of_a_trip() {
        let mut summary = Summary::default();
        for (kind, data) in [
            (
                "hostile",
                json!({"nearest": "Dowser", "distance": 40_000., "count": 3}),
            ),
            (
                "hostile",
                json!({"nearest": "Grave Caird", "distance": 25_000., "count": 1}),
            ),
            ("hull", json!({"damage": 80.})),
            ("hull", json!({"damage": 20.})),
        ] {
            summary.add(kind, &data);
        }
        assert_eq!(
            (summary.most, summary.nearest, summary.damage),
            (3, Some(25_000.), 80.)
        );
        assert_eq!(summary.hostiles.len(), 2);
        assert_eq!(summary.gained, None);
    }

    #[test]
    fn a_distant_hostile_that_does_no_harm_does_not_end_mining() {
        let (outcome, _, notes) = mining_trip(Some(|game| {
            game.hostile = Some(add(game.position, [22_000., 0., 0.]));
        }));
        assert_eq!(outcome, "Exercise complete.", "{notes:?}");
        assert!(
            !notes.iter().any(|note| note.contains("Escaping")),
            "{notes:?}"
        );
    }

    #[test]
    fn the_ship_stays_when_an_escape_leap_leaves_the_hostiles_far_behind() {
        for (damage, stays) in [(0., true), (100., false)] {
            let mut game = Game::at(add(SITE, [0., -200_000., 0.]));
            game.leap_ready = true;
            game.glides = true;
            game.damage = damage;
            let game = RefCell::new(game);
            let path = FlightPath::default();
            let _active = path.begin().unwrap();
            let send = |name: &str, args: Value| game.borrow_mut().answer(name, &args);
            let mut flight = Flight::new(&path, &send, &|_, _| (), Duration::ZERO);
            flight.turn = Duration::from_secs(2);
            flight.hurry = 40;
            flight.grip = Duration::from_millis(80);
            flight.stays = true;
            flight.damage.set(0.);
            let end = flight.flee(HOME, "Hostile contacts are too close.");
            assert_eq!(end.is_ok(), stays, "{end:?}");
            let cast = game.borrow().orders.contains(&"cast_commit".to_owned());
            assert_eq!(cast, !stays);
        }
    }

    #[test]
    fn an_attack_while_mining_stops_the_miner_and_leaves() {
        let (outcome, game, notes) = mining_trip(Some(|game| game.damage = 100.));
        assert!(
            notes.iter().any(|note| note == "Mining Flint."),
            "{notes:?}"
        );
        assert!(outcome.contains("taking damage"), "{outcome} {notes:?}");
        assert!(
            notes.iter().any(|note| note.starts_with("Leapt away")),
            "{notes:?}"
        );
        assert_eq!(game.repairs, [true, false], "{notes:?}");
        assert!(near(&game, HOME));
    }

    #[test]
    fn damage_makes_the_ship_leap_away_repair_and_cast_home_without_stopping() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.brake_event = Some(|game| {
            game.damage = 100.;
            game.hostile = Some(add(game.position, scale(game.forward, 60_000.)));
        });
        let (outcome, game, notes) = fly(Exercise::Loop, game);
        assert!(outcome.contains("taking damage"), "{outcome} {notes:?}");
        assert!(outcome.contains("Returned Home"), "{outcome} {notes:?}");
        assert!(near(&game, HOME));
        assert_eq!(game.repairs, [true, false], "{notes:?}");
        assert!(
            notes.iter().any(|note| note.starts_with("Leapt away")),
            "{notes:?}"
        );
        // Nothing stops the ship between the escape Leap and the cast.
        let last = |name: &str| game.orders.iter().rposition(|order| order == name).unwrap();
        let leap = last("fly_to");
        assert!(
            !game.orders[leap..last("cast_commit")].contains(&"stop".to_owned()),
            "{:?}",
            game.orders
        );
    }

    fn fly_to(game: Game, ball: &str) -> (Result<Value, String>, Game) {
        let game = RefCell::new(game);
        let path = FlightPath::default();
        let result = {
            let _active = path.begin().unwrap();
            let send = |name: &str, args: Value| game.borrow_mut().answer(name, &args);
            let log = |kind: &str, data: Value| {
                if ["phase", "note", "route", "escape", "order"].contains(&kind) {
                    println!("{kind} {data}");
                }
                if kind == "leap" {
                    game.borrow_mut().hold = data["hold_ms"].as_u64().unwrap_or(0);
                }
            };
            let wait = |time: Duration| game.borrow_mut().glide(time.as_secs_f64());
            let mut flight = Flight::new(&path, &send, &log, Duration::ZERO);
            flight.turn = Duration::from_secs(2);
            flight.hurry = 1_000;
            flight.wait = &wait;
            flight.grip = Duration::from_millis(80);
            fly_with(flight, To::Object(ball, 2_000.), Some(HOME))
        };
        (result, game.into_inner())
    }

    /// A gliding ship at Home and a target 83 km away.
    fn distant_target() -> Game {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.glides = true;
        game.structures = vec![add(HOME, [83_000., 0., 0.])];
        game
    }

    #[test]
    fn the_flight_model_matches_two_long_live_leaps() {
        // Measured live: a 12 s hold covered 73.1 km, and 15.8 s covered 101.5 km, both in about 28 s.
        for (length, hold) in [(73_100., 12.), (101_500., 15.8)] {
            let (path, time) = fly_through([0.; 3], &[[length, 0., 0.]]);
            assert!((time - 12. - hold).abs() < 1.5, "{time}");
            let end = path.last().unwrap()[0];
            assert!((end - length).abs() < 1_500., "{end}");
        }
    }

    #[test]
    fn a_route_bends_only_when_something_is_in_the_way() {
        let goal = [100_000., 0., 0.];
        assert_eq!(plan_route([0.; 3], goal, &[]), Some(vec![goal]));
        let block = Obstacle {
            centre: [50_000., 1_000., 0.],
            room: 11_300.,
            eases: false,
        };
        let route = plan_route([0.; 3], goal, &[block]).unwrap();
        assert_eq!(route.len(), 2);
        let (path, time) = fly_through([0.; 3], &route);
        assert!(
            path.iter()
                .all(|&at| norm(sub(at, block.centre)) >= 11_200.)
        );
        assert!(time < 50., "{time}");
        // Nothing gets out of a wall on every side.
        let wall = Obstacle {
            centre: goal,
            room: 40_000.,
            eases: false,
        };
        assert_eq!(plan_route([0.; 3], goal, &[wall]), None);
    }

    #[test]
    fn fly_to_makes_one_long_leap_and_a_short_one_when_the_way_is_clear() {
        let (result, game) = fly_to(distant_target(), "0");
        let result = result.unwrap();
        assert_eq!((&result["hops"], &result["note"]), (&json!(2), &json!("")));
        let left = norm(sub(game.structures[0], game.position));
        assert!((left - 2_000.).abs() < 50., "{left}");
    }

    #[test]
    fn fly_to_bends_around_a_structure_without_stopping() {
        let mut game = distant_target();
        game.structures.push(add(HOME, [40_000., 500., 0.]));
        let (result, game) = fly_to(game, "0");
        assert_eq!(result.unwrap()["hops"], 3);
        let press = |name: &String| name == "activate_module";
        let first = game.orders.iter().position(press).unwrap();
        let second = first + 1 + game.orders[first + 1..].iter().position(press).unwrap();
        assert!(
            !game.orders[first..second].contains(&"stop".to_owned()),
            "{:?}",
            game.orders
        );
    }

    #[test]
    fn a_flown_bend_keeps_clear_of_the_structure() {
        let mut game = distant_target();
        let block = add(HOME, [40_000., 500., 0.]);
        game.structures.push(block);
        let game = RefCell::new(game);
        let nearest = Cell::new(f64::INFINITY);
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let send = |name: &str, args: Value| {
            let reply = game.borrow_mut().answer(name, &args);
            nearest.set(nearest.get().min(norm(sub(block, game.borrow().position))));
            reply
        };
        let wait = |time: Duration| game.borrow_mut().glide(time.as_secs_f64());
        let log = |kind: &str, data: Value| {
            if kind == "leap" {
                game.borrow_mut().hold = data["hold_ms"].as_u64().unwrap_or(0);
            }
        };
        let mut flight = Flight::new(&path, &send, &log, Duration::ZERO);
        flight.turn = Duration::from_secs(2);
        flight.hurry = 1_000;
        flight.wait = &wait;
        // Two legs around the structure, then a short Leap toward the target.
        assert_eq!(flight.cruise(To::Object("0", 2_000.)), Ok((3, true)));
        let left = norm(sub(game.borrow().structures[0], game.borrow().position));
        assert!((4_000. ..9_500.).contains(&left), "{left}");
        assert!(nearest.get() >= KEEP_CLEAR, "{}", nearest.get());
    }

    #[test]
    fn fly_to_stops_on_a_clear_side_when_a_neighbour_is_in_front() {
        // As at The Rusty Thruster, where a neighbour is too close to the usual stopping point.
        let mut game = distant_target();
        game.structures.push(add(HOME, [74_000., 1_000., 0.]));
        let (result, _) = fly_to(game, "0");
        let result = result.unwrap();
        assert!(result["hops"].as_u64().unwrap() >= 1, "{result}");
        assert_eq!(result["note"], "");
    }

    #[test]
    fn a_nearby_home_is_reached_by_leap_and_never_by_cast() {
        let mut game = Game::at(add(HOME, [0., 85_000., 0.]));
        game.leap_ready = true;
        game.glides = true;
        let game = RefCell::new(game);
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let send = |name: &str, args: Value| game.borrow_mut().answer(name, &args);
        let wait = |time: Duration| game.borrow_mut().glide(time.as_secs_f64());
        let mut flight = Flight::new(&path, &send, &|_, _| (), Duration::ZERO);
        flight.turn = Duration::from_secs(2);
        flight.hurry = 1_000;
        flight.wait = &wait;
        assert_eq!(flight.leave(HOME), Ok(()));
        let game = game.borrow();
        assert!(norm(sub(game.position, HOME)) < AT_POINT);
        assert!(
            !game.orders.iter().any(|name| name.starts_with("cast")),
            "{:?}",
            game.orders
        );
    }

    #[test]
    fn fly_to_says_why_it_does_not_leap() {
        let mut game = distant_target();
        game.leap_ready = false;
        let (result, _) = fly_to(game, "0");
        let result = result.unwrap();
        assert_eq!(result["hops"], 0);
        assert!(
            result["note"].as_str().unwrap().contains("not ready"),
            "{result}"
        );
    }

    #[test]
    fn a_leap_that_is_off_already_but_ran_its_time_does_not_end_the_flight() {
        let mut game = distant_target();
        game.ends_itself = true;
        let (result, _) = fly_to(game, "0");
        assert_eq!(result.unwrap()["hops"], 2);
    }

    #[test]
    fn a_long_leap_that_never_engages_is_pressed_once_more() {
        let mut game = distant_target();
        game.misfires = 1;
        let (result, game) = fly_to(game, "0");
        assert_eq!(result.unwrap()["hops"], 2);
        let (_, smooth) = fly_to(distant_target(), "0");
        assert_eq!(
            presses(&smooth),
            3,
            "A Leap, the tap that stops it and a short Leap"
        );
        assert_eq!(presses(&game), 4);
    }

    #[test]
    fn fly_to_stays_off_once_the_pilot_takes_over() {
        let mut game = distant_target();
        game.at_speed = Some((3_000., |game| game.steers = true));
        let (result, game) = fly_to(game, "0");
        assert!(result.unwrap_err().contains("You have control"));
        assert_eq!(presses(&game), 1);
        assert_ne!(game.orders.last().unwrap(), "stop");
    }

    #[test]
    fn a_leap_the_game_drops_is_followed_by_a_new_route() {
        let mut game = distant_target();
        game.at_speed = Some((3_000., |game| {
            game.leaping = false;
            game.ends_itself = true;
        }));
        let (result, game) = fly_to(game, "0");
        assert_eq!(result.unwrap()["hops"], 3);
        let left = norm(sub(game.structures[0], game.position));
        assert!((left - 2_000.).abs() < 50., "{left}");
    }

    #[test]
    fn something_just_beyond_the_planned_stop_does_not_cut_a_leap_short() {
        let mut game = distant_target();
        // The stop is 70 km out. This stands 6 km farther on, beside the target.
        game.obstacle = Some(add(HOME, [76_400., 0., 0.]));
        let (result, _) = fly_to(game, "0");
        let result = result.unwrap();
        // The long Leap is flown to its end. Only the short one after it finds the way blocked.
        assert_eq!(result["hops"], 1);
        assert!(
            result["note"].as_str().unwrap().contains("No clear route"),
            "{result}"
        );
    }

    #[test]
    fn an_attack_during_fly_to_ends_at_home() {
        let mut game = distant_target();
        game.at_speed = Some((3_000., |game| {
            game.damage = 100.;
            game.hostile = Some(add(game.position, [30_000., 0., 0.]));
        }));
        let (result, game) = fly_to(game, "0");
        let reason = result.unwrap_err();
        assert!(reason.contains("Returned Home"), "{reason}");
        assert!(near(&game, HOME));
        assert_eq!(game.repairs, [true, false]);
    }

    #[test]
    fn an_escape_leap_that_does_not_start_is_retried_and_the_ship_still_casts_home() {
        // One failed press, as seen live, and then one press after another.
        for (misfires, leapt) in [(1, true), (50, false)] {
            let mut game = Game::at(SITE);
            game.leap_ready = true;
            game.glides = true;
            game.misfires = misfires;
            game.damage = 100.;
            let game = RefCell::new(game);
            let notes = RefCell::new(Vec::new());
            let path = FlightPath::default();
            let _active = path.begin().unwrap();
            let send = |name: &str, args: Value| game.borrow_mut().answer(name, &args);
            let log = |kind: &str, data: Value| {
                if kind == "note" {
                    notes.borrow_mut().push(data.to_string());
                }
            };
            let mut flight = Flight::new(&path, &send, &log, Duration::ZERO);
            flight.turn = Duration::from_secs(2);
            flight.hurry = 40;
            flight.grip = Duration::from_millis(80);
            let end = flight.flee(HOME, "Hostile contacts are too close.");
            let notes = notes.borrow();
            assert!(
                matches!(&end, Err(End::Unsafe(text)) if text.contains("Returned Home")),
                "{end:?} {notes:?}"
            );
            assert_eq!(
                notes.iter().any(|note| note.contains("Leapt away")),
                leapt,
                "{notes:?}"
            );
            assert!(near(&game.borrow(), HOME));
        }
    }

    fn flee_from(prepare: fn(&mut Game), home: Option<Point>) -> (Result<Value, String>, Game) {
        let mut game = Game::at(add(SITE, [0., -200_000., 0.]));
        game.leap_ready = true;
        game.glides = true;
        prepare(&mut game);
        let game = RefCell::new(game);
        let path = FlightPath::default();
        let result = {
            let _active = path.begin().unwrap();
            let send = |name: &str, args: Value| game.borrow_mut().answer(name, &args);
            let log = |kind: &str, data: Value| {
                println!("{kind} {data}");
                if kind == "leap" {
                    game.borrow_mut().hold = data["hold_ms"].as_u64().unwrap_or(0);
                }
            };
            let mut flight = Flight::new(&path, &send, &log, Duration::ZERO);
            flight.turn = Duration::from_secs(2);
            flight.hurry = 40;
            flight.grip = Duration::from_millis(80);
            flight.wait = &|_| {};
            flee_with(flight, home)
        };
        (result, game.into_inner())
    }

    #[test]
    fn fleeing_stays_away_from_home_when_nobody_follows() {
        let (result, game) = flee_from(|_| {}, Some(HOME));
        assert!(
            result.unwrap()["text"]
                .as_str()
                .unwrap()
                .contains("Nobody followed")
        );
        assert!(!game.orders.contains(&"cast_commit".to_owned()));
    }

    #[test]
    fn fleeing_casts_home_when_a_lock_remains() {
        let (result, game) = flee_from(|game| game.lockers = vec![7], Some(HOME));
        assert_eq!(result.unwrap()["text"], "Back at Home.");
        assert!(near(&game, HOME));
    }

    #[test]
    fn fleeing_without_a_home_goes_to_a_planet_or_moon() {
        let (result, game) = flee_from(|game| game.lockers = vec![7], None);
        assert!(result.unwrap_err().contains("Bailed out to"));
        assert!(!near(&game, HOME));
    }

    #[test]
    fn a_hostile_during_the_circuit_sends_the_ship_away() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.structures = cluster();
        game.brake_event =
            Some(|game| game.hostile = Some(add(game.position, scale(game.forward, 20_000.))));
        let (outcome, _, notes) = fly(Exercise::Circuit, game);
        assert!(
            outcome.contains("Hostile contacts are too close"),
            "{outcome} {notes:?}"
        );
        assert!(outcome.contains("Returned Home"), "{outcome}");
    }

    #[test]
    fn an_overdue_leap_release_is_stopped_from_another_thread() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.release_time = LEAP_OVERDUE + Duration::from_millis(300);
        fly(Exercise::Approach, game);
        assert!(OVERDUE_STOPS.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn a_leap_that_goes_too_far_ends_the_visit() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        game.brake_event = Some(|game| {
            game.position = add(game.position, scale(game.forward, 7_000.));
        });
        let (outcome, game, _) = fly(Exercise::Approach, game);
        assert!(outcome.contains("further than planned"), "{outcome}");
        assert!(near(&game, HOME));
    }

    #[test]
    fn steering_while_braking_after_a_leap_ends_the_run() {
        for (event, releases) in [
            ((|game: &mut Game| game.brake = 0.) as Event, false),
            (|game| game.leg = Some(HOME), true),
        ] {
            let mut game = Game::at(HOME);
            game.leap_ready = true;
            game.brake_event = Some(event);
            let (outcome, game, _) = fly(Exercise::Approach, game);
            assert_eq!(outcome, "The pilot is flying. You have control.");
            assert_eq!(game.orders.last().unwrap(), "activate_module", "{releases}");
            assert_eq!(game.brake, 0.);
        }
    }

    #[test]
    fn an_obstacle_after_the_turn_prevents_the_leap() {
        let mut game = Game::at(HOME);
        game.leap_ready = true;
        // Appears once the ship has turned toward the structure.
        game.stop_event = Some(|game: &mut Game| {
            game.obstacle = Some(add(game.position, scale(game.forward, 15_000.)));
        });
        let (_, game, _) = fly(Exercise::Approach, game);
        assert!(!game.orders.iter().any(|name| name == "activate_module"));
        assert!(near(&game, HOME));
    }

    #[test]
    fn a_turn_longer_than_the_allowed_drift_completes() {
        let mut game = Game::at(HOME);
        game.turn_time = Duration::from_millis(150);
        let (outcome, _, _) = fly(Exercise::Practice, game);
        assert_eq!(outcome, "Exercise complete.");
    }

    #[test]
    fn a_practice_leg_stays_local() {
        let (outcome, game, _) = fly(Exercise::Practice, Game::at(HOME));
        assert_eq!(outcome, "Exercise complete.");
        assert!((norm(sub(game.position, HOME)) - PRACTICE_LEG).abs() < 1.);
        assert!(!game.orders.iter().any(|name| name.starts_with("cast")));
    }

    #[test]
    fn the_pilot_taking_control_ends_all_orders() {
        for (exercise, event) in [
            (
                Exercise::Practice,
                (|game: &mut Game| game.end_leg("pilot took control")) as Event,
            ),
            (Exercise::Loop, |game| game.end_leg("leap engaged")),
            (Exercise::Loop, |game| game.plot = Some(HOME)),
        ] {
            let mut game = Game::at(HOME);
            game.event = Some((2, event));
            let (outcome, game, _) = fly(exercise, game);
            assert!(outcome.ends_with("You have control."), "{outcome}");
            assert_eq!(game.orders.last().unwrap(), "fly_to");
        }
    }

    #[test]
    fn a_site_that_is_already_unsafe_is_left_at_once() {
        for (kelvin, hostile) in [(450., None), (200., Some(add(SITE, [0., 12_000., 0.])))] {
            let mut game = Game::at(HOME);
            game.kelvin = kelvin;
            game.hostile = hostile;
            let (outcome, game, notes) = fly(Exercise::Loop, game);
            assert!(outcome.contains("Returned Home"), "{outcome} {notes:?}");
            assert_eq!(
                outcome.contains("Nearest · Drone at 12.0 km."),
                hostile.is_some()
            );
            assert!(near(&game, HOME));
            assert_eq!(game.legs, 0);
        }
    }

    #[test]
    fn a_held_throttle_after_a_leg_is_the_pilot() {
        let mut game = Game::at(HOME);
        game.event = Some((3, |game: &mut Game| game.throttle = 0.5));
        let (outcome, game, _) = fly(Exercise::Practice, game);
        assert_eq!(outcome, "The pilot is flying. You have control.");
        assert_eq!(game.orders, ["fly_to", "stop"]);
    }

    #[test]
    fn a_new_hostile_or_heat_sends_the_ship_home() {
        for event in [
            (|game: &mut Game| game.hostile = Some(add(game.position, [0., 25_000., 0.]))) as Event,
            |game| game.kelvin = 450.,
        ] {
            let mut game = Game::at(HOME);
            game.event = Some((3, event));
            let (outcome, game, notes) = fly(Exercise::Loop, game);
            assert!(outcome.contains("Returned Home"), "{outcome} {notes:?}");
            assert!(near(&game, HOME));
        }
    }

    #[test]
    fn an_unreachable_home_bails_out_to_a_planet_or_moon_with_a_clear_lane() {
        let mut game = Game::at(HOME);
        game.home_open = false;
        let (outcome, game, notes) = fly(Exercise::Approach, game);
        assert!(
            outcome.contains("Bailed out to Clear"),
            "{outcome} {notes:?}"
        );
        assert!(near(&game, CLEAR));
    }

    #[test]
    fn a_new_obstacle_ahead_is_replanned() {
        let mut game = Game::at(HOME);
        game.event = Some((4, |game: &mut Game| {
            let ahead = scale(game.forward, 4_000.);
            game.obstacle = Some(add(game.position, ahead));
        }));
        let (_, game, notes) = fly(Exercise::Approach, game);
        assert!(
            notes
                .iter()
                .any(|note| note.contains("m ahead. Looking for another way."))
        );
        assert!(near(&game, HOME), "{notes:?}");
    }

    #[test]
    fn lost_readings_or_heading_stop_the_ship() {
        let mut game = Game::at(HOME);
        game.event = Some((2, |game: &mut Game| game.silent = true));
        let (outcome, game, _) = fly(Exercise::Practice, game);
        assert!(
            outcome.contains("Stop was sent. You have control."),
            "{outcome}"
        );
        assert_eq!(game.orders, ["fly_to", "stop"]);

        // Turning off the leg leaves no beam along it.
        let mut game = Game::at(HOME);
        game.event = Some((1, |game: &mut Game| {
            game.heading_follows = false;
            game.forward = unit([1., 1., 1.]).unwrap();
            game.leg = Some([0., 0., 0.]);
        }));
        let (outcome, game, _) = fly(Exercise::Practice, game);
        assert!(outcome.contains("way ahead cannot be checked"), "{outcome}");
        assert_eq!(game.orders, ["fly_to", "stop"]);

        // A heading that never updates is reported, while the beams still cover the leg.
        let mut game = Game::at(HOME);
        game.heading_follows = false;
        let (outcome, _, notes) = fly(Exercise::Practice, game);
        assert_eq!(outcome, "Exercise complete.");
        assert_eq!(notes[0], "The reported heading never matched the leg.");
    }

    #[test]
    fn preflight_clears_an_idle_plot_but_not_a_charge() {
        for (charging, aborts) in [(false, 1), (true, 0)] {
            let sent = RefCell::new(0);
            let result = preflight(
                &|name, _| {
                    Ok(match name {
                        "get_ship_state" => json!({"in_space": true, "speed": 0.}),
                        "get_cast_status" => json!({"plotted": true, "charging": charging}),
                        "cast_abort" => {
                            *sent.borrow_mut() += 1;
                            json!({"aborted": "plot"})
                        }
                        _ => json!({}),
                    })
                },
                Exercise::Practice,
                None,
            );
            assert_eq!(result.is_err(), charging);
            assert_eq!(sent.into_inner(), aborts);
        }
    }

    #[test]
    fn preflight_refuses_hot_sites_and_moving_ships() {
        let check = |temperature: &str, speed: f64, held: f64| {
            preflight(
                &|name, _| {
                    Ok(match name {
                        "get_ship_state" => json!({"in_space": true, "speed": speed}),
                        "get_map_info" => json!({"body": [
                            {"caption": "Local Temperature", "text": temperature}]}),
                        "get_cast_quote" => json!({
                            "castable": true, "arrival": 1., "fuel_held_kg": held, "fuel_kg": 200.}),
                        _ => json!({}),
                    })
                },
                Exercise::Loop,
                Some(&CastTarget::Site("77".to_owned(), None)),
            )
        };
        assert_eq!(check("200 K", 0., 5_000.), Ok(()));
        for (temperature, speed, held) in [
            ("400 K", 0., 5_000.),
            ("4,071 K", 0., 5_000.),
            ("Unknown", 0., 5_000.),
            ("200 K", 20., 5_000.),
            ("200 K", 0., 500.),
        ] {
            assert!(check(temperature, speed, held).is_err());
        }
    }
}

/// Flies the real ship. Run only with the pilot's agreement, stopped at Home:
/// `LEAP_LOG=<file> cargo test flies_leap_trials -- --ignored --nocapture`.
#[cfg(test)]
mod leap_trials {
    use super::*;
    use crate::route_safety::check_heading;

    const REACH: f64 = 50_000.;
    const POLL: Duration = Duration::from_millis(100);

    fn number(value: &Value) -> Result<f64, String> {
        value
            .as_f64()
            .ok_or_else(|| "A reading is missing.".to_owned())
    }

    fn state() -> Result<(Point, f64), String> {
        let ship = call("get_ship_state", json!({}))?;
        let position = vector(&ship["position"]).ok_or("The ship's position is unavailable.")?;
        Ok((position, number(&ship["speed"])?))
    }

    fn text(end: End) -> String {
        format!("{end:?}")
    }

    /// Turns the nose to a direction using a guided leg that is stopped once aligned.
    fn aim(path: &FlightPath, flight: &Flight, direction: Point) -> Result<(), String> {
        let (position, _) = state()?;
        let to = add(position, scale(direction, 20_000.));
        path.start_point_leg(&call, "", ARRIVAL, to, ARRIVAL)?;
        let until = Instant::now() + TURN_TIMEOUT;
        let mut aligned = false;
        while !aligned && Instant::now() < until {
            thread::sleep(POLL);
            let input = call("get_flight_input", json!({}))?;
            if !point_flight(&input) {
                return Err(format!("The turn ended · {}", input["guided"]["last_end"]));
            }
            aligned = vector(&input["forward"])
                .and_then(unit)
                .is_some_and(|forward| dot(forward, direction) >= 0.9995);
        }
        flight.settle().map_err(text)?;
        aligned
            .then_some(())
            .ok_or("The ship did not reach its heading.".to_owned())
    }

    /// Whether the nose has clear space ahead of structures and hostiles.
    fn clear_ahead() -> Result<(), String> {
        let ship = call("get_ship_state", json!({}))?;
        let width = number(&ship["radius"])? + 225.;
        let scan = call(
            "look_around",
            json!({"directions": "six", "reach": REACH, "width": width}),
        )?;
        let ahead = scan["looks"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == "ahead"))
            .and_then(|row| row.get("distance"));
        if !ahead.is_some_and(Value::is_null) {
            return Err("The way ahead is not clear for 50 km.".to_owned());
        }
        check_heading(&call, REACH, false)
    }

    /// One Leap and a full Ctrl brake, measured from rest to rest.
    fn trial(path: &FlightPath, hold: u64) -> Result<Value, String> {
        clear_ahead()?;
        let (start, speed) = state()?;
        if speed >= 1. {
            return Err("The ship is still moving.".to_owned());
        }
        let module =
            ready_leap_id(&call("list_abilities", json!({}))?).ok_or("Leap is not ready.")?;
        let began = Instant::now();
        let pulse = path.pulse(&call, &module, Duration::from_millis(hold));
        let pulsed = began.elapsed().as_secs_f64();
        let mut samples = Vec::new();
        let braking = pulse.and_then(|_| {
            path.write(&call, "set_flight_input", brake_input(1))?;
            while began.elapsed() < Duration::from_secs(45) {
                let (position, speed) = state()?;
                samples.push(json!([
                    began.elapsed().as_secs_f64(),
                    norm(sub(position, start)),
                    speed
                ]));
                if speed < 5. {
                    return Ok(());
                }
                let input = call("get_flight_input", json!({}))?;
                if input["brake"].as_f64().is_none_or(|brake| brake < 0.9)
                    || !input["guided"]["flight"].is_null()
                {
                    return Err("The pilot has control.".to_owned());
                }
            }
            Err("Braking did not finish.".to_owned())
        });
        // Leave the controls alone once the pilot has them, except for the key held here.
        let released = call("set_flight_input", brake_input(0));
        if braking
            .as_ref()
            .err()
            .is_none_or(|reason| reason != "The pilot has control.")
        {
            call("stop", json!({}))?;
        }
        braking?;
        released?;
        let mut last = state()?;
        for _ in 0..100 {
            if last.1 < 1. {
                break;
            }
            thread::sleep(POLL);
            last = state()?;
        }
        Ok(json!({
            "hold_ms": hold, "pulse_s": pulsed, "total_m": norm(sub(last.0, start)),
            "end_speed": last.1, "total_s": began.elapsed().as_secs_f64(), "samples": samples,
        }))
    }

    /// One Leap stopped by a flip and a reverse Leap, measured from rest to rest.
    fn flip_trial(flight: &Flight, hold: u64) -> Result<Value, String> {
        clear_ahead()?;
        let (start, _) = state()?;
        let module = flight.leap().ok_or("Leap is not ready.")?;
        let began = Instant::now();
        let holding = std::sync::atomic::AtomicBool::new(true);
        let pulse = thread::scope(|scope| {
            scope.spawn(|| {
                // Speed, distance and heat while Leap is held. Steering or heat ends the hold.
                while holding.load(std::sync::atomic::Ordering::Relaxed) {
                    let (Ok((position, speed)), Ok(heat), Ok(input)) = (
                        state(),
                        call("get_temperature", json!({})),
                        call("get_flight_input", json!({})),
                    ) else {
                        continue;
                    };
                    println!(
                        "hold {:.2} s {speed:.0} m/s {:.0} m {} K",
                        began.elapsed().as_secs_f64(),
                        norm(sub(position, start)),
                        heat["internal"]
                    );
                    if steering(&input) || heat["internal"].as_f64().is_none_or(|k| k > 400.) {
                        let _ = call("stop", json!({}));
                        break;
                    }
                    thread::sleep(Duration::from_millis(150));
                }
            });
            let pulse = flight.watched_pulse(&module, hold);
            holding.store(false, std::sync::atomic::Ordering::Relaxed);
            pulse
        });
        let pulsed = began.elapsed().as_secs_f64();
        let braked = if pulse.is_ok() {
            flight.flip_brake()
        } else {
            flight.brake()
        };
        if let Err(end) = braked {
            if !matches!(end, End::Taken(_)) {
                call("stop", json!({}))?;
            }
            return Err(text(end));
        }
        pulse?;
        let braked = began.elapsed().as_secs_f64();
        flight.settle().map_err(text)?;
        let (stop, speed) = state()?;
        Ok(json!({
            "hold_ms": hold, "pulse_s": pulsed, "total_m": norm(sub(stop, start)),
            "end_speed": speed, "total_s": braked,
        }))
    }

    #[test]
    #[ignore = "flies the real ship"]
    fn flies_leap_trials() {
        let log = std::env::var("LEAP_LOG").expect("Set LEAP_LOG to a new file.");
        let mut file = File::create_new(log).unwrap();
        let cast = call("get_cast_status", json!({})).unwrap();
        assert!(
            cast["plotted"] != true && cast["charging"] != true,
            "A cast is plotted."
        );
        preflight(&call, Exercise::Practice, None).unwrap();
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let (origin, _) = state().unwrap();
        let clock = Instant::now();
        let quiet = |kind: &str, data: Value| {
            if matches!(kind, "note" | "reverse" | "flip" | "braking") {
                // Positive once the ship moves the way its nose points.
                let along = vector(&data["velocity"])
                    .zip(vector(&data["forward"]))
                    .map_or(-1., |(velocity, forward)| dot(velocity, forward));
                let at = vector(&data["position"]).map_or(0., |p| norm(sub(p, origin)));
                println!(
                    "{kind} {along:.0} {at:.0} {:.2} {} {}",
                    clock.elapsed().as_secs_f64(),
                    data["hold_ms"],
                    data.as_str().unwrap_or("")
                );
            }
        };
        let mut flight = Flight::new(&path, &call, &quiet, Duration::from_millis(250));
        let out = std::env::var("LEAP_DIRECTION")
            .ok()
            .and_then(|text| vector(&serde_json::from_str(&text).ok()?))
            .and_then(unit);
        let home = home::load(Path::new(
            &std::env::var("HOME_FILE").expect("Set HOME_FILE."),
        ))
        .unwrap()
        .expect("Home is unset.");
        let ship = call("get_ship_state", json!({})).unwrap();
        if std::env::var_os("LEAP_HERE").is_none() && home.start(&ship).is_err() {
            let point = home.destination(&ship).unwrap();
            flight.leave(point).map_err(text).unwrap();
            flight.await_drive().map_err(text).unwrap();
        }
        // Go up in small steps, so each trial predicts the next.
        let holds: Vec<u64> = std::env::var("LEAP_HOLDS")
            .map(|text| serde_json::from_str(&text).expect("LEAP_HOLDS is a list of milliseconds."))
            .unwrap_or_default();
        let Some(out) = out else {
            println!("At Home. Set LEAP_DIRECTION to a clear world direction to fly the trials.");
            return;
        };
        for (turn, hold) in holds.into_iter().enumerate() {
            let direction = scale(out, if turn % 2 == 0 { 1. } else { -1. });
            let result = aim(&path, &flight, direction).and_then(|()| {
                if std::env::var_os("LEAP_FLIP").is_some() {
                    flip_trial(&flight, hold)
                } else {
                    trial(&path, hold)
                }
            });
            let row = result
                .clone()
                .unwrap_or_else(|reason| json!({"error": reason}));
            writeln!(file, "{row}").unwrap();
            println!(
                "{hold} ms · {}",
                match &result {
                    Ok(row) => format!(
                        "{:.2} s pulse · {:.0} m · {:.1} s · end {:.1} m/s",
                        number(&row["pulse_s"]).unwrap(),
                        number(&row["total_m"]).unwrap(),
                        number(&row["total_s"]).unwrap(),
                        number(&row["end_speed"]).unwrap()
                    ),
                    Err(reason) => reason.clone(),
                }
            );
            // Anything unexpected ends the trials rather than risking the next one.
            result.unwrap();
        }
    }

    /// Returns Home by Leap: `HOME_FILE=<file>`. With `NEW_HOME=[x,y,z]` it flies to that point
    /// and saves it as Home.
    #[test]
    #[ignore = "flies the real ship"]
    fn flies_home() {
        let file = std::env::var("HOME_FILE").expect("Set HOME_FILE.");
        let file = Path::new(&file);
        let log = flight_log(&file.with_file_name("training"));
        let ship = call("get_ship_state", json!({})).unwrap();
        let saved = home::load(file).unwrap().expect("Home is unset.");
        let new = std::env::var("NEW_HOME")
            .ok()
            .map(|text| vector(&serde_json::from_str(&text).unwrap()).unwrap());
        let point = new.unwrap_or_else(|| saved.position_in(&ship).unwrap());
        let result = FlightPath::default().fly_home(&call, point, &log);
        log("outcome", json!(result));
        println!("{result:?}");
        result.unwrap();
        if new.is_some() {
            println!("{:?}", home::set(&call, file));
        }
    }

    /// Runs Fly to without the overlay: `BALL=<id> GAP=<m> HOME_FILE=<file>`.
    #[test]
    #[ignore = "flies the real ship"]
    fn flies_to_an_object() {
        let setting = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("Set {name}."));
        let folder = Path::new(&setting("HOME_FILE")).with_file_name("training");
        let log = flight_log(&folder);
        let ball = setting("BALL");
        let home = home::load(Path::new(&setting("HOME_FILE")))
            .unwrap()
            .and_then(|home| {
                home.position_in(&call("get_ship_state", json!({})).unwrap())
                    .ok()
            });
        let started = Instant::now();
        let result = FlightPath::default().fly(
            &call,
            &ball,
            setting("GAP").parse().unwrap(),
            &Value::Null,
            home,
            &log,
        );
        log("outcome", json!(result));
        let range = call("get_direction", json!({"ball_id": ball})).unwrap()["distance"].clone();
        println!(
            "{result:?} after {:.0} s, {range} m away",
            started.elapsed().as_secs_f64()
        );
        result.unwrap();
    }

    /// Runs a panel exercise without the overlay, with the same checks and log:
    /// `EXERCISE=approach SITE=<id> HOME_FILE=<file> cargo test flies_an_exercise -- --ignored`.
    #[test]
    #[ignore = "flies the real ship"]
    fn flies_an_exercise() {
        let setting = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("Set {name}."));
        let exercise = serde_json::from_value(json!(setting("EXERCISE"))).unwrap();
        let home = std::path::PathBuf::from(setting("HOME_FILE"));
        let training = Training::default();
        let outcome = supervise(
            &training,
            &FlightPath::default(),
            &home,
            &home.with_file_name("training"),
            exercise,
            std::env::var("SITE").ok(),
            std::env::var("ROCK").ok(),
        );
        println!("{:#?}\n{outcome:?}", lock(&training.0).notes);
        assert_eq!(outcome.as_deref(), Ok("Exercise complete."));
    }
}
