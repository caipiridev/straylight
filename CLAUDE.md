# Working on Straylight with Claude

Read `AGENTS.md`, `ROADMAP.md`, `DECISIONS.md` and `README.md` before working. The roadmap records architecture and verification, and the decisions have IDs. Update both when something changes.

Never commit personal details, such as pilot names, ship IDs, wallet addresses, email addresses, local paths, or where the pub is (system, coordinates, nearby sites). They belong in `pilot.json` (see Pilot settings in the README) or in `CLAUDE.local.md`, which Git ignores.

## Project map

- **TA** is the Tessier-Ashpool structure console in `apps/ta`. Keep it usable with the game closed and preserve the Tauri desktop and Brave workflows. Verify wallet changes with unsigned simulations and mock signing. Live approval belongs to the user in EVE Vault.
- **Visitor dApp** for the pub lives in `apps/ta/visitor`. The shop code is in `apps/ta/src/shop.mjs`, its contract in `apps/ta/contracts/shop`.
- **Continuity** is the desktop flight overlay. `apps/ta/src/Continuity.svelte` owns its controls. In `apps/ta/src-tauri/src`, `continuity.rs` handles flight and cast commands, `flight_path.rs` guarded routing, `training.rs` supervised flights, `dock.rs` docking, `mining.rs` mining, `survey.rs` known asteroids and `ghost_protocol.rs` the game client's bundled CLI.
- **ta-core** in `crates/ta-core` estimates fuel.

## Rules for flight work

- The pilot can take over at any time by steering or casting in the game. Cancel queued commands when that happens, and resume only when the pilot asks.
- Pause and hand control back when telemetry is stale, a route cannot be cleared or hostiles make the next leg unsafe.
- Record fixture results and live results separately.

Build the web assets before the Rust tests, because Rust embeds the Brave wallet page.
