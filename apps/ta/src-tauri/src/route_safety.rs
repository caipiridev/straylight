use serde_json::{Value, json};

pub type Point = [f64; 3];
pub type Reply = Result<Value, String>;
pub type Send<'a> = &'a dyn Fn(&str, Value) -> Reply;

pub const HOSTILE_GAP: f64 = 30_000.;
/// A hostile nearer than this is a reason to leave. A farther one is watched while it does no harm.
pub const TOO_NEAR: f64 = 20_000.;
const WAYPOINT_MARGIN: f64 = 2_000.;

#[derive(Clone, Copy)]
pub enum Destination<'a> {
    Object(&'a str, f64),
    Position(Point, f64),
}

impl Destination<'_> {
    pub fn endpoint(self, send: Send, start: Point) -> Result<Point, String> {
        match self {
            Self::Position(point, _) => Ok(point),
            Self::Object(id, gap) => {
                let bearing = send("get_direction", json!({"ball_id": id}))?;
                let axis = vector(&bearing["direction"])
                    .and_then(unit)
                    .ok_or("The target bearing is unavailable.")?;
                let range = bearing["distance"]
                    .as_f64()
                    .filter(|x| *x >= 0.)
                    .ok_or("The target range is unavailable.")?;
                Ok(add(start, scale(axis, (range - gap).max(0.))))
            }
        }
    }

    pub fn order(self) -> Value {
        match self {
            Self::Object(id, gap) => json!({"ball_id": id, "distance": gap}),
            Self::Position([x, y, z], gap) => {
                json!({"ball_id": 0, "x": x, "y": y, "z": z, "distance": gap})
            }
        }
    }
}

struct Hostile {
    kind: String,
    surface: f64,
    centre: Point,
    exclusion: f64,
}

pub struct Traffic {
    pub start: Point,
    pub end: Point,
    hostiles: Vec<Hostile>,
}

impl Traffic {
    pub fn for_destination(send: Send, destination: Destination<'_>) -> Result<Self, String> {
        let start = ship_position(send)?;
        let end = destination.endpoint(send, start)?;
        Self::scan(send, start, end, norm(sub(end, start)))
    }

    pub fn scan(send: Send, start: Point, end: Point, search: f64) -> Result<Self, String> {
        // Filter out rocks and debris before the game applies its 100-object limit.
        let scan = send(
            "list_nearby",
            json!({
                "category_ids": [6, 11],
                "distance": search + HOSTILE_GAP + WAYPOINT_MARGIN
            }),
        )?;
        if scan["truncated"] == true {
            return Err("The hostile scan was truncated. Choose a shorter leg.".to_owned());
        }
        let objects = scan["objects"]
            .as_array()
            .ok_or("Hostile scan returned no contacts.")?;
        let mut hostiles = Vec::new();
        for object in objects.iter().filter(|object| is_hostile(object)) {
            let id = object
                .get("ball_id")
                .filter(|id| id.is_string() || id.is_u64())
                .ok_or("A hostile contact has no ball ID.")?;
            let bearing = send("get_direction", json!({"ball_id": id}))?;
            let centre = bearing["centre_distance"]
                .as_f64()
                .filter(|x| *x >= 0.)
                .ok_or("A hostile contact has no centre distance.")?;
            let surface = bearing["distance"]
                .as_f64()
                .filter(|x| *x >= 0.)
                .ok_or("A hostile contact has no surface distance.")?;
            let position = if centre == 0. {
                start
            } else {
                let direction = vector(&bearing["direction"])
                    .and_then(unit)
                    .ok_or("A hostile contact has no bearing.")?;
                add(start, scale(direction, centre))
            };
            hostiles.push(Hostile {
                kind: object["type_name"].as_str().unwrap_or("Unknown").to_owned(),
                surface,
                centre: position,
                exclusion: HOSTILE_GAP + (centre - surface).max(0.),
            });
        }
        Ok(Self {
            start,
            end,
            hostiles,
        })
    }

    pub fn clear(&self, from: Point, to: Point) -> bool {
        let leg = sub(to, from);
        let length_squared = dot(leg, leg);
        if length_squared < 1. {
            return true;
        }
        self.hostiles.iter().all(|hostile| {
            let from_contact = sub(from, hostile.centre);
            let projected = -dot(from_contact, leg) / length_squared;
            // Inside an exclusion, allow a leg that only increases the distance.
            if norm(from_contact) < hostile.exclusion {
                return projected <= 0.;
            }
            let closest = add(from_contact, scale(leg, projected.clamp(0., 1.)));
            norm(closest) + 1. >= hostile.exclusion
        })
    }

    /// The type and range of the hostile nearest the start point.
    pub fn nearest(&self) -> Option<(&str, f64)> {
        self.hostiles
            .iter()
            .map(|hostile| (hostile.kind.as_str(), hostile.surface))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Whether the start point is already inside a hostile's buffer.
    /// The directions of the hostiles from the start of the leg.
    pub fn bearings(&self) -> Vec<Point> {
        self.hostiles
            .iter()
            .filter_map(|hostile| unit(sub(hostile.centre, self.start)))
            .collect()
    }

    pub fn crowded(&self) -> bool {
        self.hostiles
            .iter()
            .any(|hostile| norm(sub(self.start, hostile.centre)) < hostile.exclusion)
    }

    pub fn centres(&self) -> Vec<Point> {
        self.hostiles.iter().map(|hostile| hostile.centre).collect()
    }

    pub fn too_near(&self) -> bool {
        self.hostiles
            .iter()
            .any(|hostile| hostile.surface < TOO_NEAR)
    }

    pub fn avoidance_waypoint(&self) -> Option<Point> {
        let axis = unit(sub(self.end, self.start))?;
        let basis = if axis[1].abs() < 0.8 {
            [0., 1., 0.]
        } else {
            [1., 0., 0.]
        };
        let side = unit(cross(axis, basis))?;
        let up = cross(axis, side);
        [35_000., 50_000., 75_000., 100_000., 150_000.]
            .into_iter()
            .flat_map(|shift| {
                [0.25, 0.5, 0.75].into_iter().flat_map(move |along| {
                    let centre = add(self.start, scale(sub(self.end, self.start), along));
                    (0..8).map(move |step| {
                        let angle = f64::from(step) * std::f64::consts::FRAC_PI_4;
                        add(
                            centre,
                            scale(add(scale(side, angle.cos()), scale(up, angle.sin())), shift),
                        )
                    })
                })
            })
            // Stop-radius and heading errors should still leave both legs outside the danger zone.
            .filter(|&point| {
                self.hostiles
                    .iter()
                    .all(|h| norm(sub(point, h.centre)) >= h.exclusion + WAYPOINT_MARGIN)
            })
            .filter(|&point| self.clear(self.start, point) && self.clear(point, self.end))
            .min_by(|a, b| {
                let length = |point| norm(sub(point, self.start)) + norm(sub(point, self.end));
                length(*a).total_cmp(&length(*b))
            })
    }
}

pub fn ship_position(send: Send) -> Result<Point, String> {
    vector(&send("get_ship_state", json!({}))?["position"])
        .ok_or_else(|| "Ship position is unavailable.".to_owned())
}

pub fn check_course(send: Send, destination: Destination<'_>) -> Result<(), String> {
    let traffic = Traffic::for_destination(send, destination)?;
    if traffic.clear(traffic.start, traffic.end) {
        Ok(())
    } else {
        Err("Hostile contacts cross the planned leg.".to_owned())
    }
}

pub fn check_heading(send: Send, reach: f64, reverse: bool) -> Result<(), String> {
    let start = ship_position(send)?;
    let forward = vector(&send("get_flight_input", json!({}))?["forward"])
        .and_then(unit)
        .ok_or("Ship heading is unavailable.")?;
    let end = add(start, scale(forward, if reverse { -reach } else { reach }));
    let traffic = Traffic::scan(send, start, end, reach)?;
    if traffic.clear(start, end) {
        Ok(())
    } else {
        Err("Hostile contacts cross the ship's heading.".to_owned())
    }
}

pub fn is_hostile(object: &Value) -> bool {
    // Live, a Freighter Wreck shares its category with the hostiles, but it is only salvage.
    let wreck = object["type_name"].as_str().is_some_and(|name| {
        name.split_whitespace()
            .any(|word| word.eq_ignore_ascii_case("wreck"))
    });
    // Cargo containers share it too. The drones that guard them are listed on their own.
    let container = object["group_name"] == "Spawn Container";
    if object["category_id"] == 11 && !wreck && !container
        || object["is_npc"] == true
        || object["npc"] == true
        || object["is_hostile"] == true
        || object["hostile"] == true
    {
        return true;
    }
    ["category_name", "group_name", "type_name"]
        .iter()
        .any(|key| {
            object[key].as_str().is_some_and(|text| {
                text.split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| {
                        ["npc", "feral", "hostile"]
                            .iter()
                            .any(|term| word.eq_ignore_ascii_case(term))
                    })
            })
        })
}

pub fn vector(value: &Value) -> Option<Point> {
    Some([value[0].as_f64()?, value[1].as_f64()?, value[2].as_f64()?])
}

pub fn unit(point: Point) -> Option<Point> {
    let length = norm(point);
    (length.is_finite() && length > 0.).then(|| scale(point, 1. / length))
}

pub fn norm(point: Point) -> f64 {
    dot(point, point).sqrt()
}

pub fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

pub fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}

pub fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn scale(point: Point, multiplier: f64) -> Point {
    point.map(|axis| axis * multiplier)
}

pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wreck_is_not_hostile_but_what_guards_it_is() {
        let entity = |name: &str| json!({"category_id": 11, "type_name": name});
        assert!(!is_hostile(&entity("Freighter Wreck")));
        assert!(is_hostile(&entity("Grave Shambler")));
        assert!(is_hostile(&entity("Wrecker")));
        let mut container = entity("Reinforced Transport Container");
        container["group_name"] = json!("Spawn Container");
        assert!(!is_hostile(&container));
        let mut manned = entity("Freighter Wreck");
        manned["is_npc"] = json!(true);
        assert!(is_hostile(&manned));
    }

    #[test]
    fn detour_keeps_both_legs_outside_hostile_groups() {
        let traffic = Traffic {
            start: [0., 0., 0.],
            end: [150_000., 0., 0.],
            hostiles: vec![
                Hostile {
                    kind: String::new(),
                    surface: 0.,
                    centre: [65_000., 3_000., 0.],
                    exclusion: 30_000.,
                },
                Hostile {
                    kind: String::new(),
                    surface: 0.,
                    centre: [80_000., -5_000., 5_000.],
                    exclusion: 30_000.,
                },
            ],
        };
        assert!(!traffic.clear(traffic.start, traffic.end));
        let waypoint = traffic.avoidance_waypoint().unwrap();
        assert!(traffic.clear(traffic.start, waypoint));
        assert!(traffic.clear(waypoint, traffic.end));
    }

    #[test]
    fn hostiles_allow_outward_escape_but_prevent_a_shorter_stand_off() {
        let traffic = Traffic {
            start: [0., 0., 0.],
            end: [0., 0., 0.],
            hostiles: vec![Hostile {
                kind: String::new(),
                surface: 0.,
                centre: [0., 0., 0.],
                exclusion: 30_000.,
            }],
        };
        assert!(traffic.clear([20_000., 0., 0.], [35_000., 0., 0.]));
        assert!(!traffic.clear([20_000., 0., 0.], [-35_000., 0., 0.]));
        assert!(traffic.clear([50_000., 0., 0.], [30_000., 0., 0.]));
        assert!(!traffic.clear([50_000., 0., 0.], [25_000., 0., 0.]));
        assert!(!is_hostile(&json!({"category_id": 6, "name": "Hostile"})));
    }
}
