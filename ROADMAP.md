# Straylight roadmap

Updated 26 December 2026 · Current priority — supervised Continuity flight training

Straylight brings together **Tessier-Ashpool Heavy Industries (TA)**, part of The Outer Rim Coalition (TORC), and **Continuity**, the flight assistant. TA manages structures independently of the EVE Frontier client. The Rusty Thruster is the owner’s pub and the first test case for a rider-facing Docking Exchange Storage (DES) app.

## How the projects fit together

```mermaid
graph TD
    S[Straylight]
    S --> TA[Tessier-Ashpool Heavy Industries]
    S --> C[Continuity]
    TA --> M[Structure Management]
    TA -->|Visitor preview| D[Public DES dApps]
    M --> W[EVE Vault]
    M -->|Public reads| B[Sui Blockchain]
    D -.-> W
    D -->|Public reads| B
    W -->|Approved transactions| B
    C --> G[Ghost Protocol]
    G --> E[EVE Frontier Client]
```

Dotted arrows mark planned integrations. TA reads Stillness data from Sui testnet. Its Tauri desktop app opens Brave for wallet approval and can open The Rusty Thruster visitor preview. The dApp gives riders public stock and character-list checks while TA remains the operator console.

## Delivery order

1. **Redesign TA.** Start by comparing the references below and capturing the existing desktop and Brave workflows. Prototype Overview and Storage using The Rusty Thruster. Check narrow windows, keyboard navigation, long names, missing artwork and disconnected, stale and pending states. Then extend the design to power, access, layout and settings.
2. **Discover and manage multiple structures.** Follow wallet → character → structure capabilities, include directly owned structures and deduplicate. Start with a fleet list showing fuel endurance, power and storage. Keep manual lookup available.
3. **Prototype The Rusty Thruster dApp.** Verify Cycle 8 entry points, DES permissions, sponsorship and settlement. Start with a read-only visitor view. Test what a guest, TORC member and operator can each see and do.
4. **Explore programmable exchange and access.** Validate owner-authorized and guest flows with Move contracts on testnet before enabling trades. Check quantities, variants, capacity, fees, cancellation and settlement.
5. **Return to Continuity.** Use Ghost Protocol for flight and precision approach. Target macOS and Windows. Follow the active sequence below.

### Active Continuity sequence

The next milestone is a supervised out-and-back exercise on the ship. Add a pilot-selected in-system Home and a manual **Cast to Home** action in Continuity. Select a nearby site with a verified temperature below 400 K, a few asteroids and room to fly around obstructions. Train the assistant to cast out, fly a short route while avoiding obstructions and hostile NPCs, and cast back. The pilot observes and can take over at any point. Confirm live cast execution and takeover signals before relying on them. See the [Claude handoff](CLAUDE.md#next-milestone--supervised-flight-training) for the exercise and verification plan.

Follow that exercise with supervised mining, ore collection, concurrent reprocessing and NPC defense. Revisit longer automation after repeated supervised runs. These are planned milestones. The cast out and back is verified live. The obstacle circuit is built and tested offline, and has not been flown.

### Live catalog check for the training sortie

Read-only calls on 25 December 2026 with the pilot undocked. No flight or cast command was sent.

- **Cast execution.** The catalog offers `cast_commit` to start charging and `cast_abort` to cancel a charge. `get_cast_status` reports charging, phase and the arrival outcome. A live commit and arrival remain unverified.
- **Takeover signals.** `get_flight_input` reports held keys, throttle, and why guided flight ended, including `pilot took control`. How a pilot's own cast appears during a run remains unverified.
- **Temperature.** `get_map_info` returns a site's local temperature in kelvin when given its cast target ID. `get_temperature` reads the ship's internal and external temperature for checking on arrival. Site contents were not reported remotely.
- **Site candidates.** Site A is well below 400 K, was already visited, and was the nearest landscape site. Its quote was castable with about 14 s of charging and 209 kg of fuel. Asteroids, obstructions and hostiles there still need scouting.
- **Home.** The Rusty Thruster was absent from all 66 cast targets, and the visible and owned structure lists were empty. The cause is unconfirmed. A quote for a hop of the same length as the Site A cast was castable with a 5.5 m landing spread, so a hop to a saved point near the pub is a candidate return path. Its arrival chance was not reported.
- **Target paging.** `list_cast_targets` returns 60 targets per page. Continuity now reads every page.

### Home and cast cancellation

Decided with the pilot on 25 December 2026. Home is a saved clear point near The Rusty Thruster, and the approach to the pub is a separate step. A bail-out always goes to a planet or one of its moons, never a sun. The cast list includes suns (`B44|A11 - S1` and `S2`), so bail-out selection must filter by celestial kind. Bail-out selection is not built yet.

- **Set Home** saves the system, position and nearest owned structure's assembly ID in the app data folder. The ship must be stopped, undocked and have 10 km of clear space. Replacing a saved Home needs a second click.
- **Cast to Home** plots a hop to that point through the same guarded aim check as other casts. It is offered in the same system from at least 10 km away. Continuity then starts the charge and follows it to landing. **Cast** does the same for a listed site. Neither starts a cast that is unavailable or may break.
- **Stop** cancels a cast that Continuity plotted, before or during charging, even if the ship refuses the Stop command. It leaves a departed cast and the pilot's own plot to another destination alone.

Stop cancelled a live prepared plot, confirmed by `get_cast_status`. Rust fixtures cover these cases, and a headless Brave check with a mocked desktop API covered the Home panel. Stop also cancelled a live charge that Continuity had started, after two to three seconds. The ship stayed in place and could cast again. Ghost Protocol calls through the bundled CLI took 1.3 to 1.8 seconds each, so Stop now aborts a charging cast first. The persistent connection below replaces those one-shot calls.

The first live plot to Site A on 25 December 2026 corrected two assumptions. No cast was started.

- **Reported heading is not the cast direction.** The game aligns the emitters, and the ship's Torches are mounted aft. On the outbound plot the reported heading was opposite to travel. On the return it was unchanged and matched travel, so the heading reading may be stale or the emitters may work both ways. Continuity had waited for the heading to align. It now uses the game's reported travel direction and emitter offset, and scans the matching beam.
- **A plot names no target.** `get_cast_status` returned no target ID, so Continuity recognises its own plot by the quoted distance, to within 1,000 km.

The live reply's shape is now used in the fixtures. Saving Home worked live, 82.8 km from The Rusty Thruster.

#### First supervised cast · 25 December 2026

- **Outbound verified.** The corrected aim check reported a clear lane. The pilot started the cast, and the game reported `Cast successful` with no offset. The ship arrived stationary and undamaged. The external temperature matched the map's reading.
- **Starting a cast in the game.** Continuity's plot alone did not let the pilot start charging. They had to select Site A on the map and press F to lock it, then hold F for about 14 seconds. A saved Home is a bare point and may have no map target to lock, so Continuity starts casts with `cast_commit`.
- **Site survey.** Site A's structure starts about 33 km from the landing point, along the inbound line of travel. No ships or NPCs were listed within 500 km. The only asteroids listed were two Flint at about 180 and 185 km, so check that distance when planning the training circuit.
- **Bail-out depends on location.** One planet was castable with full arrival chance from Home's area, but certain to break from Site A, as were two of its moons. Two colder planets quoted full arrival chance. Quote bail-outs again at each stop and reject any with a break warning. `castable` stays true for a cast that is certain to break.
- **Return verified.** Continuity plotted the hop and reported a clear lane. The assistant sent `cast_commit` through Ghost Protocol at the pilot's request. The ship landed about 3 m from the saved Home. On a second round trip Continuity started and followed both casts itself, straight after a cancelled charge. The pilot reported that it worked, and a live read placed the ship stationary and undamaged about 8 m from the saved Home.

### Persistent Ghost Protocol connection

Continuity now keeps one `ghostprotocol mcp --meta` process open. On 25 December 2026 a live read-only test averaged 0.25 seconds per call, against a 1.35-second median for the one-shot CLI. Calls run side by side. With 24 bearing reads already queued, one more call returned in 1.15 seconds. The `--reuse-connections` option took 2.4 seconds under the same load, so it is not used.

- A command whose reply is lost is reported and never sent again, since it may have taken effect. The next call starts a new process.
- The one-shot CLI remains the fallback when the process cannot start, and still handles pairing.
- **Recheck Leap timing before relying on it.** The Leap trials included the slower activation and release calls, so the same nominal hold should now be shorter and produce less speed. Use normal thrust for the obstacle circuit and repeat the open-space trials afterwards.

The pilot confirmed live that the overlay is quicker and that Stop cancels a charging cast sooner. A completed cast and guided flight over the new connection still need a live check.

### Training flights

Continuity has a **Training** panel with four exercises. **Circuit** Leaps once around the structures near the ship, at least 10 km from each, without casting. **Practice leg** flies 2 km from the current spot. **Approach** casts to a chosen site, flies up to 20 km toward its nearest structure and casts Home. **Full loop** adds up to four 5 km legs beside the structure. These are implemented and covered by a simulated game offline. The practice leg and the approach have been flown live.

- **Thrust.** Training flies straight legs to points on normal thrust and never uses the Fly to route. The circuit flies every hop with Leap. The approach and loop also use Leaps sized from the distance, on the ship with two boosters only. Each needs 4 to 40 km of room before the structure's 10 km line, a fresh clear scan and no hostile near the line. Full brake follows at once. If the release is not confirmed within 1.5 seconds of the hold, a second thread sends Stop.
- **Structures.** Each leg is chosen from a 26-direction scan and must keep 10 km from every surface seen on the flight. In flight, a surface within 5 km ahead, or one that breaks the margin, ends the leg and another is planned.
- **Hostiles and heat.** The 30 km hostile buffer applies throughout. A hostile inside it, 400 K outside, or 80% of the ship's overheat limit sends the ship Home. If Home cannot be reached, it casts to the nearest reachable planet or moon below 400 K, never a sun.
- **Leaving past a hostile.** The cast Home and the bail-out still refuse a lane blocked by a surface, but not one passing a hostile, since waiting beside it is worse.
- **Control.** Steering, throttle, the pilot's own Leap or cast, **Take over** or **Stop ship** ends the run. It never resumes by itself. Readings older than 3 seconds stop the ship and hand over. Closing Continuity stops a training leg.
- **Leftover plots.** Live, cancelling a charging cast left its plot behind with nothing shown in-game, which blocked the first training start. Stop now clears both, and training clears an idle plot before it starts. The fix has fixture coverage only.
- **Log.** Each run saves its readings, orders, replies, notes and outcome under `training/` in the app data folder.

**First live practice leg · 25 December 2026.** The run stopped itself after 4.6 seconds and about 5 metres, and handed control back. The scan's upward beam already lay along the leg, so the turn was mistaken for a loss of heading. The check now waits for the ship's nose to reach the leg, and allows 3 seconds off the line. The simulated ship now turns gradually, which reproduced the fault. The log shows that the reported heading does update during a turn.

**Practice leg verified live · 25 December 2026.** The ship flew the 2 km leg near Home in about 39 seconds, reached 77.5 m/s, stopped 100 m from the point as requested, and the run completed. The nose reached the leg about 3 to 4 seconds after the order. Readings arrived every 0.7 seconds on average, 1.5 at worst. In a second run the pilot steered 9 seconds into the leg. The game reported the takeover, and training ended without sending another command.

**First live approach · 25 December 2026.** The cast to Site A arrived. Training confirmed the temperature, found no hostile nearby, named a planet as the bail-out and measured the structure at 32.7 km. It then stopped itself 6 seconds into the approach leg. The ship lands facing away from the structure and needs about 6 seconds to turn round, and the 3-second drift limit was counted from the start of the turn. It now counts from when the nose is on course. A slower simulated turn reproduces the fault. The approach leg and the return within one run are still to be verified live.

**Approach leg verified live · 25 December 2026.** The ship flew the 20 km leg at 78 m/s in about 4.5 minutes and stopped 12.8 km from the structure. The automatic return then failed, because training sent Stop twice within half a second and the game refused the second with `ThrottleGeneric`. Calls now wait out a brief throttle and send again, since a refused command has no effect. The same return code then cast the ship Home from Site A. See the uninterrupted run below.

**Leap measured again · 25 December 2026.** Twelve live trials in clear space near Home, each from rest, with a full Ctrl brake straight after release. Pulse is the measured time from the press to the release reply.

| Hold | Pulse | Top speed seen | Braking distance | Total distance | Total time |
|---|---|---|---|---|---|
| 0 ms (2 trials) | 0.44 s | 7–12 m/s | 1–3 m | 3–6 m | 1.5–2.5 s |
| 100 ms (2 trials) | 0.52–0.73 s | 31–52 m/s | 18–42 m | 26–72 m | 2.1–3.5 s |
| 250 ms (2 trials) | 0.92 s | 137 m/s | 0.2 km | 0.27 km | 5 s |
| 500 ms | 1.06 s | 449 m/s | 1.1 km | 1.3 km | 8 s |
| 750 ms | 1.20 s | 594 m/s | 1.7 km | 2.0 km | 10 s |
| 1,000 ms | 1.57 s | 943 m/s | 3.2 km | 4.1 km | 13 s |
| 1,500 ms | 2.19 s | 1,490 m/s | 5.6 km | 7.2 km | 15 s |
| 2,000 ms | 2.81 s | 2,307 m/s | 9.0 km | 12.1 km | 17 s |
| 2,500 ms | 2.89 s | 2,432 m/s | 9.9 km | 13.4 km | 17 s |

Command overhead added 0.4 to 0.8 seconds to the hold, so plan from the measured pulse and allow for the slowest overhead. The older trial table in Fly to assumes far longer pulses, so it expects much more travel than these holds now give. Replace it before relying on its hold selection. Most holds have one trial each.

**Out-and-back with Leap verified live · 25 December 2026.** The ship cast from near Home to Site A, found the structure at 33.4 km, and used one 2-second Leap that covered 10.3 km in 17 seconds. It flew the last 10.9 km on normal thrust, stopped with a closest surface reading of 12.1 km, and cast Home without help. The run took 5 minutes 35 seconds. The approach itself took about 3 minutes 10 seconds, against about 4.5 minutes on normal thrust alone. It was started from the live test `flies_an_exercise`, which runs the same code as the panel. Takeover during the Leap or braking, and the overdue-release Stop, have fixture coverage only.

**First live loop, ended by a hostile · 25 December 2026.** Two 2-second Leaps covered 11.3 and 10.9 km, which brought the approach to about 2 minutes 20 seconds from a structure first read at 40.4 km. The first 5 km loop leg was completed and the second was under way when a contact counted as hostile came inside the buffer. Training stopped the ship, cast Home and arrived. The closest surface was 12.1 km. This verifies hostile detection and the early return live. The pilot confirmed a real attack and hull damage, so the rule stays as it is. The log did not name the contact, and later runs will record its type and range. All four loop legs in one run are still to be flown.

**Flip and reverse Leap braking measured live · 25 December 2026.** After release, training turns the ship against its travel, taps Leap in reverse and finishes with the brake. By the end of the turn the ship has slowed but still drifts outward, at about 1,100 m/s after a 5-second Leap, and the reverse tap cancels that. Holds of 500 to 1,000 ms in reverse overshot, so the tap is now 250 ms above 900 m/s and a bare press above 450 m/s. With those taps, two 5-second Leaps covered 27.1 and 27.9 km in about 15 seconds each, and two 3-second Leaps covered 16.4 and 15.1 km in about 14 to 15 seconds. One Leap press was accepted without engaging, so training now tries once more. That retry has not been seen live.

**Long Leap measured live · 25 December 2026.** Two single Leaps in open space, 12 and 15.8 seconds, peaked at 6,276 and about 6,690 m/s. Speed follows v = 7,000 × (1 − e^(−t/5.03)) m/s, with t counted from about 0.85 seconds after the press, so the top speed is about 7,000 m/s by extrapolation. Flip and reverse Leap bring the ship to rest in about 3.95 seconds' worth of its speed at release, 26 to 27 km from 6,700 m/s. The first leg covered 73.1 km in 26.9 seconds. The second was planned for 100 km and covered 101.5 km in 29.1 seconds, with its release about 0.5 seconds later than ordered. Internal heat rose by about 8 K and the capacitor was full afterwards. The reverse table now has a 500 ms tap above 1,500 m/s, which has not fired live yet.

**Leap sized from the distance · 25 December 2026.** Training now interpolates the measured distances to pick the hold, and requires clear room for a release half a second late plus 15%. The approach Leaps up to six times until it is within 15 km of the structure, and each 5 km loop leg is one Leap of about 1.3 seconds. Normal thrust remains as the fallback. The scan reaches 50 km and 10 km stays clear beyond the room, so a hold is at most about 5.7 seconds. Longer Leaps need another check of the way beyond the scan.

**Full loop verified live · 25 December 2026.** The ship cast to Site A, Leapt 22.7 km from a structure read at 40.3 km, flew all four loop legs with one Leap each and cast Home. The run took 7 minutes 19 seconds, the closest surface was 11.9 km away and no hostile appeared. The second approach Leap was refused because drift during the turn left it about 40 m short of room, so 118 seconds went to a slow leg. The approach now plans with 500 m to spare. The loop Leaps covered 6.5 to 7.3 km for a planned 5 km, and that measurement is now in the table. Both changes have fixture coverage only.

**First live mining trip · 25 December 2026.** The **Mine** exercise casts to the site, Leaps toward the nearest listed asteroid, closes to 1.5 km on normal thrust, mines, scoops and refines for 5 minutes and casts Home. Live, six Leaps covered 165 of 180 km to a Flint in about 3 minutes 45 seconds and the last 14 km took another 3 minutes. The lasers cut for about 2 minutes and scooped twice, bringing in 12 Fieldstone. Then the beam missed the rock and training cast Home. Refining never started. The 12 Fieldstone were refined afterwards by command into about 41 tonnes of minerals. Mining now counts as ore whatever cargo gained since it began, aims at the nearest rock that is left when the beam misses, and refines and collects the rest before leaving. Those three changes have fixture coverage only, and the shape reply used for aiming has not been read live.

**Fly to uses the training Leaps · 25 December 2026.** On the ship, Fly to now Leaps as often as it saves time, sized from the distance left. Each Leap stays at least 10 km from every structure within 200 km and goes around when the straight way is blocked. It then finishes on normal thrust, reports why when it cannot Leap, and writes a log beside the training logs. The older single-Leap code and its distance tables are gone, so the Fly to notes elsewhere in this file describe earlier versions. Other ships keep the previous behavior. Under attack Fly to stops the ship and hands over. It does not escape by itself.

Live, from Home toward The Rusty Thruster, the first run ended after one Leap. The game reported Leap as already off when the release was sent, and that was read as a pilot takeover. The ship coasted to rest 49.5 km out. It is unknown whether the pilot or the game ended that Leap. The ship's speed now decides whether a Leap ran its time, was let go early or never engaged. The second run covered the remaining 49.5 km with three Leaps of 32.5, 12.0 and 11.4 km, which includes a way around, and stopped 1,994 m from the Thruster after 5 minutes 25 seconds. About 3 minutes 30 seconds of that was the last stretch on normal thrust. The speed check has fixture coverage only, since no Leap ended that way again.

**Planned routes and a complete mining trip · 25 December 2026.** Flights to an object or a point now follow one route planned ahead from the measured Leap speed and drift, straight or with one bend. Between legs the ship turns without stopping, and it flips and brakes only at the end. Positions are read afresh for every plan. The rules behind it:
- **Home.** Home moved to a clear point 20.7 km from The Rusty Thruster. Within 300 km the ship returns by Leap, from farther away by cast. An escape always casts. **Cast to Home** is now **Return to Home**.
- **Hostiles.** Cruises and mining leave only when the hull is hit or a hostile comes within 15 km. After an escape without damage, with every hostile at least 30 km away, a mining trip stays and tries once more. The 15 km is a choice, since the hostiles' range is unknown. Straight training legs, the circuit and the loop still use 30 km. A wreck no longer counts as hostile.
- **Leap going off.** The game sometimes drops a held Leap while nobody touches the controls. Training plans again, and only steering or Stop hands control over. An accepted press that does not start Leap is released and pressed again. If an escape Leap never starts, the ship still casts Home.
- **Mining aim.** The beams sweep across the side of the rock facing the ship. They use its collision shape if the game gives one. For the Flint at Site B it returned no objects, so they follow a spiral sized from the rock.
- **Fly to** escapes an attack like training does.

Live results:
- **Site A, not mined.** Six hostiles were near on arrival. The escape Leap did not start in 20 seconds and the run ended without casting Home. Claude cast Home by command. The hull was undamaged. This led to the rule above.
- **Site B, first two trips.** One bent route covered 182.6 km in 65 seconds with two Leaps and a top speed of 6,887 m/s. The first trip left because of a Freighter Wreck at 29 km. The second mined 12 Fieldstone and left for hostiles within 30 km. Both escapes Leapt away and cast Home without damage.
- **Site B, third trip, complete.** The ship arrived in 66 seconds, mined for 5 minutes with the beam on rock in 51 of 51 readings, refined during and after mining, gained about 350.7 t of minerals and cast Home. It took 12 minutes 5 seconds. 31 Fieldstone were left unrefined.
- **Still slow.** The last 7 km took 137 seconds on normal thrust, because an object behind the planned stop cut the last Leap short. That check is changed, with fixture coverage only.

Fixture coverage only: staying after an escape, pressing Leap again, the escape from Fly to, short timed Leaps and aiming by collision shape. The stay rule was in force on the third trip, but the log does not show whether a hostile came between 15 and 30 km.

**Fourth Site B trip, observed · 25 December 2026.** The pilot started **Mine** from Continuity and Claude read the log during the run.
- **Flight, live.** Two Leaps covered 87.5 km in 45 seconds and stopped 4.2 km from the plan. A short Leap of 5.4 km stopped 0.2 km from its plan. Mining started 3 minutes 49 seconds into the run.
- **Mining, live.** The beam was on rock in 28 of 30 readings. The chunk count grew to 23 while cutting. The last scooping cleared everything in reach in 75 seconds. The ship was back at Home 58 seconds after that, with no hull damage.
- **Hostiles, live.** Drones appeared 27 km away about 3 minutes into the mining and more followed, seven in all. The nearest reading was 20.7 km. None attacked, and the trip carried on as the pilot's rule asks. The log had counted a Spawn Container as hostile. It no longer does.
- **Refining.** A batch of 25 takes about half a minute, so the fixed 5 minutes at Home ended with 132 Fieldstone, 12 Brimstone and a running batch left. Refining now goes on until nothing is left, stops after 2 minutes without progress and logs the ore still in cargo. That change has fixture coverage for the ore count only.

**Docking at the pub · 25 December 2026.** Claude docked the ship at The Rusty Thruster by command, aft clamp `[1000000661978, 0]` to roof clamp `[1000001838207, 0]`, on the first attempt.
- **Live, by command.** The turn of a first docking run showed which way the roof clamp faces. The ship then flew to 170 m straight above it and docked from there in about 37 seconds with at most 0.2° of tilt and no hull damage. The ship kept its own 9 sections, so nothing merged.
- **Dock at the pub, live.** The pilot docked with the button from about 600 m. The log shows the ship docked 75 seconds after the first docking order, with no failed run. About 30 of those went on a second line-up, although the ship was already straight above the clamp. The button now backs in directly when the ship is that close to the line, which only fixtures cover so far.
- **Limits.** The button uses only the docking lane. It ends with a message when the clamp is taken or offline, the run in is blocked or the hull is hit. An occupied clamp and the way around the pub from below have fixture coverage only. It does not make the escape Leap while lining up.
- **Undock.** By command, the ship undocked live and moved straight off to about 600 m, following the pilot's rule to leave the approach free. The pilot then used the **Undock** button live. It took 22 seconds and left the ship 556 m from the pub.
- **Cargo.** While docked at the clamp, Ghost Protocol refuses `put_in_storage`, `take_from_storage` and `list_storage` with `docked`, and `list_dock_hold` with `no_hold`. `get_assembly_panel` names the pub's cargo holds and two online DES modules without their contents. Undocked beside the pub, `list_storage` answers `not_a_storage`. Nothing was transferred. The pilot moves cargo in the game.

**Closer Fly to, full scooping and refining at Home · 25 December 2026.** After the third Site B trip the pilot saw that few ore chunks were picked up and that a finished batch of 25 Fieldstone was still in the processor. Claude collected it and refined the 31 left in cargo by command.
- **Short Leaps.** Up to 20 km, a Leap is timed from the live trials. It ends about 3 km before the chosen stopping distance and keeps 4 km from other structures. Longer Leaps keep 10 km.
- **Live.** Three such Leaps covered 8.0, 18.4 and 15.0 km and stopped 0.4, 2.0 and 0.9 km from their planned points. Return to Home from the pub took 36 seconds. Fly to from Home to 2 km from the pub took 78 seconds, 27 of them for the Leap and its stop.
- **Scooping.** Every chunk within 2.5 km is taken on its own, checked, and tried up to three times, during mining and for up to 2 minutes after it.
- **Refining.** A trip leaves right after scooping and refines the rest at Home until the processor is empty.
- **Hostiles.** The log records the nearest hostile within about 100 km every 10 seconds while mining. The pilot reported being scanned on the third trip. Nothing Straylight reads shows a scan.

**Escape from an attack · 25 December 2026.** The fixture results here came before the live escapes above. Hull damage or a hostile that is too close now makes training choose a clear line at least 60 degrees from every hostile, or 30 when nothing better is open, Leap for up to 20 seconds and cast Home without stopping. The Leap ends early when something shows within 40 km ahead or the pilot steers. Training switches the hull repairer on while the hull is damaged and off once it is whole, waiting up to 3 minutes at the end of a run. No attack has happened since, and letting go of the escape Leap when the pilot steers has no test yet.

**Circuit around the Home structures verified live · 25 December 2026.** The ship flew once around 19 structures in 9 hops, eight 5-second Leaps and one 1-second Leap, in 4 minutes 57 seconds. The nearest structure stayed 11.8 km away, measured from its centre to the straight line of each hop. The nose was within 0.13 degrees of the course before every Leap. An earlier run stopped after one hop because the check ahead failed with nothing near the line, most likely because the nose had swung off course, and it cast Home. Training now checks the nose separately and aims again up to twice. The re-aim has fixture coverage only. The approach and loop share the longer Leaps and the flip braking, but have not been flown live with them.

### Radar, threat warning and Flee

Built on 26 December 2026. Decisions are in [DECISIONS.md](DECISIONS.md), D-005 to D-017. Nothing here has been checked live, because the game was closed.

- **Threat warning.** Continuity shows who has the ship locked, who attacks it and how near hostiles are, with advice to stay or leave and an optional sound. It reads `list_targets`. The field names come from an [unofficial command reference](https://github.com/tylerstraub/eve-frontier-ghost-protocol), so confirm them live, and whether a drone's scan counts as a lock. Without an answer the warning uses distance alone.
- **Flee** interrupts any flight or mining, Leaps away, and casts Home only if something still follows. Without a Home in the system it casts to a planet or moon. Rust fixtures cover staying, Home and the bail-out.
- **Radar** opens from above, rotates by dragging or arrow keys, and has logarithmic rings with a linear switch.
- **Layout.** Cast, Training and Manual flight moved under Advanced, which opens by itself during training.

Headless Brave with a mocked game covered the layout, the warning, dragging and the offline view. Unit tests cover the radar geometry and the advice.

### Flight foundations

In-system cast clearance and hostile avoidance were added ahead of live ship calibration. The routing check applies to guided flight, stand-off, cast repositioning and Leap.

1. **Filter and pin nearby targets.** Implemented in the macOS preview. Filter asteroids, loot, NPCs, ships and assemblies. Pinned targets stay easy to find as ranges change and get map priority.
2. **Calibrate the ship.** The read-only recorder is ready for live runs. Measure normal acceleration and braking, flip alignment time and Leap performance in open space. Use the measured stopping distances to tune the guarded Fly to route and record the conditions for each run.
3. **Return to The Rusty Thruster.** Save the pub as a destination using its stable assembly ID. Guide the approach and offer a separate docking action using the verified ship aft and pub roof clamps.
4. **Mining and threat overview.** The offline auto-mining preview cuts a selected nearby asteroid, pauses hot beams, and scoops newly seen ore. It periodically checks the onboard processor, collects ready output into cargo, and can queue a matching single-input refine recipe using only quantities attributed to scoops from the active run. Fixtures cover quantity tracking when scooped ore merges into an existing stack and rejection of unrelated recipe inputs. Verify live ore identification, merged stacks, processor job responses, and cargo-full handling after the patch. Expand the overview with available cargo room.
   - **Detect enemies that scan us. Next, asked for by the pilot on 25 December 2026.** On the fourth Site B trip drones stood 20 to 31 km away and scanned the ship constantly without attacking. The pilot saw on the 2D map that the ship was inside their 30 km radius. Straylight logged their distance, but reacts only within 15 km or to hull damage, and shows no warning. First search the live catalog's commands and events for a scan, lock or threat signal and for the radius on the map. The game was closed when this was noted, so that search is still open. Without a signal, use the 30 km radius: warn in Continuity when a hostile is inside it, and agree with the pilot when to stay, move or leave.

### Parked

- **TA fuel alerts.** Revisit opt-in alerts based on the existing fuel endurance readings. The Low fuel filter remains available.
- **Pub DES pickup preview.** The manifest-gated localnet fixture is complete. Revisit unsigned Stillness simulation and docked guest verification before offering live pickup.

## Design brief

Keep the TA emblem and industrial identity. Pair icons with labels and distinguish requested power from granted power. Prefer verified EF artwork for items. Use text when a trustworthy icon is unavailable.

| Reference | What to examine |
| --- | --- |
| [EF-Map](https://ef-map.com/) | Structure selection, navigation and permissions |
| [RootFit](https://ef-map.com/rootfit/) | Module placement, fitting and section views |
| EVE Frontier client | Inventory, typography and item recognition |
| [EVE Vault](https://github.com/evefrontier/evevault) | Connection, review, approval and error recovery |
| [Pyfa](https://github.com/pyfa-org/Pyfa) | Dense technical statistics and comparisons |

The overview should answer three questions at a glance. Which structure am I viewing? How long will its fuel last? How much room is left? Include structure artwork, operational status and persistent sidebar navigation. Add inventory grid and list views, power switches with consumption and capacity bars, a status-aware schematic, verified portraits where available and transaction history with outcomes.

## Feature backlog

| Feature | Value | Estimated effort |
| --- | --- | --- |
| Character-based discovery | High | Low–medium |
| Multiple structures | High | Medium |
| Fuel depletion alerts (parked) | High | Low |
| Inventory search and filtering | High | Low |
| Inventory history | High | Medium |
| Structure activity log | High | Medium |
| Bulk power controls | Medium | Medium |
| Corporation-wide management | High | High |
| Safe-site list | Medium | Low |
| Fight or leave advice by enemy type | High | High |
| Pub access: everyone in, some blocked, no station control | High | High |
| Swap cargo with a separate storage unit near the pub | High | High |
| Take and post freight jobs through [Pelusium](https://www.pelusium.world/docs/introduction) | High | Medium |
| Corporation chat alerts and drafted replies (no send command found) | Medium | High |

### Other Straylight proposals

- **Fleet watch handoff.** Share a read-only summary of structure status, fuel estimates and operator notes with the next TORC shift.
- **Structure fitting planner.** Compare proposed module layouts, power draw and fuel endurance against the current fit before staging changes.
- **Cycle readiness report.** Identify saved structures, module IDs and access lists that still resolve when a new game cycle starts.

## The Rusty Thruster

*Cold beer. Hot engines. Bad decisions.*

These are visitor-facing concepts, subject to contract and game support.

After the four Continuity items, rework the visitor dApp around the bar. Make the welcome and drinks menu the default view, with DES inventory behind a secondary link. Keep docking and access instructions easy to find.

- **The Bar** — a curated drinks menu with house specials, descriptions, prices and availability. Keep complimentary drinks and paid orders clear on the menu. Start with a mock order review. Decide which currency to accept and how an order is fulfilled before enabling payment. Verify the supported transaction with unsigned simulation and mock signing, then test live settlement with explicit EVE Vault approval. Require docking for trades.
- **The Guestbook** — let visitors leave a short signed note using their character identity. Decide where entries live and give the operator a way to hide entries before opening public posting.
- **The Noticeboard** — post opening hours, events, specials and docking updates. Try a rotating drink of the week and a toast for visiting crews.
- **The Warehouse** — shared TORC inventory and donations.
- **The Exchange** — resource trades between riders.
- **The Fuel Station** — fuel purchases or swaps.
- **The Workshop** — manufacturing requests.

## Current implementation and verification

- Rust, Tauri 2 and Svelte 5 in `apps/ta`. Fuel calculations live in `crates/ta-core`. See the repository README for build instructions.
- The Rusty Thruster uses in-game ID `1000001838362`. Its two DES modules share a manifest. Show the scope of roster edits before signing.
- The owner confirmed the metadata rename through EVE Vault. On 23 December 2026, Stillness Sui returned `The Rusty Thruster` for entity `1000001838362` while the game client still showed the old name. Ghost Protocol's in-game `rename_structure` succeeded from the dock and a fresh client read showed `The Rusty Thruster` for the same assembly. The character holds the structure AccessCap. Borrow and return it atomically when needed.
- Roster edits, a headlight toggle and same-structure DES transfers passed unsigned simulations. Live signing and post-settlement verification for these operations remain unconfirmed.
- Ordinary cargo holds expose module information only. Moving their contents into DES requires a game-sponsored bridge. Revisit if a supported client integration becomes available.
- Five on-chain section records correspond to four visible exterior sections in the screenshot. The cached schematic is illustrative. Preserve user placements.


### Mining list and survey

Built on 26 December 2026, decisions D-025 to D-031. The survey records asteroids by site, and the game's map supplies belts and temperatures. Fixtures cover the belts, the filters, the chosen asteroid and the materials gained. The map and the sensor state were read from the running game. A trip started from the list, and recording at a site, still need a supervised live run. The first entries came from earlier trip logs: Flint at three sites, with five materials inferred from the cargo.

### Module switches

Built on 26 December 2026, decisions D-034 to D-039. The modules of each button were read from the running game. The Sensors button passed its first live check on 26 December 2026: the pilot switched all six on and off from Continuity, and the nearby list went from 0 to 33 objects while they were on. The other groups and the shield still need a live check.

### Radar groups and trip summary

Built on 26 December 2026, decisions D-040 to D-042. Fixture tests and screenshots cover both. The pilot tried the radar in the game with sensors on that day and approved it. The trip summary still needs a live check. The first supervised mining trip will show the summary with real figures.

### Freight tab

Built on 26 December 2026, decision D-043. It reads `api.pelusium.world` without a key. On that day the live list held no open jobs and four in total for Cycle 8. Headless Brave showed the live list at 1140 and 480 px.

### Pub access research

Checked on 26 December 2026 against the [Cycle 8 access reference](https://github.com/evefrontier/builder-scaffold/blob/main/docs/access.md) and Stillness. Nothing was signed.

- Docking can be open to everyone, or limited to a list of up to 1,000 characters. The game sends the docking request, so a rule of our own such as "everyone except" is not possible there.
- A contract that holds a guest list could let visitors add themselves and refuse blocked characters. This needs a small Move package.
- Trades from on-chain storage can carry a rule of our own, including a block list.
- The Tribe mates list is the pub's main list. It covers docking, cargo and module switches.
- Unsigned simulations with the owner's address passed for opening docking to everyone and for closing it again. The only event was a change of the docking rule. The type must be named with the upgraded core package, `0x229a…421f::docking::Dock`; the original package ID fails.

### Docking for everyone

Built on 26 December 2026, decision D-045. The Access tab opens and closes docking for everyone. The app's own transaction for opening passed an unsigned simulation on the live pub. On the same day the owner opened docking and cut the Tribe mates list to one pilot. A public read confirmed both. Docking by a pilot who is not on the list is untested. The visitor page says "Open to everyone" once the rule is set. The public copy on Netlify was updated on 26 December 2026 and matches the local build. Of the structures that ever attached the Tribe mates list, only The Rusty Thruster still uses it.

### Pub shop on a local chain

Built on 26 December 2026, decisions D-049 to D-054. `apps/ta/src/shop.mjs` puts offers on sale and builds a purchase that the buyer signs once. The payment contract in `apps/ta/contracts/shop` is CCP's example with a new package name. On a disposable local chain, purchases of all four products moved the exact goods and EVE. A docked pilot on no list could buy. Underpaying, taking more or other goods, skipping the payment, using a ship of someone else, buying undocked and buying at an old price were all refused, and no balance changed. See [the shop test](apps/ta/visitor/README.md#localnet-shop-test).

The contract is on Stillness. Opening the shop and a live purchase are still to do.

### Shop page and shop settings

Built on 26 December 2026, decisions D-054 to D-057. The visitor dApp has a Shop section, and TA has a Shop tab for prices, products and closing the shop. Buying needs a docked ship with on-chain storage.

- Checked with sample offers in headless Brave: the page at 1000 and 390 px, and the closed shop with live data. The TA tab was checked with the saved structure at 1140 and 480 px.
- Passed on the local chain on 26 December 2026: offers read back from the chain match, plus all purchases and refusals of the shop check. A purchase cost 0.006 to 0.03 SUI in fees, and opening the shop 0.04 SUI.
- One earlier run stopped at the C-Fuel purchase with `InsufficientGas`, on a chain with a leftover publish from an interrupted run. A clean rerun passed. The cause is not known, so watch for it in the first live purchase.
- Read on Stillness without signing: the shop's contract functions exist, and a simulated transfer with the live EVE coin passed.
- Not checked: approving a purchase or a price change in EVE Vault.

### Payment contract on Stillness

The owner published it on 26 December 2026 with EVE Vault, decision D-058: package `0x9a2bfee5952730061306d2107276627895b71457de82642f7505f695cdf99ded`, 1.05 SUI. The code on the chain is identical to the local build, and it is linked to version 2 of the core package.

Still to do: open the shop in TA, upload the visitor page and make a first live purchase.

### Second DES looks empty in game

Reported on 26 December 2026. The game shows no items in DES `1000001899728`, but counts the used space. The chain holds 15 Cast Torches there, in three stacks of 5. Both DES are online and have the same settings on the chain, so the cause is probably in the game client. Removing a DES deletes its contents, so check on the chain that it is empty first.

### Pub shop research

Checked on 26 December 2026, decisions D-049 and D-050. Nothing was built or signed.

- Step 4 of the [official trading post](https://github.com/evefrontier/builder-scaffold/blob/main/examples/trading-post/TUTORIAL.md#step-4-shop) sells 2 kg of fuel for 20 EVE. It needs one small payment contract, one action per product and cargo rules for those actions only. It is documented for a local network.
- The buyer must be docked, and the buyer's ship needs on-chain storage of its own. An ordinary cargo hold cannot receive goods from a contract.
- Products: Homeostatic Inoculation `95339`, Thermal Salve `95340`, Psyche Inoculation `95341`. Neither pub bay held any on that day.
- Still unknown: how many visitors have on-chain storage on their ship, and whether these three products can be moved into a DES.

### Top tabs and start screen

Built on 26 December 2026, decisions D-020 to D-022. Headless Brave with a mocked desktop API covered the start screen, the saved structure at 1140 and 480 px, and the Account menu. The structure picker with several structures and the wallet flow in Brave still need a check.

### Storage redesign

The Storage tab now has container targets, list and grid views, a collapsible inspector, multi-selection and a right-click menu. Dragging opens quantity review. A two-stack transfer passed unsigned simulation with a mock wallet. Desktop startup refreshes the bundled structure and caches the last successful read. The pub artwork is local and keyed to the structure ID.

Captain’s Overview opens after fleet selection. Activity reads successful structure events in pages of 20 transactions, inspecting the first 20 events per transaction. Sender addresses identify signing wallets. Cargo presentation rounds to two decimals while transfer inputs preserve base-unit precision.

### Fleet startup

TA launches into a skippable boot sequence, then offers an account chooser before loading the fleet. Desktop offers the last selected public wallet or the wallet from its local snapshot. Users can replace that address, open a saved structure, look up a structure by ID, or launch Continuity from the first screen. Brave can use a public wallet for discovery or connect an eligible EVE Vault account. Both follow direct and character-held AccessCaps on Stillness. An explicit structure link opens its requested tab directly. Fleet discovery is read-only and signing still checks current ownership.

### Engineering and fleet profiles

Power & fuel stages per-module requests and Standby, Industrial or Full operation presets. Review in Brave before EVE Vault signing. Mixed off/on requests passed unsigned Sui simulation. Projected endurance assumes rated demand and constant efficiency. Profiles, favourites, artwork and fuel-rate samples stay local to each app or browser origin. TA retains up to 180 sampled estimates per structure, at least one minute apart. The 5.6-second startup remains skippable.

Power & fuel uses section-based module tiles. Switches stage desired requests, the vertical meter shows granted power, and the footer shows rated demand. Brave preview verified click, Space and narrow layout with The Rusty Thruster. No live changes were submitted.

Engineering replaces Power & fuel and Components. The expandable installed inventory retains grouped counts and non-grid equipment. Legacy tab 3 opens this inventory. Storage defaults to tiles and retains the list option. Brave checks confirmed two-stack selection survives view changes.

### Engineering handoff and fleet recovery

Engineering drafts survive tab changes and refresh within the running app. Desktop opens Brave with the structure and module requests in the URL fragment. Brave checks the draft against the latest structure and requires a separate review and EVE Vault approval. The Rusty Thruster headlight handoff passed unsigned Sui simulation and reached mock signing.

Fleet keeps the last complete scan per public wallet on the current app or browser origin. Saved readings show their timestamp during scans and after failures. Partial scans never replace the cache. Low fuel only filters for empty online bays and estimates of 24 hours or less, with the most urgent first. Checked a failed scan and reload in Brave with the desktop API mocked.

### Console typography and logout

Oxanium gives the brand, headings, navigation and headline metrics an angular sci-fi look. The bundled variable font loads offline in both desktop and Brave. Avenir Next handles body copy and controls. Public identifiers and dense technical labels retain monospace.

The console uses dark brown panels, amber accents and muted green status indicators. Log out returns to the account chooser and retains the last selected public wallet address on the app or browser origin. Brave asks EVE Vault to disconnect when supported. A 365 px headless Brave fixture covered desktop wallet selection and validation, reload, logout, choosing a testnet account from a mock vault and reconnecting to the remembered account.

### The Rusty Thruster visitor access and bar

Visitors can connect EVE Vault to resolve their Stillness characters and check them against the live manifest. The pub's free bar menu is local to the page and separate from DES stock. Four unsigned simulations (deposit and withdrawal on both bays) using a listed rider's public address reached the game bridge's sponsor check and failed with `EUnauthorizedSponsor`. Signed and sponsored transactions remain untested.

The Rusty Thruster's structure view in Straylight now opens the visitor dApp in Brave. The page uses the console typography and warmer palette, with direct links to inventory, docking and access, and the bar. A failed bay refresh preserves its last retrieved balances with their own timestamp. A 390 px Brave preview loaded both live bays. Fixture checks covered inventory filtering, partial and offline refreshes, and a mock bar order.

The [public visitor dApp](https://the-rusty-thruster.netlify.app/) is deployed on Netlify. Brave loaded both live DES bays and detected EVE Vault on the public URL. A wallet connection on that origin still needs verification.

After the owner entered the dApp URL in the DES interface, a public Stillness read verified it in the pub assembly's Metadata component. The current policy requires a character list. What a docked non-owner sees in the game client, including where the URL appears and whether the client opens it automatically, still needs a rider-side test.

[Cycle 8 public sponsorship](https://github.com/evefrontier/builder-documentation/blob/3a6f4ecf09b19b8edcc21bda162e6f365e82ae46/cycle/8/tools/interfacing-with-the-eve-frontier-world.md#L71-L84) covers metadata, power grids and manifests. The published wallet allowlist excludes the game cargo bridge in both directions. [Fenris's trading-post example](https://github.com/evefrontier/builder-documentation/blob/3a6f4ecf09b19b8edcc21bda162e6f365e82ae46/cycle/8/smart-contracts/tutorial-trading-post.md#L37-L43) is a separate option for already on-chain stock and docked players. Client-free game cargo transfers on the visitor page remain unverified.

### Manifest-gated DES pickup on localnet

A pub owner action with an exact type, variant and quantity used the pub's native character manifest and the rider's ship AccessCap. On Fenris's pinned local Sui snapshot, an unsigned simulation passed for a listed, docked rider. Unsigned checks refused an unlisted rider, a removed rider, an undocked rider, excess quantity and mismatched type or variant. A local transaction with disposable fixture accounts moved exactly 1 kg of synthetic fuel between the two DES bays with no EVE payment. Balance checks confirmed that rejected attempts changed neither inventory. The action allows repeat pickups while stock lasts.

The public visitor dApp remains read-only. Stillness action setup, EVE Vault review, capacity rejection and live settlement remain unverified. See [the localnet pickup fixture](apps/ta/visitor/README.md#localnet-pickup-test).

### Ghost Protocol for docked visitors

The Rusty Thruster requires riders to dock before trading. Keep the public stock and character-list views available before arrival. On 23 December 2026, the pilot approved the Straylight pairing without wallet access. The macOS Stillness client returned the live Ghost Protocol 1.0.0+495 catalog, and the configured Codex MCP server listed its tools.

Ghost Protocol successfully docked the pilot at the pub when requested, then verified a second dock with the ship's aft clamp and the pub's roof clamp explicitly selected. The Assembly Panel matched the pub's creation ID `1000001838362`, confirmed the dock and reported both DES modules online. The catalog exposes dock and assembly status, with no explicit DES inventory or transfer commands. Generic storage reads rejected the module IDs before docking and required undocking after the clamp seated. Guest visibility and live transfers remain unverified. See [macOS setup and test notes](apps/ta/visitor/README.md#ghost-protocol-testing-on-macos).

### Continuity flight overlay

The disconnected overlay offers to open the EVE Frontier launcher, check the connection, or request pairing when Ghost Protocol reports that Straylight is unpaired. The shared desktop integration uses the client’s bundled Ghost Protocol CLI. Pairing from the overlay requests observe, nav and ship access and requires approval in the game. The macOS Stillness installation is the only one supported.

The macOS desktop preview opens an always-on-top flight window using the existing Straylight pairing. It shows live speed, throttle and ship state, and submits explicitly selected nearby destinations to Ghost Protocol with a stopping distance. Manual throttle and Stop are available when the game state permits. The live client answered read-only telemetry and destination calls. Mock UI checks verified the exact destination ID and command parameters, docked gating, refusals and disconnected state. Live orders from the overlay and visibility above the game's fullscreen Space remain unverified.

Continuity reads the fitted Leap's status from the live ability list. The pilot can request a two-second forward pulse after guided flight ends. The overlay asks the game to release Leap even if the activation reply fails, and offers a manual release when Leap is active. The ship's Leap and two boosters were online in a live read. Pulse sequencing and the guided-flight guard are covered by mocked commands. Live Leap activation remains unverified.

Fly to can stage a brief Leap on a long, clear leg, then turn against the measured velocity to brake. A second pulse is conditional on retrograde alignment, speed, drive readiness and clearance. Ghost Protocol resumes the standard approach for the final stop. Stop cancels later stages, and a short or obstructed leg keeps normal thrust. Automated sequencing and cancellation are checked with mocked telemetry. The clearance and braking thresholds have yet to be calibrated in live flight.

Continuity now has a live nearby list and top-down X/Z map. It plots the selected object, its estimated surface stand-off point, and the current flight or braking waypoint. Default gaps are 2 km for asteroids and loot, 30 km for identified NPCs and threats, and 500 m for other objects. The map samples up to 24 bearings per refresh and prioritizes the selected and active targets. Outside the gap, Fly to sends a target-relative approach. Inside it, the app calculates an outward world-space waypoint. Geometry and flight orders are covered by fixtures. The EVE client was offline during map verification.

The nearby list adds category filters and pins. Pins with a stable item ID survive reloads and follow the target when its local ball ID changes. Pinned contacts get bearing priority after the selected target and active route. A 347 px Brave fixture with mocked Ghost Protocol verified filtering, retention outside scan range, pin recovery with a new ball ID and map selection. Live contact classification remains to be verified.

The map uses green dots for owned structures, blue for other assemblies, grey for asteroids and red for NPCs and threats. A live Ghost Protocol ownership scan identified The Rusty Thruster as the pilot’s structure among the nearby assemblies.

Continuity opens in a slightly larger window with a taller nearby map that adapts to the available window height.

Each radar ring now shows its distance in kilometres.

Nearby scans request a 500 km range within the client’s 100-object limit. A live Ghost Protocol read returned Flint at about 192 km with the wider scan. The map shows NPCs within 7.5 km of a group’s first contact as a single numbered dot. Individual contacts remain available in the nearby list and for flight avoidance.

The Flight calibration panel under Manual flight captures position, velocity, speed, heading, throttle and Leap state during named test maneuvers and provides copyable JSON. Mocked Ghost Protocol verified that the recorder starts and stops, retains samples on connection loss and sends only telemetry requests. Ghost Protocol listed no connected character during verification. The ship's live measurements and threshold tuning are pending.

In-system cast preparation plots a selected site, checks the local 50 km lane and can fly to a sideways waypoint before replotting. Charging starts in the game at the pilot's request. Guided routes scan for identified hostile contacts, try a detour around their 30 km buffer, and can request Stop if the active path becomes unsafe. Fixture tests cover a blocked plot, lateral movement away from an enemy and a fresh plot from the new position, plus a hostile that crosses the active flight path. Live casting and avoidance still need a connected-client check.

During the live Flint approach, Continuity rejected the initial route when drones covered the normal arrival point. A separate two-second Leap test on a checked heading confirmed activation and release on the ship. Telemetry read 1,802 m/s while held and 2,918 m/s just after release, compared with a 78 m/s normal top speed. A landscape cloud blocked the original heading. The live client also returned an explanatory suffix after `leap engaged`. The resumption check now accepts that form and its regression fixture uses the observed message. These are individual observations on the current fit.

For the next flight iteration, use the target bearing and measured ship velocity to plan one longer Leap along a cleared leg. Calculate the flip point from closing speed, turn time and measured braking distance. Check retrograde alignment and clearance before the braking Leap, then verify the final gap. The short-burst Flint approach took too long. The game reported pilot takeover at the end of the guarded approach. The last reading was 3.2 km from Flint and the 2 km stop was not verified.

A follow-up open-space run started 318 m from The Rusty Thruster with the ship nearly stationary. The initial heading had a hull 354 m away, so the trial used the clear opposite heading. A three-second Leap hold measured 3,466 m/s on release and roughly 10 km of outbound travel by that reading. The flip reached retrograde in 6.7 seconds at 692 m/s outward. Outward speed dropped to 412 m/s during the braking clearance check, so the trial skipped the reverse Leap and used Stop. The ship settled to below 1 m/s at about 25.5 km from the pub. Use the speed at retrograde alignment and the measured travel through the turn when tuning the next run.

A subsequent assembly approach engaged Leap as soon as the ship was aligned and clearance checks completed. The Ctrl brake input reduced speed from about 2,800 m/s to 79 m/s in about seven seconds. The pilot reported a bump with a friendly assembly. The second leg was canceled and Stop was issued. Calibrate distance traveled through braking in open space before repeating close assembly approaches, and reserve room for nearby hulls as well as the destination.

Three live open-space trials on the ship with two online Leap Twin Boosters measured 8.1 km, 11.0 km and 13.6 km from release to below 1 m/s at release speeds of 1,837, 2,441 and 2,950 m/s. Fly to now chooses the longest tested hold that fits the leg on this fit. Its clearance budget includes measured outbound and braking travel, 25% extra, two seconds at release speed and 2 km additional allowance. The boost-and-brake phase also reserves the greater of 5 km or the requested gap at the destination. Ctrl braking releases before normal guided arrival. The open-space measurements are live. Automatic execution near assemblies remains unverified.

Typical asteroid approaches start 50–100 km out, with occasional legs of 150–200 km. The pilot also uses an immediate Leap press and release for short approaches, including moving from 6 km to a 2 km standoff. Measure the shortest game-side press and release separately from longer holds, including command latency and full braking distance. Calibrate longer holds in open space before using them on long asteroid approaches.

The calibrated Fly to routine passed a live approach to friendly Assembly #AY-KWGD with a 20 km gap. From 51.2 km out it engaged Leap, applied Ctrl at about 1,814 m/s, and resumed normal thrust at 37.7 km. Ghost Protocol reported arrival at 19,999.9 m with zero throttle and effectively zero speed.

Open-space follow-up on the ship measured both ends of the Leap range. A zero-dwell tap reached 336 m/s at the post-release sample and traveled 863 m from that sample to below 1 m/s, or about 1.29 km total. A nominal ten-second hold reached 4,863 m/s at the post-release sample and traveled 21.48 km farther before stopping, or 76.73 km total. Activation and release confirmations were 11.8 seconds apart on the long trial. Fly to now selects these profiles for asteroids on the calibrated fit, budgets command delay, and releases a long burst early if the remaining range or rolling 50 km hull scan calls for braking. It finishes at the requested gap on normal thrust. The profile selection has offline test coverage and the new asteroid approaches still need live verification.

Additional open-space trials from rest measured release speed and release-to-stop distance of 1,409 m/s and 5.48 km at 0.5 seconds, 1,359 m/s and 5.08 km at 1 second, and 2,344 m/s and 9.53 km at 2 seconds. Fly to now includes these holds and interpolates braking distance by measured speed during longer burns. The one-second hold uses at least the half-second trial's travel budget because the shorter run traveled farther. A separate flip trial reached 4,427 m/s at outbound release, 934 m/s outward when retrograde aligned after 6.4 seconds, and 622 m/s at the final clearance check. The reverse pulse was withheld because there was too little speed left to justify it. Ctrl remains the automatic asteroid brake.

Two nominal ten-second flip trials reached 5,371 and 5,467 m/s at outbound release. Both retained about 1,135 m/s outward after roughly 6.5 seconds of rotation. The first run withheld the reverse pulse at 879 m/s. In the repeat an immediate press and release of reverse Leap overshot zero, with about 388 m/s back along the original path at the next sample. Stop settled the ship. The reverse pulse has not been added to the automatic asteroid approach.
