use crate::{
    flight_path::FlightPath,
    ghost_protocol::call,
    route_safety::{Point, TOO_NEAR, add, cross, dot, is_hostile, norm, scale, sub, unit, vector},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::WebviewWindow;

#[derive(Default)]
pub struct Mining {
    running: AtomicBool,
    cancelled: AtomicBool,
    finishing: AtomicBool,
    message: Mutex<String>,
    /// Leave refining for later, and what the cargo held before mining.
    refines_later: AtomicBool,
    before: Mutex<Option<Ore>>,
}

impl Mining {
    /// For a trip: scoop, leave, and refine at Home with `refine_left`.
    pub fn refine_later(&self) {
        self.refines_later.store(true, Ordering::Release);
    }

    pub fn running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    /// Stops cutting, then refines and collects what was mined.
    pub fn finish(&self) {
        self.finishing.store(true, Ordering::Release);
    }
    pub fn finishing(&self) -> bool {
        self.finishing.load(Ordering::Acquire)
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn latest(&self) -> String {
        self.message
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
    fn message(&self, message: impl Into<String>) {
        *self
            .message
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = message.into();
    }
}

fn overlay(window: &WebviewWindow) -> Result<(), String> {
    (window.label() == "continuity")
        .then_some(())
        .ok_or("Open Continuity to manage mining.".to_owned())
}

fn rows<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], String> {
    value[key]
        .as_array()
        .or_else(|| match key {
            "items" => value["stacks"].as_array(),
            "facilities" => value["modules"].as_array(),
            _ => None,
        })
        .or_else(|| value.as_array())
        .map(Vec::as_slice)
        .ok_or_else(|| format!("Ghost Protocol returned no {key} list."))
}

fn id(value: &Value) -> Option<String> {
    let value = value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))?;
    matches!(value.parse::<u64>(), Ok(n) if n != 0).then_some(value)
}

fn processor() -> Result<Option<Value>, String> {
    let response = call("list_industry", json!({}))?;
    Ok(rows(&response, "facilities")?
        .iter()
        .find(|m| m["kind"] == "processor" && m["online"] == true)
        .cloned())
}

fn recipes(factory: &Value) -> Result<Vec<Value>, String> {
    let response = call("list_recipes", json!({"module_id": factory["module_id"]}))?;
    Ok(rows(&response, "recipes")?
        .iter()
        .filter(|recipe| {
            recipe["kind"] == "refine"
                && recipe["inputs_per_run"].as_array().is_some_and(|input| {
                    input.len() == 1
                        && (id(&input[0]["type_id"]).is_some()
                            || input[0]["qualifying_types"]
                                .as_array()
                                .is_some_and(|types| !types.is_empty()))
                })
        })
        .cloned()
        .collect())
}

#[derive(Serialize)]
pub struct MiningStatus {
    running: bool,
    message: String,
}

#[tauri::command]
pub fn continuity_mining_status(
    window: WebviewWindow,
    mining: tauri::State<'_, Arc<Mining>>,
) -> Result<MiningStatus, String> {
    overlay(&window)?;
    Ok(MiningStatus {
        running: mining.running(),
        message: mining
            .message
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone(),
    })
}

#[tauri::command]
pub fn continuity_stop_mining(
    window: WebviewWindow,
    mining: tauri::State<'_, Arc<Mining>>,
) -> Result<(), String> {
    overlay(&window)?;
    mining.cancel();
    Ok(())
}

#[tauri::command]
pub async fn continuity_start_mining(
    window: WebviewWindow,
    mining: tauri::State<'_, Arc<Mining>>,
    flight: tauri::State<'_, Arc<FlightPath>>,
    target: String,
) -> Result<(), String> {
    overlay(&window)?;
    let mining = Arc::clone(&mining);
    let flight = Arc::clone(&flight);
    if mining
        .running
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Mining is already running.".to_owned());
    }
    mining.cancelled.store(false, Ordering::Release);
    mining.finishing.store(false, Ordering::Release);
    mining.message("Checking asteroid and mining equipment");
    tauri::async_runtime::spawn_blocking(move || {
        let result = if flight.phase().is_some() {
            Err("Stop the guided flight before mining.".to_owned())
        } else {
            run(&mining, &target)
        };
        mining.message(result.unwrap_or_else(|reason| reason));
        mining.running.store(false, Ordering::Release);
    });
    Ok(())
}

/// Mines, scoops and refines until told to stop, and always releases the beams.
pub fn run(mining: &Mining, target: &str) -> Result<String, String> {
    let mut held = HashSet::new();
    let result = mine(mining, target, &mut held);
    let mut unreleased = false;
    for module in held {
        unreleased |= call("stop_mining", json!({"module_id":module})).is_err();
    }
    let note = |text: String| {
        if unreleased {
            format!("{text} Beam release unconfirmed. Release it in-game.")
        } else {
            text
        }
    };
    result.map(note).map_err(note)
}

fn parked() -> Result<(), String> {
    let ship = call("get_ship_state", json!({}))?;
    if ship["in_space"] != true
        || ship["berthed"] == true
        || !ship["warp_phase"].is_null()
        || ship["speed"].as_f64().is_none_or(|n| n > 3.)
        || ship["speed_fraction"].as_f64() != Some(0.)
        || call("get_dock_status", json!({}))?["docked"] == true
        || !call("get_flight_input", json!({}))?["guided"]["flight"].is_null()
    {
        return Err("Mining requires an undocked ship at rest with throttle at zero.".to_owned());
    }
    Ok(())
}

fn local_contacts() -> Result<Vec<Value>, String> {
    let scan = call("list_nearby", json!({"distance":30000}))?;
    let contacts = rows(&scan, "objects")?;
    let threat = |object: &Value| {
        is_hostile(object)
            && !chunk(object)
            && object["distance"].as_f64().is_none_or(|gap| gap < TOO_NEAR)
    };
    let threats = if scan["truncated"] == true {
        let scan = call(
            "list_nearby",
            json!({"distance":30000,"category_ids":[6,11]}),
        )?;
        scan["truncated"] == true || rows(&scan, "objects")?.iter().any(threat)
    } else {
        contacts.iter().any(threat)
    };
    if threats {
        return Err(format!(
            "Mining stopped. Hostile contacts are within {:.0} km.",
            TOO_NEAR / 1000.
        ));
    }
    Ok(contacts.to_vec())
}

fn asteroid(contacts: &[Value], target: &str) -> bool {
    contacts.iter().any(|o| {
        id(&o["ball_id"]).as_deref() == Some(target)
            && o["category_id"] == 25
            && o["distance"].as_f64().is_some_and(|n| n <= 2500.)
    })
}

fn chunk(object: &Value) -> bool {
    ["group_name", "type_name"].iter().any(|key| {
        let name = object[key].as_str().unwrap_or("").to_ascii_lowercase();
        name.contains("ore chunk") || name.contains("rock chunk") || name.contains("regolith")
    })
}

/// Readings in a row without rock in the beam before giving up on an asteroid.
const MOST_MISSES: usize = 24;
/// Points to visit in one pass across the rock.
const SWEEP: usize = 24;

type Ore = HashMap<String, (String, f64)>;

fn quantity(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n > 0.)
}

fn cargo_stacks(cargo: &Value) -> Result<Ore, String> {
    Ok(rows(cargo, "items")?
        .iter()
        .filter_map(|item| {
            Some((
                id(&item["item_id"])?,
                (id(&item["type_id"])?, quantity(&item["quantity"])?),
            ))
        })
        .collect())
}

/// What each stack gained since mining began. Everything the pilot already had stays untouched.
fn mined(before: &Ore, now: &Ore) -> Ore {
    now.iter()
        .filter_map(|(stack, (kind, amount))| {
            let had = before
                .get(stack)
                .filter(|(previous, _)| previous == kind)
                .map_or(0., |(_, previous)| *previous);
            (*amount > had).then(|| (stack.clone(), (kind.clone(), amount - had)))
        })
        .collect()
}

/// Points on the side of the rock that faces the ship, in metres from the asteroid's centre. They
/// come from the pieces that are left, so a part already mined away is not among them.
fn aim_points(target: &str) -> Result<Vec<Point>, String> {
    let bearing = call("get_direction", json!({"ball_id":target}))?;
    let shapes = call(
        "get_collision_shapes",
        json!({"ball_id":target,"max_triangles":8000,"reach":20_000}),
    )?;
    facing_points(&bearing, &shapes).ok_or_else(|| {
        let text: String = shapes.to_string().chars().take(300).collect();
        format!("No shape in {text}")
    })
}

fn facing_points(bearing: &Value, shapes: &Value) -> Option<Vec<Point>> {
    let centre = scale(
        vector(&bearing["direction"]).and_then(unit)?,
        bearing["centre_distance"].as_f64()?,
    );
    let object = shapes["objects"].as_array()?.first()?;
    let mut pieces: Vec<Point> = object["faces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|piece| {
            let corners: Vec<Point> = piece.as_array()?.iter().filter_map(vector).collect();
            let sum = corners
                .iter()
                .fold([0.; 3], |sum, &corner| add(sum, corner));
            (!corners.is_empty()).then(|| scale(sum, 1. / corners.len() as f64))
        })
        .collect();
    pieces.extend(
        object["spheres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|ball| {
                let row = ball.as_array()?;
                Some([
                    row.first()?.as_f64()?,
                    row.get(1)?.as_f64()?,
                    row.get(2)?.as_f64()?,
                ])
            }),
    );
    // Live, a structure came in metres from the ship, but the help says from the object's centre.
    let sum = pieces.iter().fold([0.; 3], |sum, &piece| add(sum, piece));
    let middle = scale(sum, 1. / pieces.len().max(1) as f64);
    if norm(middle) < norm(sub(middle, centre)) {
        for piece in &mut pieces {
            *piece = add(*piece, centre);
        }
    }
    pieces.sort_by(|a, b| norm(*a).total_cmp(&norm(*b)));
    let (near, far) = (norm(*pieces.first()?), norm(*pieces.last()?));
    pieces.retain(|&piece| norm(piece) <= near + 0.5 * (far - near));
    // Go across the face in order, so the beam moves in small steps.
    let toward = unit(centre)?;
    let basis = if toward[1].abs() < 0.8 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let side = unit(cross(toward, basis))?;
    pieces.sort_by(|a, b| dot(*a, side).total_cmp(&dot(*b, side)));
    let step = pieces.len().div_ceil(SWEEP);
    Some(
        pieces
            .into_iter()
            .step_by(step)
            .map(|piece| sub(piece, centre))
            .collect(),
    )
}

/// Points across the side that faces the ship, for a rock without a readable shape. They lie in a
/// spiral out to 60% of its size, measured from its centre.
fn disc_points(target: &str) -> Option<Vec<Point>> {
    let bearing = call("get_direction", json!({"ball_id":target})).ok()?;
    let size = bearing["centre_distance"].as_f64()? - bearing["distance"].as_f64()?;
    disc(vector(&bearing["direction"]).and_then(unit)?, size)
}

fn disc(toward: Point, size: f64) -> Option<Vec<Point>> {
    let basis = if toward[1].abs() < 0.8 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let side = unit(cross(toward, basis))?;
    let up = cross(toward, side);
    Some(
        (0..SWEEP)
            .map(|index| {
                let turn = index as f64 * 0.7;
                let out = 0.6 * size * index as f64 / SWEEP as f64;
                add(scale(side, out * turn.cos()), scale(up, out * turn.sin()))
            })
            .collect(),
    )
}

/// Goes through the points and back again, so the beam never jumps across the rock.
fn sweep(points: &[Point], step: usize) -> Option<Point> {
    let last = points.len().checked_sub(1)?;
    let at = step % (2 * last).max(1);
    points
        .get(if at > last { 2 * last - at } else { at })
        .copied()
}

fn mine(mining: &Mining, target: &str, held: &mut HashSet<String>) -> Result<String, String> {
    parked()?;
    let starting = local_contacts()?;
    if !asteroid(&starting, target) {
        return Err("Select an asteroid within 2.5 km.".to_owned());
    }
    let modules = call("list_abilities", json!({}))?;
    let lasers: Vec<_> = rows(&modules, "modules")?
        .iter()
        .filter(|m| m["type_id"] == 95317 && m["online"] == true && m["active"] != true)
        .filter_map(|m| id(&m["module_id"]))
        .collect();
    if lasers.is_empty() {
        return Err("Bring an idle Cutting Laser online first.".to_owned());
    }
    let mut sequence = std::collections::HashMap::new();
    for module in &lasers {
        let beam = call("get_beam_state", json!({"module_id":module}))?;
        if beam["active"] == true || beam["stopping"] == true {
            return Err("Release manually operated mining beams first.".to_owned());
        }
        sequence.insert(module.clone(), beam["last_seq"].clone());
    }
    let before = cargo_stacks(&call("list_cargo", json!({}))?)?;
    *mining
        .before
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some(before.clone());
    let mut known = true;
    let (mut points, note) = match aim_points(target) {
        Ok(points) => {
            let note = format!("Aiming at {} points on the rock", points.len());
            (points, note)
        }
        Err(reason) => {
            known = false;
            (
                disc_points(target).unwrap_or_default(),
                format!("Sweeping the rock's face by its size · {reason}"),
            )
        }
    };
    let mut shaped = Instant::now();
    let mut step = 0;
    let mut misses = 0;
    let (mut on_rock, mut readings) = (0, 0);
    mining.message(note);
    let mut last_process = None::<Instant>;
    let mut tries = HashMap::new();
    let mut last_scoop = Instant::now();
    loop {
        if mining.cancelled() {
            return Ok("Mining stopped.".to_owned());
        }
        if mining.finishing() {
            for module in held.drain().collect::<Vec<_>>() {
                if let Err(reason) = call("stop_mining", json!({"module_id":module})) {
                    held.insert(module);
                    return Err(reason);
                }
            }
            mining.message(format!(
                "The beam was on rock in {on_rock} of {readings} readings"
            ));
            thread::sleep(Duration::from_secs(1));
            // Take everything that is left, one chunk after another.
            let until = Instant::now() + SCOOP_TIME;
            while !mining.cancelled() && Instant::now() < until && chunks_left(&tries)? > 0 {
                if scoop(mining, &mut tries, 5)? {
                    break;
                }
            }
            mining.message(match chunks_left(&tries)? {
                0 => "All ore in reach is scooped".to_owned(),
                left => format!("{left} chunks of ore were left behind"),
            });
            thread::sleep(Duration::from_secs(1));
            if mining.refines_later.load(Ordering::Acquire) {
                return Ok("Mining finished.".to_owned());
            }
            return refine_rest(mining, &before);
        }
        parked()?;
        let contacts = local_contacts()?;
        if !asteroid(&contacts, target) {
            mining.message("The asteroid is gone or out of reach. Finishing");
            mining.finish();
            continue;
        }
        if !mining.cancelled()
            && last_process.is_none_or(|at| at.elapsed() >= Duration::from_secs(15))
        {
            last_process = Some(Instant::now());
            process(mining, &before)?;
        }
        let cargo = call("list_cargo", json!({}))?;
        let free = rows(&cargo, "containers")?.iter().any(|bin| {
            bin["free"]
                .as_f64()
                .or_else(|| bin["free_m3"].as_f64())
                .is_some_and(|n| n > 0.)
        });
        if !free {
            return Ok("Mining stopped. Cargo storage is full.".to_owned());
        }
        // Rock is cut away, so read its shape again now and then.
        if shaped.elapsed() >= Duration::from_secs(20) || misses >= 3 && misses % 3 == 0 {
            shaped = Instant::now();
            if let Ok(fresh) = aim_points(target) {
                points = fresh;
                known = true;
            }
        }
        step += 1;
        let mut cooling = false;
        for (index, module) in lasers.iter().enumerate() {
            if mining.cancelled() {
                break;
            }
            // The lasers start apart and move across the rock together.
            let aim =
                sweep(&points, step + index * points.len() / lasers.len()).unwrap_or_default();
            let [x, y, z] = aim;
            let since = sequence
                .get(module)
                .filter(|v| v.is_u64() || v.is_string())
                .cloned()
                .unwrap_or(json!(0));
            let beam = call(
                "get_beam_state",
                json!({"module_id":module,"failures_since":since}),
            )?;
            sequence.insert(module.clone(), beam["last_seq"].clone());
            let hot = beam["heat"]["overheated"] == true
                || beam["heat"]["level"]
                    .as_f64()
                    .is_some_and(|heat| heat >= 0.95);
            if let Some(failures) = beam["failures"].as_array()
                && failures
                    .iter()
                    .any(|failure| !failure.to_string().contains("TooHot"))
            {
                return Err(
                    "Mining stopped after a beam failure. Check lens, energy and range in-game."
                        .to_owned(),
                );
            }
            if hot {
                cooling = true;
                if held.contains(module) {
                    call("stop_mining", json!({"module_id":module}))?;
                    held.remove(module);
                }
            } else if held.contains(module) {
                readings += 1;
                if beam["hitting"] == true && id(&beam["hit_ball_id"]).as_deref() == Some(target) {
                    on_rock += 1;
                    misses = 0;
                } else {
                    misses += 1;
                    if !known {
                        // Draw the sweep in toward the middle, where there is most rock.
                        for point in &mut points {
                            *point = scale(*point, 0.9);
                        }
                    }
                    if misses > MOST_MISSES {
                        mining.message("The beam keeps missing the rock. Finishing");
                        mining.finish();
                        break;
                    }
                }
                // The game can drop a beam by itself, and the next pass starts it again.
                if call("aim_mining", json!({"module_id":module,"x":x,"y":y,"z":z}))
                    .is_err_and(|reason| reason.contains("not_firing"))
                {
                    held.remove(module);
                }
            } else if !held.contains(module)
                && beam["stopping"] != true
                && beam["heat"]["level"]
                    .as_f64()
                    .is_none_or(|heat| heat < 0.65)
            {
                held.insert(module.clone());
                call(
                    "start_mining",
                    json!({"ball_id":target,"module_id":module,"x":x,"y":y,"z":z}),
                )?;
            }
        }
        if mining.cancelled() {
            continue;
        }
        mining.message(if cooling {
            "Cooling lasers"
        } else {
            "Cutting asteroid"
        });
        if last_scoop.elapsed() >= Duration::from_secs(12) {
            if scoop(mining, &mut tries, 3)? {
                return Ok("Mining stopped. Cargo storage is full.".to_owned());
            }
            last_scoop = Instant::now();
        }
        for _ in 0..5 {
            if mining.cancelled() {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    }
}

/// Whether a job would take only mined ore.
fn draws_only(preview: &Value, runs: u64, stacks: &[&String], ore: &Ore) -> bool {
    let Some([input]) = preview["inputs"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let Some(draws) = input["draws"].as_array().filter(|draws| !draws.is_empty()) else {
        return false;
    };
    let mut used: HashMap<String, f64> = HashMap::new();
    preview["runs"].as_f64() == Some(runs as f64)
        && draws.iter().all(|draw| {
            let (Some(key), Some(takes)) = (id(&draw["item_id"]), quantity(&draw["takes"])) else {
                return false;
            };
            let total = used.entry(key.clone()).or_insert(0.);
            *total += takes;
            stacks.contains(&&key) && ore.get(&key).is_some_and(|(_, amount)| *total <= *amount)
        })
}

/// Time to pick up what is left after mining, at up to 3 seconds a chunk.
const SCOOP_TIME: Duration = Duration::from_secs(120);
/// Times to try one chunk before leaving it.
const MOST_TRIES: usize = 3;

/// The chunks in reach that are still worth trying, heaviest first.
fn chunks(contacts: &[Value], tries: &HashMap<String, usize>) -> Vec<String> {
    let mut chunks: Vec<_> = contacts
        .iter()
        .filter(|object| chunk(object))
        .filter_map(|object| {
            let key = id(&object["ball_id"])?;
            let near = object["distance"].as_f64()? <= 2_500.;
            let tried = tries.get(&key).copied().unwrap_or(0);
            (near && tried < MOST_TRIES).then(|| (key, object["mass"].as_f64().unwrap_or(0.)))
        })
        .collect();
    chunks.sort_by(|a, b| b.1.total_cmp(&a.1));
    chunks.into_iter().map(|(key, _)| key).collect()
}

fn chunks_left(tries: &HashMap<String, usize>) -> Result<usize, String> {
    Ok(chunks(&local_contacts()?, tries).len())
}

/// Takes up to a number of chunks, each on its own. A chunk that is still in space afterwards is
/// tried again later. Returns whether the cargo is full.
fn scoop(mining: &Mining, tries: &mut HashMap<String, usize>, most: usize) -> Result<bool, String> {
    let found = chunks(&local_contacts()?, tries);
    if !found.is_empty() {
        mining.message(format!("Scooping ore · {} chunks in reach", found.len()));
    }
    for key in found.into_iter().take(most) {
        if mining.cancelled() {
            break;
        }
        *tries.entry(key.clone()).or_insert(0) += 1;
        match call("take", json!({"ball_id":key})) {
            Ok(taken) if taken["cargo_full"] == true => return Ok(true),
            // Reeling one in takes 0.6 to 3 seconds by its mass.
            Ok(_) => {
                for _ in 0..12 {
                    thread::sleep(Duration::from_millis(250));
                    let scan = call("list_nearby", json!({"distance":3000}))?;
                    let there = rows(&scan, "objects")?
                        .iter()
                        .any(|object| id(&object["ball_id"]).as_ref() == Some(&key));
                    if !there || mining.cancelled() {
                        break;
                    }
                }
            }
            // One refusal should not end the mining. The chunk may be out of reach or gone.
            Err(reason) => mining.message(format!("A chunk was not taken · {reason}")),
        }
    }
    Ok(false)
}

/// Refines all ore from a trip and empties the processor, once the ship is somewhere safe.
pub fn refine_left(
    mining: &Mining,
    stop: &dyn Fn() -> bool,
    note: &dyn Fn(String),
) -> Result<String, String> {
    let before = mining
        .before
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let Some(before) = before else {
        return Ok("Nothing was mined.".to_owned());
    };
    let fresh = Mining::default();
    // A batch of 25 takes about half a minute, so a full hold can need many of them.
    let mut left = f64::NAN;
    let mut changed = Instant::now();
    while changed.elapsed() < Duration::from_secs(120) {
        let stacks = cargo_stacks(&call("list_cargo", json!({}))?)?;
        let ore = mined(&before, &stacks);
        let now = unrefined(&ore, &recipes_here()?);
        if now != left {
            left = now;
            changed = Instant::now();
            if left > 0. {
                note(format!("Refining at Home · {left:.0} ore still in cargo"));
            }
        }
        if stop() {
            return Ok("Refining was stopped. The processor may hold a batch.".to_owned());
        }
        if !process(&fresh, &before)? {
            return Ok("All mined ore is refined and the processor is empty.".to_owned());
        }
        thread::sleep(Duration::from_secs(2));
    }
    Ok("Refining made no progress for 2 minutes. Some ore or a job is left.".to_owned())
}

fn recipes_here() -> Result<Vec<Value>, String> {
    processor()?.map_or_else(|| Ok(Vec::new()), |factory| recipes(&factory))
}

/// The mined ore that a recipe can use. Minerals gained by refining are no ore.
fn unrefined(ore: &Ore, recipes: &[Value]) -> f64 {
    ore.values()
        .filter(|(kind, _)| recipes.iter().any(|recipe| takes(recipe, kind)))
        .map(|(_, amount)| amount)
        .sum()
}

fn takes(recipe: &Value, kind: &str) -> bool {
    let input = &recipe["inputs_per_run"][0];
    id(&input["type_id"]).map_or_else(
        || {
            input["qualifying_types"].as_array().is_some_and(|valid| {
                valid
                    .iter()
                    .any(|entry| id(&entry["type_id"]).as_deref() == Some(kind))
            })
        },
        |exact| exact == kind,
    )
}

/// Refines and collects what is left, for at most a minute.
fn refine_rest(mining: &Mining, before: &Ore) -> Result<String, String> {
    let until = Instant::now() + Duration::from_secs(60);
    while !mining.cancelled() && Instant::now() < until {
        if !process(mining, before)? {
            return Ok("Mining finished.".to_owned());
        }
        thread::sleep(Duration::from_secs(2));
    }
    Ok("Mining stopped with ore or a refining job left.".to_owned())
}

/// Collects a finished job or starts the next one. Returns whether there is more to do.
fn process(mining: &Mining, before: &Ore) -> Result<bool, String> {
    let Some(factory) = processor()? else {
        return Ok(false);
    };
    let module = &factory["module_id"];
    if !factory["job"].is_null() {
        if factory["job"]["state"] == "ready" && !mining.cancelled() {
            mining.message("Collecting finished processor output");
            call("collect_output", json!({"module_id":module}))?;
        }
        return Ok(true);
    }
    let ore = &mined(before, &cargo_stacks(&call("list_cargo", json!({}))?)?);
    if ore.is_empty() {
        return Ok(false);
    }
    let mut types: Vec<_> = ore.values().map(|(kind, _)| kind.clone()).collect();
    types.sort_unstable();
    types.dedup();
    for recipe in recipes(&factory)? {
        let Some(recipe_id) = id(&recipe["recipe_id"]) else {
            continue;
        };
        let input = &recipe["inputs_per_run"][0];
        for kind in &types {
            if mining.cancelled() {
                return Ok(false);
            }
            if !takes(&recipe, kind) {
                continue;
            }
            let mut stacks: Vec<_> = ore
                .iter()
                .filter(|(_, (tracked, _))| tracked == kind)
                .map(|(stack, _)| stack)
                .collect();
            stacks.sort_unstable();
            let amount: f64 = stacks.iter().map(|stack| ore[*stack].1).sum();
            let runs = (amount / quantity(&input["per_run"]).unwrap_or(1.))
                .floor()
                .min(quantity(&recipe["max_runs"]).unwrap_or(1.)) as u64;
            if runs == 0 {
                continue;
            }
            let order =
                json!({"module_id":module,"recipe_id":recipe_id,"item_ids":stacks,"runs":runs});
            let Ok(preview) = call("preview_recipe", order.clone()) else {
                continue;
            };
            if !draws_only(&preview, runs, &stacks, ore) {
                continue;
            }
            if mining.cancelled() {
                return Ok(false);
            }
            call("start_job", order)?;
            mining.message(format!(
                "Processing {}",
                recipe["name"].as_str().unwrap_or("mined ore")
            ));
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ore_added_since_the_start_is_refined() {
        let before = Ore::from([
            ("1".into(), ("9".into(), 50.)),
            ("2".into(), ("8".into(), 20.)),
        ]);
        let mut now = before.clone();
        now.get_mut("1").unwrap().1 = 65.;
        now.insert("3".into(), ("9".into(), 4.));
        let ore = mined(&before, &now);
        assert_eq!(
            ore,
            Ore::from([
                ("1".into(), ("9".into(), 15.)),
                ("3".into(), ("9".into(), 4.)),
            ])
        );
        let stacks = ore.keys().collect::<Vec<_>>();
        // The shape the game sends, with whole and decimal numbers mixed.
        let preview = |item: u64, takes: f64| json!({"runs": 2, "inputs": [{"draws": [{"item_id": item, "holds": 65, "takes": takes}]}]});
        assert!(draws_only(&preview(1, 15.), 2, &stacks, &ore));
        assert!(!draws_only(&preview(1, 16.), 2, &stacks, &ore));
        assert!(!draws_only(&preview(2, 1.), 2, &stacks, &ore));
        assert!(!draws_only(&preview(1, 15.), 3, &stacks, &ore));
        // A refined run lowers the stack, and with it what is left to refine.
        now.get_mut("1").unwrap().1 = 50.;
        now.remove("3");
        assert!(mined(&before, &now).is_empty());
    }

    #[test]
    fn only_ore_with_a_recipe_counts_as_left_to_refine() {
        let ore: Ore = [
            ("1".to_owned(), ("16".to_owned(), 207.)),
            ("2".to_owned(), ("16".to_owned(), 25.)),
            ("3".to_owned(), ("17".to_owned(), 12.)),
            ("4".to_owned(), ("99".to_owned(), 38_075.)),
        ]
        .into();
        let recipes = [
            json!({"inputs_per_run": [{"type_id": 16}]}),
            json!({"inputs_per_run": [{"qualifying_types": [{"type_id": 17}]}]}),
        ];
        assert_eq!(unrefined(&ore, &recipes), 244.);
        assert_eq!(unrefined(&ore, &[]), 0.);
    }

    #[test]
    fn every_chunk_in_reach_is_tried_heaviest_first_a_few_times() {
        let object = |ball: u64, name: &str, distance: f64, mass: f64| json!({"ball_id": ball, "type_name": name, "distance": distance, "mass": mass});
        let contacts = [
            object(1, "Ore Chunk", 900., 5.),
            object(2, "Ore Chunk", 2_400., 50.),
            object(3, "Ore Chunk", 2_600., 500.),
            object(4, "Flint", 1_000., 900.),
            object(5, "Ore Chunk", 100., 20.),
        ];
        let mut tries = HashMap::new();
        assert_eq!(chunks(&contacts, &tries), ["2", "5", "1"]);
        tries.insert("2".to_owned(), MOST_TRIES);
        tries.insert("5".to_owned(), 1);
        assert_eq!(chunks(&contacts, &tries), ["5", "1"]);
    }

    #[test]
    fn a_rock_without_a_shape_is_swept_from_its_centre_outward() {
        let points = disc([0., 0., 1.], 500.).unwrap();
        assert_eq!(points[0], [0.; 3]);
        assert!(
            points
                .iter()
                .all(|point| norm(*point) < 300. && point[2].abs() < 1e-9)
        );
        let steps = points.windows(2).map(|pair| norm(sub(pair[1], pair[0])));
        assert!(steps.fold(0., f64::max) < 210.);
    }

    #[test]
    fn the_beam_sweeps_the_near_side_of_the_rock_that_is_left() {
        let bearing = json!({"direction": [1., 0., 0.], "centre_distance": 1_000.});
        let shapes = json!({"objects": [{"spheres": [], "faces": [
            [[600, 100, 100], [700, 100, 100], [650, 160, 100]],
            [[600, 0, -90], [660, 0, -90], [630, 30, -90]],
            [[1300, 0, 0], [1350, 0, 0], [1300, 50, 0]],
        ]}]});
        let points = facing_points(&bearing, &shapes).unwrap();
        // The far piece is hidden behind the others.
        assert_eq!(points.len(), 2);
        assert!(points.contains(&[-350., 120., 100.]), "{points:?}");
        let visits: Vec<_> = (0..4).map(|step| sweep(&points, step).unwrap()).collect();
        assert_eq!([visits[0], visits[1]], [visits[2], visits[3]]);
        assert_ne!(visits[0], visits[1]);
        assert!(sweep(&[], 3).is_none());
        // The same rock, given from its own centre.
        let shapes = json!({"objects": [{"spheres": [], "faces": [
            [[-400, 100, 100], [-300, 100, 100], [-350, 160, 100]],
            [[-400, 0, -90], [-340, 0, -90], [-370, 30, -90]],
            [[300, 0, 0], [350, 0, 0], [300, 50, 0]],
        ]}]});
        assert_eq!(facing_points(&bearing, &shapes).unwrap(), points);
        // Captured from the live game for an Assembly, which is a single sphere.
        let ball =
            json!({"objects": [{"faces": [], "boxes": [], "spheres": [[-1292, -1333, 949, 56]]}]});
        let bearing =
            json!({"direction": [-0.61988, -0.63935, 0.45495], "centre_distance": 2_085.03});
        let points = facing_points(&bearing, &ball).unwrap();
        assert!(norm(points[0]) < 2., "{points:?}");
    }
}
