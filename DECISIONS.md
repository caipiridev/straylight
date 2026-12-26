# Decisions

One or two lines each. **Owner** or **Claude** says who decided. Proposed items wait for the owner.

| ID | Decision | By | Status |
| --- | --- | --- | --- |
| D-001 | Decisions get an ID here. The roadmap links to them. | Claude | Active |
| D-002 | Mockups are private web pages in the app's own style. | Claude | Active |
| D-003 | Test offline first. Fly live only with the pilot watching, and record live results separately. | Claude | Active |
| D-004 | The source must be fit to publish. Personal settings stay on the user's machine and are never committed. | Owner | Active |
| D-005 | The warning for being scanned comes first. | Owner | Active |
| D-006 | Continuity shows radar, targets, Fly to, Home, docking and mining first. Rarely used controls go under Advanced. | Owner | Active |
| D-007 | Stop ship and Flee stay visible at the bottom at all times. | Claude | Active |
| D-008 | The radar opens in top view, and dragging rotates it in 3D. | Owner | Active |
| D-009 | Radar rings are logarithmic at 1, 3, 10, 30, 100 and 300 km, with a switch to linear. | Claude | Active |
| D-010 | The danger zone is drawn as a ring around the own ship, since a circle around a hostile bends on a logarithmic scale. | Claude | Active |
| D-011 | Continuity advises to stay, fight or leave before it may fight by itself. | Claude | Active |
| D-012 | Cleaning up personal data and history waits until shortly before the first push to a remote. | Owner | Active |
| D-013 | The radar names asteroids and hostiles in small, faint text, with one name per group. Loot shows as a dot without a name. | Owner | Active |
| D-014 | A group is named after its nearest ship. A label that would cover another is left out. | Claude | Active |
| D-015 | Flee Leaps away for up to 20 seconds, then checks for pursuers. It stays if nobody follows, otherwise it casts Home. | Owner | Active |
| D-016 | Pursuers means a hostile within 30 km, a lock on the ship or fresh damage. Unreadable answers count as danger. | Claude | Active |
| D-017 | Leaving is advised with more than 4 hostiles within 30 km, or any within 20 km. Automatic escape starts at 20 km instead of 15 km. | Claude, from the owner's numbers | Active |
| D-018 | Mining starts from a filterable list of known asteroids that names the destination area. | Owner | Mockup |
| D-019 | Freight jobs should build on Pelusium rather than a new contract. | Claude | Proposed |
| D-020 | TA has tabs at the top: Fleet, then the open structure's sections. A picker appears with more than one structure. | Owner | Active |
| D-021 | The start screen shows no console tabs, since nothing is loaded yet. It has its own two: My fleet and One structure. | Claude | Active |
| D-022 | Change account, Open in Brave and Log out sit in an Account menu. Key figures show on Overview only. | Claude | Active |
| D-023 | Continuity carries the pulsating Straylight emblem and the start screen's glow. | Owner | Active |
| D-024 | The glow is dimmer than on the start screen so readings stay legible, and turns red in danger. | Claude | Active |
| D-025 | Automatic scans of nearby targets stay silent. Only a click on Refresh shows that it is working. | Owner | Active |
| D-026 | Continuity keeps its own asteroid survey in a local database for now. Signal can be connected later. | Owner | Active |
| D-027 | The survey is SQLite, `survey.db` in the app's data folder, outside the repository. Trips fill it, and so does any visit to a site while Continuity is open. | Claude | Active |
| D-028 | The mining list shows asteroid, site and belt, filtered by belt, material and name. Sites that share a name within a belt are numbered in map order. | Owner, numbering by Claude | Active |
| D-029 | Sites without a survey show as Not scouted. A trip there mines the nearest asteroid. Unscouted sites of 400 K or more are hidden. | Claude | Active |
| D-030 | If the chosen kind cannot be reached safely, the trip says so and takes the nearest other asteroid. | Claude | Active |
| D-031 | Materials come from what the cargo gained after refining a trip's ore. | Claude | Active |
| D-032 | With all sensors offline, Continuity warns that hostiles may not show, and trips with a cast do not start. | Claude | Replaced by D-034 |
| D-033 | EF-Map is not used as a source. Its API needs a key given by hand, and it documents no asteroid data for other apps. | Claude | Proposed |
| D-034 | Continuity shows sensors and turrets with small switches in the style of TA. The yellow sensor warning stays, and trips start with sensors off too. | Owner | Switches replaced by D-036, the rest active |
| D-035 | The Modules box leaves out the Material Analyzer and interior weapon support such as the Handling Room. | Owner for the analyzer, Claude for the rest | Replaced by D-036 |
| D-036 | Modules has one three-way button each for Sensors, Turrets, Flight and Industry. Green is on, orange-red is off, yellow is mixed. Turrets include their support modules. | Owner | Active |
| D-037 | A click on a mixed group switches everything on. | Claude | Active |
| D-038 | The Displacement Shield has its own smaller button, blue when up and grey when down. It raises and lowers the shield, and lowering leaves the module online. | Owner, colours and behaviour by Claude | Active |
| D-039 | Modules cannot be switched off from Continuity during a guided flight, a trip or mining. | Claude | Active |
| D-040 | The radar groups structures of one owner within 7.5 km into one marker with a count and the owner's name. The pilot's own structures keep their names. | Owner, distance by Claude | Active |
| D-041 | Structures keep their last known place on the radar when a scan leaves out their bearing, until the measured range disagrees by more than 2 km. | Claude | Active |
| D-042 | After a trip with a cast, Continuity shows time, materials gained, ore left, hostiles and hull damage above the mining details. The summary is also written to the trip log. | Owner, layout by Claude | Active |
| D-043 | TA has a Freight tab with Pelusium's public jobs, view only. It loads when opened and on Refresh, and leaves out sample jobs. | Owner, details by Claude | Active |
| D-044 | Pub guests are not added to the Tribe mates list, because that list also covers cargo and module switches. Guests get a docking rule of their own. | Claude, confirmed by the owner | Active |
| D-045 | Docking at the pub can be opened to everyone and closed again from TA's Access tab, approved in EVE Vault. Individual pilots cannot be blocked this way. | Owner | Active |
| D-046 | The Tribe mates list is kept to a few trusted pilots. Everyone else visits as a guest. | Owner | Active |
| D-047 | A self-service guest list with blocking is built only if a visitor causes trouble. | Claude | Proposed |
| D-048 | Corp chat AI is dropped, because the game offers no command to send chat messages. | Owner | Active |
| D-049 | The pub sells inoculations and salves from the DES. Buyers pay in EVE inside the same transaction that hands over the goods. | Owner | Active |
| D-050 | LUX is not used for automatic sales. It exists only in the game, so a contract cannot check that it was paid. | Claude | Proposed |
| D-051 | Prices: 20 EVE for each inoculation or salve, and 0.2 EVE per kg of C-Fuel (200 EVE per t). | Owner | Active |
| D-052 | Every offer is a fixed lot at a fixed price: 1 and 10 pieces, or 1, 10, 100 and 1,000 kg. A purchase combines up to 40 lots. This keeps CCP's payment contract unchanged. | Claude | Active |
| D-053 | All variants of a product cost the same, and the buyer picks one. | Claude | Proposed |
| D-054 | The shop sells from one DES only, for now the first one, `1000001843050`. TA can switch to another. | Owner | Active |
| D-055 | The shop page reads offers and prices from the chain, and ignores any offer that TA would not have written. | Claude | Active |
| D-056 | C-Fuel starts switched off in TA. Buyers can take everything of a product on sale, and the first DES holds the fuel reserve. | Claude | Proposed |
| D-057 | Goods go into the bay with the most free space on the buyer's docked ship. | Claude | Active |
| D-058 | The payment contract is published once from TA with EVE Vault. The right to upgrade it goes to the owner's wallet, and can be given up later. | Claude | Proposed |
| D-059 | The pilot name and ship ID live in `pilot.json` on the pilot's computer, never in the repo. | Owner | Active |
| D-060 | The repo starts with one clean commit. The older history stays on the owner's computer, because it holds personal details. | Claude | Active |
