//! Docks the ship at The Rusty Thruster, docking clamp to docking clamp.
use crate::{
    flight_path::FlightPath,
    route_safety::{Point, Reply, Send, add, dot, norm, scale, ship_position, sub, vector},
    training::fly_to_object,
};
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};

/// The Rusty Thruster's stable assembly ID.
pub const PUB: u64 = 1_000_001_838_362;
/// How close the ship flies before it reads the ports. The game lists them within 250 m.
const LISTING: f64 = 100.;
/// The start of the straight run in, from the pub's centre.
const ABOVE: f64 = 170.;
/// Keeps the way around the pub outside its hull, which reaches about 100 m from the centre.
const AROUND: f64 = 200.;
const CLEAR: f64 = 120.;
/// How far the ship moves off after undocking, to leave the latch free for others.
const LEAVE: f64 = 600.;
/// Width of the way ahead that must be clear, about twice the ship's.
const WIDTH: f64 = 80.;

enum End {
    /// The pilot has the ship. Send nothing more.
    Pilot(String),
    Failed(String),
}

impl From<String> for End {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

type Step<T> = Result<T, End>;

#[derive(PartialEq)]
enum Seen {
    Aligned,
    Docked,
}

pub struct Docking<'a> {
    pub path: &'a FlightPath,
    pub send: Send<'a>,
    pub log: &'a dyn Fn(&str, Value),
    /// Time between readings. The game can describe the previous order for ten of them.
    pub pace: Duration,
}

/// The one free pair in the docking lane. Section connectors would merge the ships instead.
fn clamps(ports: &Value) -> Result<(Value, Value), String> {
    let lane = ports["lanes"]
        .as_array()
        .and_then(|lanes| lanes.iter().find(|lane| lane["kind"] == "dock"))
        .ok_or("No free docking latch was found at the pub. It may be in use.")?;
    let ready = |side: &str| {
        lane[side]
            .as_array()
            .and_then(|ports| ports.iter().find(|port| port["mark"] == "ready"))
    };
    let target = ready("target_ports")
        .ok_or("The pub's docking latch is not free. It may be in use or offline.")?;
    let own = ready("ship_ports").ok_or("The ship's docking latch is not ready.")?;
    if own["facing"] != "y-" {
        return Err("The ship's docking latch does not face aft.".to_owned());
    }
    Ok((own["port"].clone(), target["port"].clone()))
}

/// Whether the ship is close enough to the line straight out of the latch to back in as it is.
fn in_line(centre: Point, roof: Point, here: Point) -> bool {
    let offset = sub(here, centre);
    let height = dot(offset, roof);
    norm(sub(offset, scale(roof, height))) < 0.2 * height
}

/// Points to fly through to reach the spot above the latch without crossing the pub.
fn way_above(centre: Point, roof: Point, here: Point) -> Vec<Point> {
    let above = add(centre, scale(roof, ABOVE));
    let line = sub(above, here);
    let along = (dot(sub(centre, here), line) / dot(line, line).max(1.)).clamp(0., 1.);
    if norm(sub(add(here, scale(line, along)), centre)) >= CLEAR {
        return vec![above];
    }
    let offset = sub(here, centre);
    let mut side = sub(offset, scale(roof, dot(offset, roof)));
    if norm(side) < 10. {
        // Straight below the latch any side will do.
        let axis = if roof[0].abs() < 0.7 {
            [1., 0., 0.]
        } else {
            [0., 1., 0.]
        };
        side = sub(axis, scale(roof, dot(axis, roof)));
    }
    vec![add(centre, scale(side, AROUND / norm(side))), above]
}

impl Docking<'_> {
    pub fn run(&self, home: Option<Point>) -> Reply {
        let _active = self.path.begin()?;
        self.finish(self.dock(home), true)
    }

    /// Undocks and moves off along the ship's nose.
    pub fn undock(&self) -> Reply {
        let _active = self.path.begin()?;
        self.finish(self.leave(), false)
    }

    fn finish(&self, result: Step<()>, docked: bool) -> Reply {
        match result {
            Ok(()) => {
                (self.log)("docked", json!(docked));
                Ok(json!({"docked": docked}))
            }
            Err(End::Pilot(reason)) => {
                (self.log)("pilot", json!(reason));
                Err(format!("{reason} You have control."))
            }
            Err(End::Failed(reason)) => {
                (self.log)("failed", json!(reason));
                // The Stop button has already stopped the ship. Only the docking plan is left.
                let stopped = self.path.cancelled() || (self.send)("stop", json!({})).is_ok();
                let _ = (self.send)("cancel_docking", json!({}));
                Err(if stopped {
                    reason
                } else {
                    format!("{reason} Stop was unconfirmed. Stop the ship in-game.")
                })
            }
        }
    }

    fn leave(&self) -> Step<()> {
        self.path.set_phase("Undocking");
        let hull = self.hull()?;
        self.path.write(self.send, "undock", json!({}))?;
        let started = Instant::now();
        // The game lifts the ship off for a few seconds before it can fly.
        loop {
            thread::sleep(self.pace * 10);
            let docked = self.read("get_dock_status", json!({}))?["docked"] == true;
            let speed = self.read("get_ship_state", json!({}))?["speed"].as_f64();
            if !docked && speed.is_some_and(|speed| speed < 1.) {
                break;
            }
            if started.elapsed() > Duration::from_secs(30) {
                return Err("The ship did not undock in time.".to_owned().into());
            }
        }
        let flight = self.read("get_flight_input", json!({}))?;
        let steered = |axis: &str| {
            flight[axis]
                .as_f64()
                .is_some_and(|value| value.abs() > 0.01)
        };
        if flight["guided"]["flight"].is_string()
            || ["pitch", "yaw", "roll"].into_iter().any(steered)
        {
            return Err(End::Pilot("Undocked.".to_owned()));
        }
        let nose = vector(&flight["forward"])
            .ok_or_else(|| "Undocked. The ship's heading is unavailable.".to_owned())?;
        let look = json!({"directions": "six", "reach": LEAVE + 100., "width": WIDTH});
        let around = self.read("look_around", look)?;
        let clear = around["looks"]
            .as_array()
            .and_then(|looks| looks.iter().find(|look| look["name"] == "ahead"))
            .is_some_and(|ahead| ahead["distance"].is_null());
        if !clear {
            let reason = "Undocked. The way ahead is not clear, so move away yourself.";
            return Err(reason.to_owned().into());
        }
        self.path.set_phase("Clearing the approach");
        self.fly(add(ship_position(self.send)?, scale(nose, LEAVE)), hull)
    }

    fn read(&self, name: &str, arguments: Value) -> Reply {
        if self.path.cancelled() {
            return Err("Docking was stopped.".to_owned());
        }
        (self.send)(name, arguments)
    }

    fn hull(&self) -> Result<f64, String> {
        self.read("get_vitals", json!({}))?["hull_damage"]
            .as_f64()
            .ok_or_else(|| "The hull reading is unavailable.".to_owned())
    }

    fn check_hull(&self, before: f64) -> Result<(), String> {
        if self.hull()? > before + 0.01 {
            return Err("The hull was hit. Docking was stopped.".to_owned());
        }
        Ok(())
    }

    /// Distance to the pub's hull and the position of its centre.
    fn pub_at(&self, ball: &str) -> Result<(f64, Point), String> {
        let bearing = self.read("get_direction", json!({"ball_id": ball}))?;
        let missing = "The pub's position is unavailable.";
        let direction = vector(&bearing["direction"]).ok_or(missing)?;
        let range = bearing["distance"].as_f64().ok_or(missing)?;
        let centre = bearing["centre_distance"].as_f64().ok_or(missing)?;
        let here = ship_position(self.send)?;
        Ok((range, add(here, scale(direction, centre / norm(direction)))))
    }

    fn dock(&self, home: Option<Point>) -> Step<()> {
        self.path.set_phase("Finding the pub");
        let nearby = self.read("list_nearby", json!({"mine": true, "distance": 300_000}))?;
        let ball = nearby["objects"]
            .as_array()
            .and_then(|objects| objects.iter().find(|object| object["item_id"] == PUB))
            .and_then(|object| object["ball_id"].as_str())
            .ok_or_else(|| "The Rusty Thruster is not within 300 km.".to_owned())?
            .to_owned();
        if self.pub_at(&ball)?.0 > LISTING + 10. {
            fly_to_object(self.path, self.send, self.log, &ball, LISTING, home)
                .map_err(End::Pilot)?;
        }
        let hull = self.hull()?;

        // Only the turn toward the latch shows which way it faces.
        self.path.set_phase("Finding the latch");
        let pair = clamps(&self.read("list_dock_ports", json!({"ball_id": ball}))?)?;
        self.order(&ball, &pair)?;
        let near = self.pub_at(&ball)?.0 < 60.;
        if self.follow(hull, Some(near))? == Seen::Docked {
            return Ok(());
        }
        let roof = vector(&self.read("get_flight_input", json!({}))?["forward"])
            .ok_or_else(|| "The ship's heading is unavailable.".to_owned())?;
        let centre = self.pub_at(&ball)?.1;
        if in_line(centre, roof, ship_position(self.send)?) {
            self.path.set_phase("Reversing onto the latch");
            self.follow(hull, None)?;
            return Ok(());
        }
        self.path.write(self.send, "stop", json!({}))?;
        self.path.write(self.send, "cancel_docking", json!({}))?;
        thread::sleep(self.pace * 10);

        self.path.set_phase("Lining up with the latch");
        let centre = self.pub_at(&ball)?.1;
        let way = way_above(centre, roof, ship_position(self.send)?);
        (self.log)("line_up", json!({"roof": roof, "way": way}));
        for point in way {
            self.fly(point, hull)?;
        }

        self.path.set_phase("Reversing onto the latch");
        if clamps(&self.read("list_dock_ports", json!({"ball_id": ball}))?)? != pair {
            return Err("The docking latches changed.".to_owned().into());
        }
        self.order(&ball, &pair)?;
        self.follow(hull, None)?;
        Ok(())
    }

    fn order(&self, ball: &str, pair: &(Value, Value)) -> Result<(), String> {
        let order = json!({"ball_id": ball, "ship_port": pair.0, "target_port": pair.1});
        (self.log)("dock", order.clone());
        self.path.write(self.send, "dock", order).map(|_| ())
    }

    fn fly(&self, [x, y, z]: Point, hull: f64) -> Step<()> {
        let order = json!({"ball_id": 0, "x": x, "y": y, "z": z, "distance": 5, "go_around": true});
        self.path.write(self.send, "fly_to", order)?;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(120) {
            self.check_hull(hull)?;
            let guided = self.read("get_flight_input", json!({}))?["guided"].take();
            if guided["flight"].is_null() && started.elapsed() >= self.pace * 10 {
                let end = guided["last_end"].as_str().unwrap_or("unknown");
                return if end.starts_with("arrived") {
                    Ok(())
                } else if end.starts_with("blocked") {
                    Err(End::Failed("The way is blocked.".to_owned()))
                } else {
                    Err(End::Pilot(format!("Guided flight ended · {end}.")))
                };
            }
            thread::sleep(self.pace);
        }
        Err(End::Failed("The flight took too long.".to_owned()))
    }

    /// Follows the game's run in until it docks. `turning` ends it once the latches face each
    /// other, and says whether the ship is too near the pub to turn.
    fn follow(&self, hull: f64, turning: Option<bool>) -> Step<Seen> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(120) {
            let status = self.read("get_dock_status", json!({}))?;
            if status["docked"] == true {
                return Ok(Seen::Docked);
            }
            self.check_hull(hull)?;
            let (gap, tilt) = (status["gap"].as_f64(), status["tilt_degrees"].as_f64());
            (self.log)(
                "approach",
                json!({"gap": gap, "tilt": tilt, "magnet": status["magnet"]}),
            );
            if let (Some(near), Some(gap), Some(tilt)) = (turning, gap, tilt) {
                if tilt < 2. {
                    return Ok(Seen::Aligned);
                }
                if (near && tilt > 20.) || gap < 40. {
                    return Err(End::Failed(
                        "Too close to the pub to turn. Move 100 m away and try again.".to_owned(),
                    ));
                }
            }
            let approach = &status["approach"];
            if approach["ended"] == true && started.elapsed() >= self.pace * 10 {
                match approach["state"].as_str().unwrap_or("unknown") {
                    // The clamp still has to seat the ship.
                    "captured" | "docked" => {}
                    "cancelled" if self.path.cancelled() => {
                        return Err(End::Failed("Docking was stopped.".to_owned()));
                    }
                    "cancelled" => {
                        return Err(End::Pilot("Docking was cancelled in the game.".to_owned()));
                    }
                    state => {
                        let state = state.replace('_', " ");
                        return Err(End::Failed(format!("The docking run ended · {state}.")));
                    }
                }
            }
            thread::sleep(self.pace);
        }
        Err(End::Failed("Docking was not completed in time.".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const ROOF: Point = [0., 0., 1.];

    /// A ship near a pub at the origin whose latch faces along `ROOF`.
    struct Game {
        position: Point,
        mark: &'static str,
        /// The mark once the ship has lined up.
        later: &'static str,
        run_in: &'static str,
        hull: f64,
        docks: usize,
        polls: usize,
        orders: Vec<String>,
        closest: f64,
        docked: bool,
        ahead: Value,
    }

    impl Game {
        fn at(position: Point) -> Self {
            Self {
                position,
                mark: "ready",
                later: "ready",
                run_in: "docked",
                hull: 0.,
                docks: 0,
                polls: 0,
                orders: Vec::new(),
                closest: f64::INFINITY,
                docked: false,
                ahead: Value::Null,
            }
        }

        fn answer(&mut self, name: &str, args: &Value) -> Reply {
            let writes = ["dock", "stop", "cancel_docking", "fly_to", "undock"];
            if writes.contains(&name) {
                self.orders.push(name.to_owned());
            }
            Ok(match name {
                "list_nearby" => json!({"objects": [{"item_id": PUB, "ball_id": "7"}]}),
                "get_direction" => {
                    let centre = norm(self.position);
                    json!({"direction": scale(self.position, -1. / centre),
                        "centre_distance": centre, "distance": (centre - 100.).max(0.)})
                }
                "get_ship_state" => json!({"position": self.position, "speed": 0.}),
                "get_vitals" => json!({"hull_damage": self.hull}),
                "list_dock_ports" => {
                    let mark = if self.docks == 0 {
                        self.mark
                    } else {
                        self.later
                    };
                    json!({"lanes": [
                        {"kind": "connect",
                            "ship_ports": [{"mark": "ready", "facing": "y-", "port": [5, 1]}],
                            "target_ports": [{"mark": "ready", "port": [6, 1]}]},
                        {"kind": "dock",
                            "ship_ports": [{"mark": "ready", "facing": "y-", "port": [1, 0]}],
                            "target_ports": [{"mark": mark, "port": [2, 0]}]},
                    ]})
                }
                "dock" => {
                    assert_eq!(
                        (&args["ship_port"], &args["target_port"]),
                        (&json!([1, 0]), &json!([2, 0]))
                    );
                    self.docks += 1;
                    self.polls = 0;
                    json!({})
                }
                "undock" => {
                    self.docked = false;
                    json!({})
                }
                "look_around" => {
                    json!({"looks": [{"name": "ahead", "distance": self.ahead}]})
                }
                "get_dock_status" if self.docks == 0 => json!({"docked": self.docked}),
                "get_dock_status" => {
                    self.polls += 1;
                    if self.docks == 1 && self.polls < 9 {
                        let tilt = 90. / self.polls as f64 - 20.;
                        json!({"docked": false, "gap": 200., "tilt_degrees": tilt.max(0.),
                            "approach": {"state": "approaching", "ended": false}})
                    } else if self.polls < 3 {
                        json!({"docked": false, "gap": 60., "tilt_degrees": 0.1,
                            "approach": {"state": "approaching", "ended": false}})
                    } else {
                        json!({"docked": self.run_in == "docked", "gap": 20., "tilt_degrees": 0.1,
                            "approach": {"state": self.run_in, "ended": true}})
                    }
                }
                "fly_to" => {
                    let to = [0, 1, 2].map(|i| args[["x", "y", "z"][i]].as_f64().unwrap());
                    for step in 0..=100 {
                        let part = scale(sub(to, self.position), f64::from(step) / 100.);
                        self.closest = self.closest.min(norm(add(self.position, part)));
                    }
                    self.position = to;
                    json!({})
                }
                "get_flight_input" => {
                    json!({"forward": ROOF, "guided": {"flight": null, "last_end": "arrived"}})
                }
                "stop" | "cancel_docking" => json!({}),
                _ => panic!("Unexpected command {name}"),
            })
        }
    }

    fn dock(game: Game) -> (Reply, Game) {
        let game = RefCell::new(game);
        let path = FlightPath::default();
        let result = Docking {
            path: &path,
            send: &|name, args| game.borrow_mut().answer(name, &args),
            log: &|_, _| (),
            pace: Duration::ZERO,
        }
        .run(None);
        (result, game.into_inner())
    }

    #[test]
    fn docks_latch_to_latch_from_straight_above() {
        let (result, game) = dock(Game::at([150., 0., 120.]));
        assert_eq!(result.unwrap()["docked"], true);
        assert_eq!(game.position, [0., 0., ABOVE]);
        assert_eq!(
            game.orders,
            ["dock", "stop", "cancel_docking", "fly_to", "dock"]
        );
    }

    #[test]
    fn a_ship_already_in_line_backs_in_without_stopping() {
        let (result, game) = dock(Game::at([20., 0., 200.]));
        assert!(result.is_ok());
        assert_eq!(game.orders, ["dock"]);
        // The same line below the pub is the wrong side of the latch.
        assert!(!in_line([0.; 3], ROOF, [0., 0., -200.]));
    }

    fn undock(ahead: Value) -> (Reply, Game) {
        let mut game = Game::at([0., 5., 39.]);
        game.docked = true;
        game.ahead = ahead;
        let game = RefCell::new(game);
        let path = FlightPath::default();
        let docking = Docking {
            path: &path,
            send: &|name, args| game.borrow_mut().answer(name, &args),
            log: &|_, _| (),
            pace: Duration::ZERO,
        };
        let result = docking.undock();
        (result, game.into_inner())
    }

    #[test]
    fn undocking_moves_clear_of_the_latch() {
        let (result, game) = undock(Value::Null);
        assert_eq!(result.unwrap()["docked"], false);
        assert_eq!(game.orders, ["undock", "fly_to"]);
        assert_eq!(game.position, [0., 5., 39. + LEAVE]);
    }

    #[test]
    fn undocking_stays_put_when_something_is_ahead() {
        let (result, game) = undock(json!(300.));
        assert!(result.unwrap_err().contains("not clear"));
        assert!(!game.orders.contains(&"fly_to".to_owned()));
    }

    #[test]
    fn goes_around_the_pub_from_below() {
        for start in [[0., 0., -200.], [30., 0., -190.], [0., 150., -130.]] {
            let (result, game) = dock(Game::at(start));
            assert!(result.is_ok());
            assert!(norm(sub(game.position, [0., 0., ABOVE])) < 0.001);
            assert!(game.closest >= CLEAR, "{}", game.closest);
        }
    }

    #[test]
    fn a_taken_latch_is_reported_and_nothing_else_is_connected() {
        let mut game = Game::at([150., 0., 120.]);
        game.mark = "blocked";
        let (result, game) = dock(game);
        assert!(result.unwrap_err().contains("not free"));
        assert!(!game.orders.contains(&"dock".to_owned()));

        let mut game = Game::at([150., 0., 120.]);
        game.later = "blocked";
        let (result, game) = dock(game);
        assert!(result.unwrap_err().contains("not free"));
        assert_eq!(game.docks, 1, "Only the turn that finds the latch");
        assert_eq!(game.orders[4..], ["stop", "cancel_docking"]);
    }

    #[test]
    fn a_blocked_run_in_stops_and_a_pilots_cancel_does_not() {
        let mut game = Game::at([150., 0., 120.]);
        game.run_in = "blocked";
        let (result, game) = dock(game);
        assert!(result.unwrap_err().contains("blocked"));
        assert_eq!(game.orders[5..], ["stop", "cancel_docking"]);

        let mut game = Game::at([150., 0., 120.]);
        game.run_in = "cancelled";
        let (result, game) = dock(game);
        assert!(result.unwrap_err().contains("You have control"));
        assert_eq!(game.orders.len(), 5);
    }

    #[test]
    fn stop_ends_docking_and_clears_the_plan() {
        let game = RefCell::new(Game::at([150., 0., 120.]));
        let path = FlightPath::default();
        let send = |name: &str, args: Value| {
            if name == "get_dock_status" && game.borrow().docks == 2 {
                path.cancel();
            }
            game.borrow_mut().answer(name, &args)
        };
        let docking = Docking {
            path: &path,
            send: &send,
            log: &|_, _| (),
            pace: Duration::ZERO,
        };
        assert!(docking.run(None).unwrap_err().contains("stopped"));
        assert_eq!(game.borrow().orders[5..], ["cancel_docking"]);
    }

    #[test]
    fn a_hit_to_the_hull_stops_docking() {
        let game = RefCell::new(Game::at([150., 0., 120.]));
        let path = FlightPath::default();
        let send = |name: &str, args: Value| {
            if game.borrow().docks == 2 {
                game.borrow_mut().hull = 0.2;
            }
            game.borrow_mut().answer(name, &args)
        };
        let docking = Docking {
            path: &path,
            send: &send,
            log: &|_, _| (),
            pace: Duration::ZERO,
        };
        assert!(docking.run(None).unwrap_err().contains("hull"));
        assert_eq!(game.borrow().orders[5..], ["stop", "cancel_docking"]);
    }
}
