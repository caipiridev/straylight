//! Stillness power estimates from a settled grid. No network, UI or system clock.
use serde::{Deserialize, Serialize};
const SCALE: f64 = 1_000_000_000.0;

#[derive(Deserialize)]
pub struct Grid {
    on_at_last_settled: bool,
    last_settled_ms: String,
    bays: Map<Bay>,
    generators: Map<Generator>,
    modules: Map<Module>,
}
#[derive(Deserialize)]
struct Map<T> {
    contents: Vec<Entry<T>>,
}
#[derive(Deserialize)]
struct Entry<T> {
    value: T,
}
#[derive(Deserialize)]
struct Bay {
    online: bool,
    fuel: Fuel,
}
#[derive(Deserialize)]
struct Fuel {
    fuel_type: Option<String>,
    quantity: String,
    impulse: String,
}
#[derive(Deserialize)]
struct Generator {
    online: bool,
    fuel_type: String,
    impulse_limit: String,
}
#[derive(Deserialize)]
struct Module {
    active_draw_at_last_settled: String,
}
#[derive(Serialize, Debug, Default)]
pub struct Estimate {
    pub fuel: f64,
    pub draw: f64,
    pub rate: Option<f64>,
    pub seconds: Option<f64>,
    pub remaining: Option<f64>,
}
fn scaled(s: &str) -> Result<f64, String> {
    s.parse::<u64>()
        .map(|n| n as f64 / SCALE)
        .map_err(|_| format!("Invalid raw amount: {s}"))
}
pub fn estimate(grid: &Grid, now_ms: u64) -> Result<Estimate, String> {
    let mut out = Estimate::default();
    let generators: Vec<_> = grid
        .generators
        .contents
        .iter()
        .map(|e| &e.value)
        .filter(|g| g.online)
        .collect();
    let mut weighted = 0.0;
    let mut compatible = true;
    for bay in grid
        .bays
        .contents
        .iter()
        .map(|b| &b.value)
        .filter(|b| b.online)
    {
        let fuel = &bay.fuel;
        let mass = scaled(&fuel.quantity)?;
        if mass == 0.0 {
            continue;
        }
        out.fuel += mass;
        weighted += mass * scaled(&fuel.impulse)?;
        compatible &= fuel.fuel_type.as_ref() == generators.first().map(|g| &g.fuel_type);
    }
    for m in &grid.modules.contents {
        out.draw += scaled(&m.value.active_draw_at_last_settled)?;
    }
    // Multi-generator and mixed-fuel grids need the complete pool simulation.
    if let [generator] = generators.as_slice() {
        if grid.on_at_last_settled && compatible && out.fuel > 0.0 && out.draw > 0.0 {
            let impulse = (weighted / out.fuel).min(scaled(&generator.impulse_limit)?);
            let at = grid
                .last_settled_ms
                .parse::<u64>()
                .map_err(|_| "Invalid settlement time")?;
            if impulse > 0.0 && now_ms >= at {
                let rate = out.draw / impulse;
                let seconds = (out.fuel / rate - (now_ms - at) as f64 / 1000.0).max(0.0);
                out.rate = Some(rate);
                out.seconds = Some(seconds);
                out.remaining = Some(seconds * rate);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn single<T>(value: T) -> Map<T> {
        Map {
            contents: vec![Entry { value }],
        }
    }
    fn grid() -> Grid {
        Grid {
            on_at_last_settled: true,
            last_settled_ms: "1000".into(),
            bays: single(Bay {
                online: true,
                fuel: Fuel {
                    quantity: "10000000000".into(),
                    impulse: "5000000000".into(),
                    fuel_type: Some("1".into()),
                },
            }),
            generators: single(Generator {
                online: true,
                impulse_limit: "4000000000".into(),
                fuel_type: "1".into(),
            }),
            modules: single(Module {
                active_draw_at_last_settled: "2000000000".into(),
            }),
        }
    }
    #[test]
    fn accounts_for_elapsed_time_and_impulse_limit() {
        let e = estimate(&grid(), 5000).unwrap();
        assert_eq!(e.seconds, Some(16.0));
        assert_eq!(e.remaining, Some(8.0));
        assert_eq!(estimate(&grid(), 30000).unwrap().remaining, Some(0.0));
    }
    #[test]
    fn mismatched_fuel_has_no_estimate() {
        let mut g = grid();
        g.generators.contents[0].value.fuel_type = "2".into();
        assert_eq!(estimate(&g, 1000).unwrap().seconds, None);
    }
    #[test]
    fn offline_bay_is_excluded() {
        let mut g = grid();
        g.bays.contents[0].value.online = false;
        assert_eq!(estimate(&g, 1000).unwrap().fuel, 0.0);
    }
    #[test]
    fn invalid_amount_is_rejected() {
        assert!(scaled("-1").is_err());
    }
}
