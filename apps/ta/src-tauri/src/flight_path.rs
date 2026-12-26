use crate::continuity::ready_leap_id;
use crate::route_safety::{
    Destination, Point, Reply, Send, Traffic, add, check_course, check_heading, dot, norm, scale,
    ship_position, sub, unit, vector,
};
use crate::training::{flee, fly_home, fly_to_object};
use serde_json::{Value, json};
use std::{
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const ALIGN_TIMEOUT: Duration = Duration::from_secs(12);
const FLIP_TIMEOUT: Duration = Duration::from_secs(12);
/// Destinations lie much farther apart than this, and repositioning moves the ship much less.
const SAME_PLOT: f64 = 1_000_000.;
/// How far the emitters may sit off the plot before the lane scan is trusted, in radians.
const AIM_TOLERANCE: f64 = 0.0045;
/// Longest wait for a started cast to charge, travel and land.
const CAST_TIMEOUT: Duration = Duration::from_secs(120);
pub const LEAP_MISFIRE: &str = "The game did not engage Leap.";
pub const CAST_STOPPED: &str = "The cast was stopped before it departed.";
pub const PLOT_CHANGED: &str = "The plotted cast destination changed.";
const SAMPLE: Duration = Duration::from_millis(250);
const BOOST: Duration = Duration::from_millis(250);
const BRAKE_BOOST: Duration = Duration::from_millis(100);
const CLEARANCE: f64 = 20_000.;
const RETRO_WAYPOINT: f64 = 10_000.;
const RETRO_ALIGNMENT: f64 = -0.995;
const MIN_BRAKE_BOOST_SPEED: f64 = 3_000.;

const GUIDED_POLL: Duration = Duration::from_secs(2);

pub fn brake_input(brake: u8) -> Value {
    json!({"brake":brake,"pitch":0,"yaw":0,"roll":0,"vertical_strafe":0,"horizontal_strafe":0})
}

#[derive(Default)]
pub struct FlightPath {
    commands: Mutex<()>,
    active: Mutex<Option<Plan>>,
    route: Mutex<Option<Route>>,
    // Kept after preparation ends so Stop can still cancel a cast the pilot has yet to complete.
    plotted: Mutex<Option<CastTarget>>,
    // Set while Continuity's own cast may be charging.
    launching: AtomicBool,
}

/// What to do about the first 50 km of a cast.
#[derive(Clone, Copy, PartialEq)]
pub enum Lane {
    /// Move sideways when a surface or hostile is in the way.
    Reposition,
    /// Refuse when a surface or hostile is in the way.
    Hold,
    /// Refuse only for surfaces, since waiting beside a hostile is worse than casting past it.
    Escape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CastTarget {
    /// A cast target ID and its listed distance.
    Site(String, Option<f64>),
    Point(Point),
}

impl CastTarget {
    fn plot(&self, send: Send) -> Result<Value, String> {
        match self {
            Self::Site(id, _) => Ok(json!({"target_id": id, "align": true})),
            Self::Point(point) => {
                let [x, y, z] = *point;
                let distance = norm(sub(*point, ship_position(send)?));
                Ok(json!({
                    "target_id": 0, "distance": distance, "x": x, "y": y, "z": z, "align": true
                }))
            }
        }
    }

    /// The game's plot names no target, so recognise it by its length. An unreadable length counts
    /// as a match, which lets Stop err towards cancelling.
    fn matches(&self, send: Send, plot: &Value) -> Result<bool, String> {
        let expected = match self {
            Self::Site(_, distance) => *distance,
            Self::Point(point) => Some(norm(sub(*point, ship_position(send)?))),
        };
        let plotted = plot["quote"]["distance"].as_f64();
        Ok(expected
            .zip(plotted)
            .is_none_or(|(a, b)| (a - b).abs() <= SAME_PLOT))
    }
}

#[derive(Clone, serde::Serialize)]
pub struct Route {
    target: String,
    gap: f64,
    waypoint: Option<[f64; 3]>,
    braking_waypoint: Option<[f64; 3]>,
}

struct Plan {
    phase: &'static str,
    cancelled: bool,
}

pub struct Active<'a>(&'a FlightPath);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.braking_waypoint(None);
        *lock(&self.0.active) = None;
    }
}

impl FlightPath {
    pub fn begin(&self) -> Result<Active<'_>, String> {
        let mut active = lock(&self.active);
        if active.is_some() {
            return Err("A guided flight sequence is already running.".to_owned());
        }
        *active = Some(Plan {
            phase: "Checking the route",
            cancelled: false,
        });
        *lock(&self.route) = None;
        Ok(Active(self))
    }

    pub fn phase(&self) -> Option<&'static str> {
        lock(&self.active).as_ref().map(|plan| plan.phase)
    }

    pub fn route(&self) -> Option<Route> {
        lock(&self.route).clone()
    }

    pub fn cancel(&self) {
        if let Some(plan) = lock(&self.active).as_mut() {
            plan.cancelled = true;
            plan.phase = "Stopping";
        }
    }

    pub fn stop(&self, send: Send) -> Reply {
        self.cancel();
        let _command = lock(&self.commands);
        // Each game call takes over a second, so abort our own charging cast before anything else.
        let aborted = self
            .launching
            .swap(false, Ordering::SeqCst)
            .then(|| send("cast_abort", json!({})).ok())
            .flatten();
        let stopped = send("stop", json!({}));
        if stopped.is_ok() {
            *lock(&self.route) = None;
        }
        // A refused Stop must not leave the prepared cast to charge.
        let cast = if let Some(reply) = aborted {
            drop_plot(send, &reply);
            *lock(&self.plotted) = None;
            Ok(Some("cancelled"))
        } else {
            self.cancel_cast(send)
        };
        match (stopped, cast) {
            (Ok(_), Ok(cast)) => Ok(json!({"cast": cast})),
            (Ok(_), Err(error)) => Err(format!(
                "Stop was sent. The cast could not be cancelled, so cancel it in-game. {error}"
            )),
            (Err(error), Ok(Some("cancelled"))) => {
                Err(format!("{error} The prepared cast was cancelled."))
            }
            (Err(error), Ok(_)) => Err(error),
            (Err(stop), Err(cast)) => Err(format!(
                "{stop} The cast could not be cancelled, so cancel it in-game. {cast}"
            )),
        }
    }

    /// Cancels the cast Continuity plotted, including while it charges. Other plots are left alone.
    fn cancel_cast(&self, send: Send) -> Result<Option<&'static str>, String> {
        let Some(target) = lock(&self.plotted).clone() else {
            return Ok(None);
        };
        let status = send("get_cast_status", json!({}))?;
        // Cancel when the ship's position is unreadable, rather than leave a cast to charge.
        let replaced = !target.matches(send, &status["plot"]).unwrap_or(true);
        let outcome = if replaced {
            None
        } else if cast_departed(&status) {
            Some("underway")
        } else if status["charging"] == true || status["plotted"] == true {
            drop_plot(send, &send("cast_abort", json!({}))?);
            Some("cancelled")
        } else {
            None
        };
        *lock(&self.plotted) = None;
        Ok(outcome)
    }

    pub fn manual(&self, action: impl FnOnce() -> Reply) -> Reply {
        let _command = lock(&self.commands);
        if self.phase().is_some() {
            return Err("Stop the guided flight before taking manual control.".to_owned());
        }
        let response = action()?;
        *lock(&self.route) = None;
        Ok(response)
    }

    pub fn fly(
        &self,
        send: Send,
        ball: &str,
        gap: f64,
        object: &Value,
        home: Option<Point>,
        log: &dyn Fn(&str, Value),
    ) -> Reply {
        let _active = self.begin()?;
        if crate::pilot::calibrated(&send("get_ship_state", json!({}))?) {
            return fly_to_object(self, send, log, ball, gap, home);
        }
        let destination = Destination::Object(ball, gap);
        self.avoid_hostiles(send, ball, gap, destination)?;
        self.set_phase("Aligning for Leap");
        let guarded = |name: &str, args: Value| self.guarded_send(send, name, args);
        let result = self.fly_target(
            &guarded,
            ball,
            gap,
            object["distance"].as_f64().unwrap_or(0.),
            object["category_id"] == 25,
            ready_leap_id,
        )?;
        if result["cancelled"] != true && result["resumed"] != false {
            self.set_phase("Flying to target");
            self.await_leg(send, destination, false)?;
        }
        Ok(result)
    }

    /// Returns to a Home within Leap range.
    pub fn fly_home(&self, send: Send, home: Point, log: &dyn Fn(&str, Value)) -> Reply {
        let _active = self.begin()?;
        fly_home(self, send, log, home)?;
        Ok(json!({"arrival": {"outcome": "arrived", "text": "Back at Home by Leap."}}))
    }

    /// Ends whatever the ship is doing and gets it away from danger.
    pub fn flee(&self, send: Send, home: Option<Point>, log: &dyn Fn(&str, Value)) -> Reply {
        if self.phase().is_some() {
            // The escape gives its own orders, so a refused Stop is no reason to stay.
            let _ = self.stop(send);
        }
        let until = Instant::now() + Duration::from_secs(10);
        while self.phase().is_some() && Instant::now() < until {
            thread::sleep(Duration::from_millis(50));
        }
        let _active = self.begin()?;
        flee(self, send, log, home)
    }

    fn fly_target(
        &self,
        send: Send,
        ball: &str,
        gap: f64,
        nearby_distance: f64,
        asteroid: bool,
        leap: impl Fn(&Value) -> Option<Value>,
    ) -> Reply {
        let go = json!({"ball_id": ball, "distance": gap});
        let initial = self.write(send, "fly_to", go.clone())?;
        if initial["issued"] != true {
            return Err("The game did not confirm the approach order.".to_owned());
        }
        self.record_route(ball, gap, None);
        if !asteroid && nearby_distance - gap < CLEARANCE {
            return Ok(json!({"leap": false}));
        }

        let abilities = send("list_abilities", json!({})).unwrap_or(Value::Null);
        let module = leap(&abilities);
        let Some(module) = module else {
            return Ok(json!({"leap": false}));
        };
        if !self.await_heading(send, ball, gap, if asteroid { 2_800. } else { CLEARANCE }) {
            return Ok(json!({"leap": false, "cancelled": self.cancelled()}));
        }
        let ship = send("get_ship_state", json!({})).unwrap_or(Value::Null);
        let Some(cruise_speed) = ship["max_speed"].as_f64().filter(|speed| *speed > 0.) else {
            return Ok(json!({"leap": false}));
        };
        if !send("get_flight_input", json!({})).is_ok_and(|flight| object_flight(&flight, ball)) {
            return Ok(json!({"leap": false, "cancelled": true}));
        }
        if asteroid && nearby_distance - gap < CLEARANCE {
            return Ok(json!({"leap": false}));
        }
        self.set_phase("Leap boost");
        if let Err(reason) = self.pulse(send, &module, BOOST) {
            return Err(stop_message(&reason, self.write(send, "stop", json!({}))));
        }
        if !self.can_resume(send)? {
            return Ok(json!({"leap": true, "resumed": false}));
        }

        let ship = send("get_ship_state", json!({})).unwrap_or(Value::Null);
        let mut brake_leap = false;
        if !slowed(&ship, cruise_speed) {
            let Some(point) = retro_waypoint(&ship) else {
                self.write(send, "stop", json!({}))?;
                return Err(
                    "Ship velocity was unavailable after Leap. Stop was requested.".to_owned(),
                );
            };
            self.set_phase("Flipping to brake");
            let retro = self.write(
                send,
                "fly_to",
                json!({
                    "ball_id": 0, "x": point[0], "y": point[1], "z": point[2], "distance": 100
                }),
            );
            if !retro.is_ok_and(|value| value["issued"] == true) {
                self.write(send, "stop", json!({}))?;
                return Err(
                    "The game did not accept the braking course. Stop was requested.".to_owned(),
                );
            }
            self.braking_waypoint(Some(point));
            match self.await_retrograde(send, &module, &leap, cruise_speed) {
                Retro::Ready => {
                    if !send("get_flight_input", json!({}))
                        .is_ok_and(|flight| point_flight(&flight))
                    {
                        return Ok(json!({"leap": true, "resumed": false}));
                    }
                    self.set_phase("Leap braking");
                    if let Err(reason) = self.pulse(send, &module, BRAKE_BOOST) {
                        return Err(stop_message(&reason, self.write(send, "stop", json!({}))));
                    }
                    if !self.can_resume(send)? {
                        return Ok(json!({"leap": true, "resumed": false}));
                    }
                    brake_leap = true;
                }
                Retro::Slowed => {}
                Retro::Abandoned => return Ok(json!({"leap": true, "resumed": false})),
                Retro::TimedOut => {
                    self.write(send, "stop", json!({}))?;
                    return Err(
                        "The braking alignment did not settle. Stop was requested.".to_owned()
                    );
                }
            }
        }
        self.set_phase("Resuming approach");
        let resumed = self.write(send, "fly_to", go)?;
        if resumed["issued"] != true {
            return Err("The game did not confirm the final approach.".to_owned());
        }
        self.braking_waypoint(None);
        Ok(json!({"leap": true, "brake_leap": brake_leap, "resumed": true}))
    }

    pub fn fly_offset(
        &self,
        send: Send,
        ball: &str,
        gap: f64,
        position: &Value,
        bearing: &Value,
    ) -> Reply {
        let _active = self.begin()?;
        let waypoint = stand_off_point(gap, position, bearing)?;
        let destination = Destination::Position(waypoint, 25.);
        self.avoid_hostiles(send, ball, gap, destination)?;
        check_course(send, destination)?;
        self.set_phase("Flying to stand-off");
        self.start_point_leg(send, ball, gap, waypoint, 25.)?;
        self.await_leg(send, destination, false)?;
        Ok(json!({"leap": false, "offset": true}))
    }

    pub fn start_point_leg(
        &self,
        send: Send,
        ball: &str,
        gap: f64,
        point: Point,
        tolerance: f64,
    ) -> Result<(), String> {
        let result = self.write(
            send,
            "fly_to",
            Destination::Position(point, tolerance).order(),
        )?;
        if result["issued"] != true {
            return Err("The game did not confirm the requested waypoint.".to_owned());
        }
        self.record_route(ball, gap, Some(point));
        Ok(())
    }

    fn avoid_hostiles(
        &self,
        send: Send,
        ball: &str,
        gap: f64,
        destination: Destination<'_>,
    ) -> Result<(), String> {
        let traffic = Traffic::for_destination(send, destination)?;
        if traffic.clear(traffic.start, traffic.end) {
            return Ok(());
        }
        let waypoint = traffic
            .avoidance_waypoint()
            .ok_or("No checked detour clears the hostile contacts. Choose another route.")?;
        let detour = Destination::Position(waypoint, 250.);
        check_course(send, detour)?;
        self.set_phase("Detouring around hostile contacts");
        self.start_point_leg(send, ball, gap, waypoint, 250.)?;
        self.await_leg(send, detour, false).map(|_| ())
    }

    fn guarded_send(&self, send: Send, command: &str, arguments: Value) -> Reply {
        if command == "activate_module" {
            check_heading(send, CLEARANCE, false)?;
            if self.cancelled() {
                return Err("The flight was stopped.".to_owned());
            }
            let flight = send("get_flight_input", json!({}))?;
            if !self.route().is_some_and(|route| {
                if route.braking_waypoint.is_some() {
                    point_flight(&flight)
                } else {
                    object_flight(&flight, &route.target)
                }
            }) {
                return Err("The guided flight changed before Leap.".to_owned());
            }
        }
        if command == "fly_to" {
            let destination = if let Some(id) = arguments["ball_id"].as_str() {
                Destination::Object(id, arguments["distance"].as_f64().unwrap_or(500.))
            } else {
                let point = [
                    arguments["x"].as_f64(),
                    arguments["y"].as_f64(),
                    arguments["z"].as_f64(),
                ];
                let [Some(x), Some(y), Some(z)] = point else {
                    return Err("The route waypoint is unavailable.".to_owned());
                };
                Destination::Position([x, y, z], 100.)
            };
            if let Err(reason) = check_course(send, destination) {
                // The ship may still be coasting after a Leap or on the preceding leg.
                let stopped = send("stop", json!({}));
                return Err(stop_message(&reason, stopped));
            }
            if self.cancelled() {
                return Err("The flight was stopped.".to_owned());
            }
        }
        send(command, arguments)
    }

    fn await_leg(
        &self,
        send: Send,
        destination: Destination<'_>,
        retry_blocked: bool,
    ) -> Result<(), String> {
        loop {
            if self.cancelled() {
                return Err("The flight was stopped.".to_owned());
            }
            let flight = match send("get_flight_input", json!({})) {
                Ok(flight) => flight,
                Err(reason) => {
                    return Err(stop_message(&reason, self.write(send, "stop", json!({}))));
                }
            };
            let matches = match destination {
                Destination::Object(id, _) => object_flight(&flight, id),
                Destination::Position(..) => point_flight(&flight),
            };
            if !matches {
                let guided = &flight["guided"];
                return match guided["last_end"].as_str() {
                    Some(end) if guided["flight"].is_null() && end.starts_with("arrived") => Ok(()),
                    Some(end)
                        if retry_blocked
                            && guided["flight"].is_null()
                            && end.starts_with("blocked") =>
                    {
                        Ok(())
                    }
                    Some(end) if guided["flight"].is_null() => {
                        Err(format!("Guided flight ended · {end}"))
                    }
                    _ => Err("The guided flight changed.".to_owned()),
                };
            }
            if let Err(reason) = Traffic::for_destination(send, destination).and_then(|traffic| {
                let drift = vector(&flight["velocity"])
                    .map(|velocity| add(traffic.start, scale(velocity, GUIDED_POLL.as_secs_f64())));
                if traffic.clear(traffic.start, traffic.end)
                    && drift.is_none_or(|point| traffic.clear(traffic.start, point))
                {
                    Ok(())
                } else {
                    Err("Hostile contacts cross the current course.".to_owned())
                }
            }) {
                return Err(stop_message(&reason, self.write(send, "stop", json!({}))));
            }
            thread::sleep(GUIDED_POLL);
        }
    }

    /// Plots a cast and checks its local lane. With `launch`, also starts it and follows it to landing.
    pub fn prepare_cast(&self, send: Send, target: &CastTarget, launch: bool) -> Reply {
        let _active = self.begin()?;
        self.cast(send, target, launch, Lane::Reposition)
    }

    /// The cast itself, for a sequence that is already active.
    pub fn cast(&self, send: Send, target: &CastTarget, launch: bool, lane: Lane) -> Reply {
        let status = send("get_cast_status", json!({}))?;
        if cast_underway(&status) {
            return Err("Wait for the current cast to finish.".to_owned());
        }
        let flight = send("get_flight_input", json!({}))?;
        if !flight["guided"]["flight"].is_null() {
            return Err("Stop the current guided flight before preparing a cast.".to_owned());
        }
        let mut moved = false;
        // Try progressively longer routes when the first move exposes another local obstruction.
        for ranges in [
            &[50_000., 75_000., 100_000.][..],
            &[75_000., 100_000., 125_000.],
            &[100_000., 125_000., 150_000.],
            &[],
        ] {
            self.set_phase("Aligning to the cast circle");
            *lock(&self.route) = None;
            let plot = target.plot(send)?;
            // Remember the plot first, since the game can keep it when the reply is lost.
            *lock(&self.plotted) = Some(target.clone());
            self.write(send, "cast_plot", plot)?;
            let (axis, quote) = self.await_cast_alignment(send, target)?;
            let ship = send("get_ship_state", json!({}))?;
            let start = vector(&ship["position"]).ok_or("Ship position is unavailable.")?;
            let radius = ship["radius"]
                .as_f64()
                .filter(|radius| *radius > 0.)
                .ok_or("Ship radius is unavailable.")?;
            let scan = send(
                "look_around",
                json!({"directions":"all", "reach":50_000, "width":radius + 225.}),
            )?;
            let looks = scan["looks"]
                .as_array()
                .ok_or("The cast clearance scan was unavailable.")?;
            let beam = looks
                .iter()
                .find(|row| {
                    vector(&row["direction"])
                        .and_then(unit)
                        .is_some_and(|direction| dot(direction, axis) >= 0.99999)
                })
                .ok_or("No clearance beam lines up with the cast direction.")?;
            let traffic = Traffic::scan(send, start, add(start, scale(axis, 50_000.)), 200_000.)?;
            let clear = beam.get("distance").is_some_and(Value::is_null)
                || matches!(target, CastTarget::Site(id, _) if cast_id_matches(&beam["ball_id"], id));
            if clear && (lane == Lane::Escape || traffic.clear(traffic.start, traffic.end)) {
                let arrival = if launch {
                    self.launch_cast(send, &quote)?
                } else {
                    Value::Null
                };
                return Ok(json!({"moved": moved, "quote": quote, "arrival": arrival}));
            }
            if lane != Lane::Reposition {
                return Err("The local cast lane is blocked.".to_owned());
            }
            let waypoint = cast_waypoint(&traffic, axis, looks, ranges)
                .ok_or("No checked reposition gives a clear approach to the cast circle.")?;
            let destination = Destination::Position(waypoint, 250.);
            check_course(send, destination)?;
            self.set_phase("Repositioning for the cast circle");
            self.start_point_leg(send, "", 250., waypoint, 250.)?;
            self.await_leg(send, destination, true)?;
            let location = vector(&send("get_ship_state", json!({}))?["position"])
                .ok_or("Ship position is unavailable.")?;
            moved |= norm(sub(location, start)) > 250.;
        }
        Err("The local cast lane is still blocked.".to_owned())
    }

    fn launch_cast(&self, send: Send, quote: &Value) -> Reply {
        if quote["castable"] != true {
            return Err(quote["why_not"]
                .as_str()
                .unwrap_or("The game reports that this cast is unavailable.")
                .to_owned());
        }
        // The game still calls a cast that is certain to break castable.
        if quote["break_warning"] == true
            || quote["warning"].is_string()
            || quote["arrival"].as_f64().is_none_or(|chance| chance < 0.9)
        {
            return Err("This cast may break on the way, so it was not started.".to_owned());
        }
        self.set_phase("Charging the cast");
        self.launching.store(true, Ordering::SeqCst);
        let landing = self.follow_cast(send);
        // Leave the flag for Stop when it cancelled this cast.
        if !self.cancelled() {
            self.launching.store(false, Ordering::SeqCst);
        }
        landing
    }

    fn follow_cast(&self, send: Send) -> Reply {
        self.write(send, "cast_commit", json!({}))?;
        let until = Instant::now() + CAST_TIMEOUT;
        let mut started = false;
        while !self.cancelled() && Instant::now() < until {
            // A dropped reading does not affect the cast, so keep watching. Until ours starts, the
            // phase still describes the previous cast, which may have landed or been stopped.
            if let Ok(status) = send("get_cast_status", json!({})) {
                let phase = &status["phase"];
                if cast_departed(&status) {
                    started = true;
                    self.set_phase("Casting");
                } else if status["charging"] == true {
                    started = true;
                } else if started && phase["name"] == "stopped" {
                    return Err(CAST_STOPPED.to_owned());
                } else if started && phase["name"] == "landing" && !cast_underway(&status) {
                    *lock(&self.plotted) = None;
                    return Ok(status["arrival"].clone());
                }
            }
            thread::sleep(SAMPLE);
        }
        Err(if self.cancelled() {
            "The cast was stopped."
        } else {
            "The cast was started, but its landing was not confirmed. Check the ship in-game."
        }
        .to_owned())
    }

    fn await_cast_alignment(
        &self,
        send: Send,
        target: &CastTarget,
    ) -> Result<(Point, Value), String> {
        let until = Instant::now() + ALIGN_TIMEOUT;
        while !self.cancelled() && Instant::now() < until {
            let status = send("get_cast_status", json!({}))?;
            if cast_underway(&status) {
                return Err("A cast started while Continuity was aligning.".to_owned());
            }
            let plot = &status["plot"];
            if status["plotted"] == true && !target.matches(send, plot)? {
                return Err(PLOT_CHANGED.to_owned());
            }
            let on_aim = plot["off_rad"]
                .as_f64()
                .is_some_and(|off| off.abs() <= AIM_TOLERANCE);
            if plot["aligned"] == true && on_aim {
                // This is the way the ship will travel. Its nose can point elsewhere, since the
                // emitters may face aft.
                let axis = vector(&plot["direction"])
                    .and_then(unit)
                    .ok_or("The game did not report a world-space cast direction.")?;
                if let CastTarget::Point(point) = target
                    && unit(sub(*point, ship_position(send)?))
                        .is_none_or(|bearing| dot(bearing, axis) < 0.99999)
                {
                    return Err(PLOT_CHANGED.to_owned());
                }
                return Ok((axis, plot["quote"].clone()));
            }
            thread::sleep(SAMPLE);
        }
        Err(if self.cancelled() {
            "Cast preparation was stopped."
        } else {
            "The ship did not settle on the cast aim in time. Try again."
        }
        .to_owned())
    }

    fn record_route(&self, ball: &str, gap: f64, waypoint: Option<Point>) {
        if !self.cancelled() {
            *lock(&self.route) = Some(Route {
                target: ball.to_owned(),
                gap,
                waypoint,
                braking_waypoint: None,
            });
        }
    }

    fn braking_waypoint(&self, waypoint: Option<Point>) {
        if let Some(route) = lock(&self.route).as_mut() {
            route.braking_waypoint = waypoint;
        }
    }

    pub fn set_phase(&self, phase: &'static str) {
        if let Some(plan) = lock(&self.active).as_mut()
            && !plan.cancelled
        {
            plan.phase = phase;
        }
    }

    pub fn cancelled(&self) -> bool {
        lock(&self.active)
            .as_ref()
            .is_some_and(|plan| plan.cancelled)
    }

    pub fn write(&self, send: Send, name: &str, arguments: Value) -> Reply {
        let _command = lock(&self.commands);
        if self.cancelled() {
            return Err("The guided flight was stopped.".to_owned());
        }
        send(name, arguments)
    }

    pub fn pulse(&self, send: Send, module: &Value, duration: Duration) -> Reply {
        self.hold(send, module, duration, &|| true)
    }

    /// Holds Leap for a time, or until `keep` says to let go.
    pub fn hold(
        &self,
        send: Send,
        module: &Value,
        duration: Duration,
        keep: &dyn Fn() -> bool,
    ) -> Reply {
        let _command = lock(&self.commands);
        if self.cancelled() {
            return Err("Fly to was stopped.".to_owned());
        }
        module_pulse(send, module, || {
            let until = Instant::now() + duration;
            while !self.cancelled() && Instant::now() < until && keep() {
                thread::sleep(
                    until
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(25)),
                );
            }
        })
    }

    fn await_heading(&self, send: Send, ball: &str, gap: f64, reach: f64) -> bool {
        let until = Instant::now() + ALIGN_TIMEOUT;
        while !self.cancelled() && Instant::now() < until {
            let Ok(flight) = send("get_flight_input", json!({})) else {
                return false;
            };
            if !object_flight(&flight, ball) {
                return false;
            }
            let Ok(direction) = send("get_direction", json!({"ball_id": ball})) else {
                return false;
            };
            if direction["distance"]
                .as_f64()
                .is_none_or(|range| range - gap < reach)
            {
                return false;
            }
            if direction["angle_off_nose"]
                .as_f64()
                .is_some_and(|angle| angle <= 1.)
            {
                return clearance(send, Some(ball), reach);
            }
            thread::sleep(SAMPLE);
        }
        false
    }

    fn can_resume(&self, send: Send) -> Result<bool, String> {
        if self.cancelled() {
            return Ok(false);
        }
        let flight = send("get_flight_input", json!({}))?;
        Ok(flight["guided"]["flight"].is_null()
            && flight["guided"]["last_end"].as_str().is_some_and(|reason| {
                matches!(reason, "leap engaged" | "leap_engaged")
                    || reason.starts_with("leap engaged:")
            }))
    }

    fn await_retrograde(
        &self,
        send: Send,
        module: &Value,
        leap: &impl Fn(&Value) -> Option<Value>,
        cruise_speed: f64,
    ) -> Retro {
        let until = Instant::now() + FLIP_TIMEOUT;
        while !self.cancelled() && Instant::now() < until {
            let (Ok(flight), Ok(ship)) = (
                send("get_flight_input", json!({})),
                send("get_ship_state", json!({})),
            ) else {
                return Retro::TimedOut;
            };
            let guided = &flight["guided"];
            if slowed(&ship, cruise_speed)
                && (point_flight(&flight)
                    || (guided["flight"].is_null() && guided["last_end"] == "arrived"))
            {
                return Retro::Slowed;
            }
            if !point_flight(&flight) {
                return Retro::Abandoned;
            }
            if ship["speed"]
                .as_f64()
                .is_some_and(|speed| speed >= MIN_BRAKE_BOOST_SPEED)
                && retrograde(&flight, &ship)
                && send("list_abilities", json!({}))
                    .ok()
                    .and_then(|abilities| leap(&abilities))
                    .as_ref()
                    == Some(module)
                && clearance(send, None, 2_000.)
            {
                return Retro::Ready;
            }
            thread::sleep(SAMPLE);
        }
        if self.cancelled() {
            Retro::Abandoned
        } else {
            Retro::TimedOut
        }
    }
}

fn stand_off_point(gap: f64, position: &Value, bearing: &Value) -> Result<Point, String> {
    let position = vector(position).ok_or("Ship position is unavailable.")?;
    let direction = vector(&bearing["direction"])
        .and_then(unit)
        .ok_or("Target bearing is unavailable.")?;
    let range = bearing["distance"]
        .as_f64()
        .ok_or("Target range is unavailable.")?;
    Ok(add(position, scale(direction, range - gap)))
}

/// Ending a charge leaves its plot behind, which the game does not show the pilot.
fn drop_plot(send: Send, aborted: &Value) {
    if aborted["aborted"] == "charge" {
        // The charge is already cancelled, so a leftover plot is harmless.
        let _ = send("cast_abort", json!({}));
    }
}

fn cast_underway(status: &Value) -> bool {
    let phase = &status["phase"];
    status["charging"] == true
        || phase["left_s"]
            .as_f64()
            .or_else(|| status["left_s"].as_f64())
            .is_some_and(|left| left > 0.)
}

/// Whether the ship has left the charge phase and can no longer be recalled. The game keeps
/// `charging` true for a moment after that.
fn cast_departed(status: &Value) -> bool {
    cast_underway(status)
        && status["phase"]["name"]
            .as_str()
            .is_some_and(|name| name != "charge")
        && status["phase"]["left_s"]
            .as_f64()
            .is_some_and(|left| left > 0.)
}

fn cast_id_matches(id: &Value, target: &str) -> bool {
    id.as_str() == Some(target) || id.as_u64().is_some_and(|id| id.to_string() == target)
}

fn cast_waypoint(traffic: &Traffic, axis: Point, looks: &[Value], ranges: &[f64]) -> Option<Point> {
    ranges.iter().find_map(|&range| {
        looks
            .iter()
            .filter(|row| row.get("distance").is_some_and(Value::is_null))
            .filter_map(|row| vector(&row["direction"]).and_then(unit))
            .filter(|&direction| dot(direction, axis).abs() <= 0.55)
            .map(|direction| add(traffic.start, scale(direction, range)))
            .find(|&point| {
                traffic.clear(traffic.start, point)
                    && traffic.clear(point, add(point, scale(axis, 50_000.)))
            })
    })
}

fn stop_message(reason: &str, stopped: Reply) -> String {
    if stopped.is_ok() {
        format!("{reason} Stop was requested.")
    } else {
        format!("{reason} Stop was unconfirmed. Stop the ship in-game.")
    }
}

enum Retro {
    Ready,
    Slowed,
    Abandoned,
    TimedOut,
}

fn object_flight(flight: &Value, ball: &str) -> bool {
    let guided = &flight["guided"];
    let target = &guided["target"];
    guided["flight"] == "fly_to"
        && (target.as_str() == Some(ball)
            || target.as_u64().is_some_and(|id| id.to_string() == ball))
}

pub fn point_flight(flight: &Value) -> bool {
    let guided = &flight["guided"];
    let target = &guided["target"];
    guided["flight"] == "fly_to"
        && (target.is_null() || target.as_u64() == Some(0) || target == "0")
}

pub fn module_pulse(
    mut send: impl FnMut(&str, Value) -> Reply,
    module: &Value,
    hold: impl FnOnce(),
) -> Reply {
    let arguments = json!({"module_id": module});
    let activated = send("activate_module", arguments.clone());
    let held = activated.as_ref().is_ok_and(|value| value["held"] == true);
    if held {
        hold();
    }

    // The game can hold Leap even when its activation response is lost.
    let released = send("deactivate_module", arguments);
    // The game can accept a press without engaging Leap, and then has nothing to release.
    if held
        && released
            .as_ref()
            .is_err_and(|error| error.contains("not active"))
    {
        return Err(LEAP_MISFIRE.to_owned());
    }
    match (activated, released) {
        (Ok(_), Ok(value)) if held => Ok(value),
        (Err(activation), Err(release)) => Err(format!(
            "{activation} Release was also unconfirmed. Use Stop ship or release Leap in-game. {release}"
        )),
        (_, Err(error)) => Err(format!(
            "Could not confirm Leap release. Use Stop ship or release Leap in-game. {error}"
        )),
        (Err(error), Ok(_)) => Err(error),
        (Ok(_), Ok(_)) => Err("The game did not confirm Leap activation.".to_owned()),
    }
}

fn slowed(ship: &Value, cruise_speed: f64) -> bool {
    ship["speed"]
        .as_f64()
        .is_some_and(|speed| speed <= 1.5 * cruise_speed)
}

fn retro_waypoint(ship: &Value) -> Option<[f64; 3]> {
    let position = vector(&ship["position"])?;
    let axis = unit(vector(&ship["velocity"])?)?;
    Some(std::array::from_fn(|i| {
        position[i] - RETRO_WAYPOINT * axis[i]
    }))
}

fn retrograde(flight: &Value, ship: &Value) -> bool {
    let Some(forward) = vector(&flight["forward"]).and_then(unit) else {
        return false;
    };
    let Some(velocity) = vector(&ship["velocity"]).and_then(unit) else {
        return false;
    };
    forward
        .iter()
        .zip(velocity)
        .map(|(a, b)| a * b)
        .sum::<f64>()
        <= RETRO_ALIGNMENT
}

fn clearance(send: Send, target: Option<&str>, reach: f64) -> bool {
    let Ok(ship) = send("get_ship_state", json!({})) else {
        return false;
    };
    let Some(radius) = ship["radius"].as_f64().filter(|radius| *radius > 0.) else {
        return false;
    };
    let Ok(scan) = send(
        "look_around",
        json!({
            "ball_id": target.map_or(json!(0), |value| json!(value)),
            "reach": reach, "width": radius
        }),
    ) else {
        return false;
    };
    let Some(rows) = scan["looks"].as_array() else {
        return false;
    };
    let clear = |name| {
        rows.iter().any(|row| {
            row["name"] == name
                && row
                    .get("distance")
                    .is_some_and(|distance| distance.is_null())
        })
    };
    clear("ahead") && (target.is_none() || clear("toward"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::VecDeque};

    fn ready(_: &Value) -> Option<Value> {
        Some(json!("95319"))
    }

    fn ship(speed: f64) -> Value {
        json!({
            "speed": speed, "max_speed": 80, "radius": 45,
            "position": [500., 200., -10.], "velocity": [speed, 0., 0.]
        })
    }

    fn guided(target: Value) -> Value {
        json!({"forward": [-1., 0., 0.], "guided": {"flight": "fly_to", "target": target}})
    }

    fn aligned() -> VecDeque<(&'static str, Value)> {
        [
            ("fly_to", json!({"issued": true})),
            ("list_abilities", json!({})),
            ("get_flight_input", guided(json!("123"))),
            (
                "get_direction",
                json!({"distance": 31_000, "angle_off_nose": 0.1}),
            ),
            ("get_ship_state", ship(80.)),
            (
                "look_around",
                json!({"looks": [
                    {"name":"ahead","distance":null}, {"name":"toward","distance":null}
                ]}),
            ),
            ("get_ship_state", ship(80.)),
            ("get_flight_input", guided(json!("123"))),
            ("activate_module", json!({"held": true})),
            ("deactivate_module", json!({"held": false})),
        ]
        .into()
    }

    #[test]
    fn short_approach_only_issues_the_normal_flight() {
        let path = FlightPath::default();
        let result = path
            .fly_target(
                &|name, args| {
                    assert_eq!(name, "fly_to");
                    assert_eq!(args, json!({"ball_id":"123","distance":500.}));
                    Ok(json!({"issued":true}))
                },
                "123",
                500.,
                900.,
                false,
                ready,
            )
            .unwrap();
        assert_eq!(result, json!({"leap": false}));
    }

    #[test]
    fn stand_off_waypoint_moves_away_from_a_target_inside_the_gap() {
        let point = stand_off_point(
            30_000.,
            &json!([500., 2., 3.]),
            &json!({"direction":[1., 0., 0.], "distance":5000.}),
        )
        .unwrap();
        assert_eq!(point, [-24_500., 2., 3.]);
    }

    #[test]
    fn aligned_leap_flips_against_velocity_brakes_and_resumes_original_destination() {
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let responses = RefCell::new(aligned());
        let ended = json!({"guided": {"flight": null, "last_end":
            "leap engaged: the Leap holds the throttle at full; release it with deactivate_module or stop"}});
        responses.borrow_mut().extend([
            ("get_flight_input", ended.clone()),
            ("get_ship_state", ship(3_500.)),
            ("fly_to", json!({"issued":true})),
            ("get_flight_input", guided(Value::Null)),
            ("get_ship_state", ship(3_500.)),
            ("list_abilities", json!({})),
            ("get_ship_state", ship(3_500.)),
            (
                "look_around",
                json!({"looks":[{"name":"ahead","distance":null}]}),
            ),
            ("get_flight_input", guided(Value::Null)),
            ("activate_module", json!({"held":true})),
            ("deactivate_module", json!({"held":false})),
            ("get_flight_input", ended),
            ("fly_to", json!({"issued":true})),
        ]);
        let fly_orders = RefCell::new(Vec::new());
        let result = path
            .fly_target(
                &|name, args| {
                    let (expected, response) = responses
                        .borrow_mut()
                        .pop_front()
                        .expect("unexpected command");
                    assert_eq!(name, expected);
                    if name == "fly_to" {
                        fly_orders.borrow_mut().push(args);
                    }
                    Ok(response)
                },
                "123",
                500.,
                31_000.,
                false,
                ready,
            )
            .unwrap();
        assert!(responses.borrow().is_empty());
        assert_eq!(
            result,
            json!({"leap":true,"brake_leap":true,"resumed":true})
        );
        let orders = fly_orders.into_inner();
        assert_eq!(orders[0], orders[2]);
        assert_eq!(
            orders[1],
            json!({"ball_id":0,"x":-9500.,"y":200.,"z":-10.,"distance":100})
        );
    }

    #[test]
    fn cancellation_during_boost_releases_leap_and_sends_no_next_order() {
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let responses = RefCell::new(aligned());
        let result = path
            .fly_target(
                &|name, _| {
                    let (expected, response) = responses
                        .borrow_mut()
                        .pop_front()
                        .expect("unexpected command");
                    assert_eq!(name, expected);
                    if name == "activate_module" {
                        path.cancel();
                    }
                    Ok(response)
                },
                "123",
                500.,
                31_000.,
                false,
                ready,
            )
            .unwrap();
        assert!(responses.borrow().is_empty());
        assert_eq!(result, json!({"leap":true,"resumed":false}));
    }

    #[test]
    fn pilot_takeover_during_clearance_check_prevents_activation() {
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let mut steps = aligned();
        steps.truncate(8);
        steps[7].1 = json!({"guided": {"flight": null, "last_end": "pilot took control"}});
        let steps = RefCell::new(steps);
        let result = path
            .fly_target(
                &|name, _| {
                    let (expected, response) =
                        steps.borrow_mut().pop_front().expect("unexpected command");
                    assert_eq!(name, expected);
                    Ok(response)
                },
                "123",
                500.,
                31_000.,
                false,
                ready,
            )
            .unwrap();
        assert!(steps.borrow().is_empty());
        assert_eq!(result, json!({"leap":false,"cancelled":true}));
    }

    #[test]
    fn cast_repositions_away_from_hostiles_and_replots_without_committing() {
        use std::cell::Cell;

        let path = FlightPath::default();
        let plots = Cell::new(0);
        let waypoint = Cell::new(None::<Point>);
        let result = path.prepare_cast(
            &|name, args| match name {
                "get_cast_status" => Ok(json!({
                    "plotted": true, "charging": false, "phase": null,
                    "plot": {"aligned": true, "off_rad": 1.7e-10, "direction": [1., 0., 0.],
                             "quote": {"castable": true, "distance": 5e11}}
                })),
                "get_flight_input" => Ok(json!({
                    "forward": [-1., 0., 0.],
                    "guided": {"flight": null, "last_end": "arrived"}
                })),
                "cast_plot" => {
                    assert_eq!(args, json!({"target_id":"77","align":true}));
                    plots.set(plots.get() + 1);
                    Ok(json!({}))
                }
                "get_ship_state" => Ok(json!({
                    "position": waypoint.get().unwrap_or([0., 0., 0.]), "radius": 35
                })),
                "look_around" => Ok(json!({"looks": [
                    {"name":"ahead","distance":null,"direction":[-1., 0., 0.]},
                    {"name":"behind","direction":[1., 0., 0.],"distance":if waypoint.get().is_none() { json!(2500) } else { Value::Null }},
                    {"name":"right","distance":null,"direction":[0., 0., 1.]},
                    {"name":"left","distance":null,"direction":[0., 0., -1.]}
                ]})),
                "list_nearby" => Ok(json!({"objects":[{"ball_id":"91","category_id":11}]})),
                "get_direction" => {
                    assert_eq!(args["ball_id"], "91");
                    let range = if waypoint.get().is_some() { 90_000. } else { 40_000. };
                    Ok(json!({"direction":[0., 0., 1.],"centre_distance":range,"distance":range - 35.}))
                }
                "fly_to" => {
                    assert_eq!(args, json!({"ball_id":0,"x":0.,"y":0.,"z":-50_000.,"distance":250.}));
                    assert!(waypoint.replace(Some([0., 0., -50_000.])).is_none());
                    Ok(json!({"issued":true}))
                }
                _ => panic!("Unexpected cast command {name}"),
            },
            &CastTarget::Site("77".to_owned(), Some(5e11)),
            false,
        ).unwrap();
        assert_eq!(plots.get(), 2);
        assert_eq!(result["moved"], true);
    }

    #[test]
    fn cast_home_plots_a_hop_to_the_saved_point() {
        let direction = RefCell::new([1., 0., 0.]);
        let send = |name: &str, args: Value| match name {
            "get_cast_status" => Ok(json!({
                "charging": false, "plotted": true,
                "plot": {"aligned": true, "off_rad": 0., "direction": *direction.borrow(),
                         "quote": {"castable": true, "distance": 2e12}}
            })),
            "get_flight_input" => Ok(json!({
                "forward": [-1., 0., 0.], "guided": {"flight": null}
            })),
            "get_ship_state" => Ok(json!({"position": [1e12, 0., 0.], "radius": 45})),
            "cast_plot" => {
                assert_eq!(
                    args,
                    json!({"target_id":0,"distance":2e12,"x":3e12,"y":0.,"z":0.,"align":true})
                );
                Ok(json!({}))
            }
            "look_around" => Ok(json!({"looks": [
                {"name":"ahead","distance":2500,"direction":[-1., 0., 0.]},
                {"name":"behind","distance":null,"direction":[1., 0., 0.]}
            ]})),
            "list_nearby" => Ok(json!({"objects": []})),
            _ => panic!("Unexpected cast command {name}"),
        };
        let home = CastTarget::Point([3e12, 0., 0.]);
        assert_eq!(
            FlightPath::default().prepare_cast(&send, &home, false),
            Ok(
                json!({"moved": false, "quote": {"castable": true, "distance": 2e12}, "arrival": null})
            )
        );
        *direction.borrow_mut() = [0., 1., 0.];
        assert_eq!(
            FlightPath::default().prepare_cast(&send, &home, false),
            Err(PLOT_CHANGED.to_owned())
        );
    }

    fn launch(quote: Value, steps: Vec<Value>) -> (Reply, usize) {
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let steps = RefCell::new(VecDeque::from(steps));
        let commits = std::cell::Cell::new(0);
        let result = path.launch_cast(
            &|name, _| match name {
                "cast_commit" => {
                    commits.set(commits.get() + 1);
                    Ok(json!({"committed": true, "pending": true}))
                }
                "get_cast_status" => Ok(steps
                    .borrow_mut()
                    .pop_front()
                    .expect("unexpected status read")),
                _ => panic!("Unexpected launch command {name}"),
            },
            &quote,
        );
        (result, commits.get())
    }

    #[test]
    fn launched_cast_waits_for_its_own_landing() {
        let step = |charging: bool, name: &str, left: f64, arrival: &str| {
            json!({"charging": charging, "phase": {"name": name, "left_s": left},
                   "arrival": {"text": arrival}})
        };
        let quote = json!({"castable": true, "arrival": 1.0});
        let (result, commits) = launch(
            quote.clone(),
            vec![
                step(false, "landing", 0., "previous"),
                step(true, "charge", 15., "previous"),
                step(true, "formation", 0.4, "previous"),
                step(false, "transit", 3., "previous"),
                step(false, "landing", 0.9, "home"),
                step(false, "landing", 0., "home"),
            ],
        );
        assert_eq!(result, Ok(json!({"text": "home"})));
        assert_eq!(commits, 1);
        // After a cancelled cast the game keeps reporting it as stopped.
        let (result, _) = launch(
            quote.clone(),
            vec![
                step(false, "stopped", 0., "previous"),
                step(true, "charge", 15., "previous"),
                step(false, "landing", 0., "home"),
            ],
        );
        assert_eq!(result, Ok(json!({"text": "home"})));
        let (result, _) = launch(
            quote,
            vec![
                step(true, "charge", 9., "previous"),
                step(false, "stopped", 0., "previous"),
            ],
        );
        assert!(result.is_err());
    }

    #[test]
    fn a_cast_that_would_break_is_never_started() {
        for quote in [
            json!({"castable": true, "arrival": 0.0, "break_warning": true}),
            json!({"castable": true, "arrival": 0.0}),
            json!({"castable": true, "arrival": 1.0, "warning": "Sure to break"}),
            json!({"castable": true}),
            json!({"castable": false, "arrival": 1.0, "why_not": "No fuel"}),
        ] {
            let (result, commits) = launch(quote, vec![]);
            assert!(result.is_err());
            assert_eq!(commits, 0);
        }
    }

    /// Runs Stop after preparation has finished, and returns its reply with the commands sent.
    fn stop_prepared(status: Value, stop: Reply) -> (Reply, Vec<String>) {
        let path = FlightPath::default();
        *lock(&path.plotted) = Some(CastTarget::Site("77".to_owned(), Some(5e11)));
        let sent = RefCell::new(Vec::new());
        let result = path.stop(&|name, _| {
            sent.borrow_mut().push(name.to_owned());
            match name {
                "stop" => stop.clone(),
                "get_cast_status" => Ok(status.clone()),
                "cast_abort" => Ok(json!({})),
                _ => panic!("Unexpected stop command {name}"),
            }
        });
        (result, sent.into_inner())
    }

    #[test]
    fn stop_cancels_a_prepared_or_charging_cast() {
        let abort = ["stop", "get_cast_status", "cast_abort"];
        for status in [
            json!({"plotted": true, "charging": false, "plot": {"quote": {"distance": 5.000001e11}}, "phase": null}),
            json!({"plotted": true, "charging": true, "plot": {"quote": {}},
                   "phase": {"name": "charge", "left_s": 9.}}),
            json!({"plotted": false, "charging": true, "plot": null,
                   "phase": {"name": "landing", "left_s": 0.}}),
        ] {
            let (result, sent) = stop_prepared(status.clone(), Ok(json!({})));
            assert_eq!(result, Ok(json!({"cast": "cancelled"})));
            assert_eq!(sent, abort);
            let (result, sent) = stop_prepared(status, Err("Refused.".to_owned()));
            assert!(result.unwrap_err().starts_with("Refused."));
            assert_eq!(sent, abort);
        }
    }

    #[test]
    fn stop_aborts_its_own_charging_cast_first() {
        for (abort, expected) in [
            (Ok(json!({"aborted": "plot"})), &["cast_abort", "stop"][..]),
            (
                Ok(json!({"aborted": "charge"})),
                &["cast_abort", "stop", "cast_abort"],
            ),
            (
                Err("CastCommitted".to_owned()),
                &["cast_abort", "stop", "get_cast_status"],
            ),
        ] {
            let path = FlightPath::default();
            *lock(&path.plotted) = Some(CastTarget::Site("77".to_owned(), None));
            path.launching.store(true, Ordering::SeqCst);
            let sent = RefCell::new(Vec::new());
            let result = path.stop(&|name, _| {
                sent.borrow_mut().push(name.to_owned());
                match name {
                    "cast_abort" => abort.clone(),
                    "stop" => Ok(json!({})),
                    "get_cast_status" => Ok(json!({
                        "charging": true, "plot": null, "phase": {"name": "formation", "left_s": 0.4}
                    })),
                    _ => panic!("Unexpected stop command {name}"),
                }
            });
            let cast = if abort.is_ok() {
                "cancelled"
            } else {
                "underway"
            };
            assert_eq!(result, Ok(json!({"cast": cast})));
            assert_eq!(sent.into_inner(), expected);
        }
    }

    #[test]
    fn stop_leaves_a_departed_cast_and_the_pilots_own_plot() {
        let transit = json!({"plotted": false, "charging": false, "plot": null,
                             "phase": {"name": "transit", "left_s": 4.}});
        let own =
            json!({"plotted": true, "charging": false, "plot": {"quote": {"distance": 6e11}}});
        // The live client reported this just after the charge completed.
        let formation = json!({"plotted": false, "charging": true, "plot": null,
                               "phase": {"name": "formation", "left_s": 0.4}});
        for (status, cast) in [
            (transit, json!("underway")),
            (formation, json!("underway")),
            (own, Value::Null),
        ] {
            let (result, sent) = stop_prepared(status, Ok(json!({})));
            assert_eq!(result, Ok(json!({"cast": cast})));
            assert_eq!(sent, ["stop", "get_cast_status"]);
        }
    }

    #[test]
    fn a_new_hostile_on_the_active_leg_requests_stop() {
        let path = FlightPath::default();
        let _active = path.begin().unwrap();
        let result = path.await_leg(
            &|name, args| match name {
                "get_flight_input" => Ok(guided(json!("123"))),
                "get_ship_state" => Ok(json!({"position": [0., 0., 0.]})),
                "list_nearby" => Ok(json!({"objects":[{"ball_id":"91","category_id":11}]})),
                "get_direction" => {
                    let range = if args["ball_id"] == "91" { 40_000. } else { 80_000. };
                    Ok(json!({"direction":[1., 0., 0.],"centre_distance":range,"distance":range - 35.}))
                }
                "stop" => Ok(json!({})),
                _ => panic!("Unexpected flight command {name}"),
            },
            Destination::Object("123", 500.),
            false,
        );
        assert_eq!(
            result.unwrap_err(),
            "Hostile contacts cross the current course. Stop was requested."
        );
    }
}
