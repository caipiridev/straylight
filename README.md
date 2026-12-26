# Straylight • TA

Tessier-Ashpool Heavy Industries · The Outer Rim Coalition

[Architecture diagram, roadmap and next steps](ROADMAP.md)

## Run on this Mac

The built Apple Silicon app runs independently of the development server and EF client.

```sh
cd ~/dev/straylight
open target/release/bundle/macos/Straylight.app
```

After the intro, select **Continue with saved wallet** or enter a different public Sui wallet address to load its fleet. Straylight remembers the last selected address locally, including after logout. You can also open the saved structure, look up a structure by ID, or launch Continuity from this screen.

Refresh the saved copy to load Stillness. Use **Open in Brave** for the selected entity. The app briefly serves only the browser assets on an available loopback port. The selected ID is passed in the URL fragment. Keep Straylight open until the page loads. After two minutes the listener stops, so reopen via Straylight if a browser reload fails. The page itself continues to query Sui.

Connect EVE Vault with the appropriate Sui testnet account in Brave. Review the ID, action and gas before signing. Membership changes can affect other structures using the same manifest. A power request can interrupt other services. Refresh after settlement to check the grant. The metadata rename was confirmed through EVE Vault. See the roadmap for verification status by operation.

The local snapshot is excluded from Git and the wallet build. The desktop bundle includes it and should be kept private. Without a snapshot, enter a full entity ID or in-game ID and click Load. Public queries go to Sui testnet. Selected item art requests go to Trinary Exchange.

## The Rusty Thruster visitor dApp

Select The Rusty Thruster in Straylight and choose **Open visitor dApp**. Desktop opens the embedded visitor page in Brave through the loopback server. The Brave operator console links to the same visitor page. For standalone development, run `npm run dev:visitor` from `apps/ta` and open [the local preview](http://127.0.0.1:5174/). See [visitor setup and verification](apps/ta/visitor/README.md).

## Continuity flight overlay

Open **Continuity** from the desktop console header, or launch the local preview directly:

```sh
open -n target/debug/bundle/macos/Straylight.app --args --continuity
```

This preview uses the macOS Stillness install and a Ghost Protocol pairing called **Straylight**. If Continuity is disconnected, choose **Open EVE Frontier** to open the launcher. Start Stillness, log in, and enable **Allow external programs** under **Settings → Ghost Protocol**. Continuity checks for a connection automatically and offers **Pair Straylight** if needed. Approve the request in EVE Frontier.

Undock in-game and bring propulsion online. In Continuity, search the nearby list by name, type, or item ID, select a destination, and choose a stopping distance before clicking **Fly to**. Use **Set** to apply manual throttle or **Stop ship** to end guided flight.

**Leap · 2 s** sends a short Leap in the direction the ship is already facing, then requests release. Stop guided flight first and bring Leap and a booster online in-game. **Release Leap** is available while the module shows active. Closing the window does not send Stop. Continuity runs in its own floating macOS window. If macOS keeps it outside the game's fullscreen Space, use EVE's windowed mode.

**Fly to** Leaps as often as it saves time on the pilot's measured ship with two Leap Twin Boosters, and turns to brake after each one. Long Leaps stay at least 10 km from every structure. From within 20 km a short one goes closer, at least 4 km from other structures, and the last stretch uses normal thrust. If it cannot Leap, the message says why. It turns between Leaps without stopping. Steering or **Stop ship** ends the flight. Under attack it Leaps away and casts Home. Other ships use one brief Leap when there is at least 20 km of clear room. **Stop ship** cancels the sequence, including any queued resumption of the approach.

**Dock at the pub** flies that ship to The Rusty Thruster, lines up above its docking clamp and backs onto it. It never connects to other parts. If the clamp is taken or offline, it stops and says so. **Undock** leaves the clamp and moves 600 m away, so others can dock. Cargo is moved in the game.

The **Nearby map** plots the ship, up to 24 targets, and the estimated stop point in a top-down X/Z view. Select a dot or a row in **Nearby targets**. Use the category filters to narrow the list and the star to pin a target. Pinned targets sort first and get map priority after the selected target and active route. The Pinned filter also shows saved targets outside the latest scan. Pins with a stable item ID survive a reload. Contacts identified only by a local ball ID remain pinned while they appear in consecutive scans. Stop distance is measured from the object's surface and defaults to 2 km for asteroids and loot, 30 km for identified NPCs and threats, and 500 m for other objects. You can edit it before flying. If you're already inside the requested gap, Continuity plots and sends a waypoint outward from the target's latest bearing. The solid course is the active leg. A fixed outward waypoint stays fixed after it is sent, while the target marker keeps updating.

The nearby list requests contacts within 500 km, subject to Ghost Protocol’s 100-object limit and the contacts the client can see. NPCs within 7.5 km of a group’s first contact share a numbered map dot. Click the dot to select its first contact, or use the nearby list to select a specific member.

**Modules** switches the ship's sensors, turrets, flight and industry modules as groups. Hover over a button to see which are on. **Shield** raises or lowers the Displacement Shield. While all Gravity Sensors and Ion Tubes are off, Continuity warns that hostiles may not show.

**Mining** lists known asteroids by site and belt. Filter by belt, material or name, select one, and choose **Mine at** the site while the ship is at Home. The trip casts there, mines for 5 minutes and returns Home. The survey is stored in `survey.db` in the app's data folder on this computer. It grows with each trip and when you visit a site with Continuity open.

Each radar ring is labeled with its distance from the ship. For **Mine the selected target**, stop within 2.5 km of a selected asteroid and bring a Cutting Laser online. Start auto-mining from the overlay. It watches beam heat and checks periodically for new ore chunks in scoop range. Every 15 seconds or so the session checks the online processor. It collects ready output into cargo and uses an idle processor to refine one batch of ore attributed to a scoop in this run. It previews the exact cargo draws before starting each batch. Mining stops on a movement request from the pilot, nearby threats, a beam or cargo failure, or full storage. **Stop mining** and **Stop ship** release the session’s beams.

For an in-system cast, choose **Load cast sites**, select a destination and click **Cast**. Use **Find clear aim** to plot without starting. Continuity plots the cast and checks the first 50 km along the aim with Ghost Protocol. If that path is blocked, it looks for a clear sideways move, starting with 50–100 km candidates and trying longer moves when needed. It replots and scans again from the new position. **Cast** then starts the charge, unless the quote warns that the cast may break.

To save a **Home**, stop in open space with 10 km of clear room near your structure and choose **Set Home here**. **Return to Home** Leaps back when the ship is within 300 km. From farther away in the same system it finds a clear aim, starts the cast and follows it to landing. Approach the structure separately. **Stop ship** also cancels a cast that Continuity plotted, up to the moment the charge completes.

**Training** runs a supervised exercise with checked Leaps where there is room and normal thrust elsewhere. Start with **Practice leg**, which flies 2 km from where you are. **Circuit** Leaps once around the structures near the ship, at least 10 km from each, without casting. It needs Home set in the same system. **Mine** casts to the site, mines the nearest asteroid for 5 minutes, scoops the ore, casts Home and refines the rest there. **Approach** and **Full loop** start at Home and use the site chosen under **In-system cast**. Steer, throttle or choose **Take over** at any time to end the run. Each run saves a log and shows its path when it finishes.

Continuity checks its guided legs against contacts that Ghost Protocol identifies as hostile. It tries a waypoint around concentrations of hostiles, keeps a nominal 30 km surface buffer, and requests Stop if a new threat crosses the active leg. The map shades the projected buffer around plotted contacts. Throttle and manual Leap check the heading before applying thrust. Coverage depends on contacts visible to the client.

Open **Flight calibration** under **Advanced**, **Manual flight** to record a maneuver while flying in open space. Start before applying control input and stop after the maneuver settles. Use separate runs for normal acceleration, a normal stop, a Leap pulse and a flip-and-brake. The recorder samples speed, position, velocity, heading, throttle and Leap state through read-only Ghost Protocol calls. Copy the JSON from the panel before starting another run. Record the ship fit and maneuver conditions alongside each capture so the results can be compared.

### Pilot settings

Settings about you stay on your computer. Create `~/Library/Application Support/dev.straylight.ta/pilot.json`:

```json
{ "character": "Your pilot", "ship": 1000000000001 }
```

Both are optional. `character` picks the client when several run. `ship` is the item ID of the ship that the Leap distances were measured on: one with two Leap Twin Boosters. Without it, Continuity flies more carefully and does not dock. Restart Straylight after a change.

## Development

Rust, Cargo, rustfmt and Clippy are installed through rustup. Tauri 2 and Svelte 5 are installed locally via npm. Open a new Terminal, or source the environment in an existing one.

```sh
source "$HOME/.cargo/env"
cd ~/dev/straylight/apps/ta
npm run desktop
```

Edit src/App.svelte or src/app.css for hot reload. The dev server binds 127.0.0.1 port 5173. Restart desktop development to rebuild the embedded Brave page. The production app does not use this fixed port.

## Fresh Mac setup

Install Xcode Command Line Tools if absent and install a current LTS Node.js with npm from https://nodejs.org/. Follow https://rustup.rs/ and https://v2.tauri.app/start/prerequisites/ for the Rust setup. On a fresh checkout use these steps once.

```sh
xcode-select --install
# Wait for the installer to finish before proceeding.
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --component rustfmt,clippy
source "$HOME/.cargo/env"
cd ~/dev/straylight/apps/ta
npm ci
npm run check
npm run build
npm run desktop
```

## Tests and local macOS release

```sh
cd ~/dev/straylight/apps/ta
npm run check
node --test src/*.test.mjs
npm run build
cd ../..
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cd apps/ta
npm run bundle
cd ../..
codesign --force --sign - target/release/bundle/macos/Straylight.app
codesign --verify --deep --strict target/release/bundle/macos/Straylight.app
```

The local ad hoc signature is for development. It is not Apple notarization. Build the web assets before workspace tests because Rust embeds the wallet page at compile time.

With the game running and Straylight paired, this read-only check compares the persistent Ghost Protocol connection with the CLI and prints the average call time:

```sh
cargo test -p straylight-ta live_ -- --ignored --nocapture
```

## Learn Rust through this project

Start at crates/ta-core/src/lib.rs. The estimate function takes a grid and a timestamp and returns a Result. It models one online generator, matching fuel and constant module grants. Runtime stays unknown for unsupported grids. Try adding a test for a generator going offline and run `cargo test -p ta-core`. No UI is needed.

The command in apps/ta/src-tauri/src/lib.rs connects Svelte to Rust. The browser handoff lives in browser.rs. Sui lookups and wallet calls remain in src/chain.mjs and src/wallet.mjs. The browser uses its own JavaScript estimate. The client should be rechecked against current EF contracts before future cycle upgrades.

## License

[MIT](LICENSE). The payment contract is from CCP's builder-scaffold, also MIT. The Oxanium font has its own [license](apps/ta/src/fonts/Oxanium-OFL.txt).
