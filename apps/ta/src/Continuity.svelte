<script>
  import { invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import Emblem from './Emblem.svelte'
  import FlightCalibration from './FlightCalibration.svelte'
  import GhostProtocolSetup from './GhostProtocolSetup.svelte'
  import MiningPanel from './MiningPanel.svelte'
  import ModulePanel from './ModulePanel.svelte'
  import NavigationMap from './NavigationMap.svelte'
  import TrainingPanel from './TrainingPanel.svelte'
  import { assessThreat } from './threat.mjs'
  import { defaultGap, fillBearings, targetKind, targetPinKey } from './navigation-map.mjs'

  const number = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 })
  const label = (object) => object.name?.trim() || object.type_name || 'Nearby object'
  const range = (metres) => !Number.isFinite(metres) ? '—' : metres < 1000
    ? number.format(metres) + ' m'
    : number.format(metres / 1000) + ' km'
  const speed = (value) => Number.isFinite(value) ? number.format(value) + ' m/s' : '—'
  const throttleLabel = (value) => Number.isFinite(value) ? Math.round(value * 100) + '%' : '—'
  const savedPinsKey = 'straylight.continuity.target-pins'
  const filters = [
    ['all', 'All'], ['Asteroid', 'Asteroids'], ['Loot', 'Loot'], ['NPC / threat', 'NPCs'],
    ['Ship / player', 'Ships / players'], ['Assembly', 'Assemblies'], ['pinned', 'Pinned'],
  ]

  let live = $state.raw(null)
  let connectionError = $state('')
  let destinations = $state.raw([])
  let destinationError = $state('')
  let scanning
  const places = new Map()
  let refreshing = $state(false)
  let truncated = $state(false)
  let scanRange = $state(null)
  let scannedAt = $state('')
  let selected = $state('')
  let query = $state('')
  let filter = $state('all')
  let pins = $state.raw(new Map())
  let distance = $state(500)
  let throttle = $state(25)
  let busy = $state(false)
  let stopping = $state(false)
  let message = $state('')
  let commandError = $state('')
  let castSites = $state.raw(null)
  let castSite = $state('')
  let castLoading = $state(false)
  let castError = $state('')
  let settingHome = $state(false)
  let confirmHome = $state(false)
  let training = $state(false)
  let tripReport = $state.raw(null)
  let fleeing = $state(false)
  let advanced = $state(false)
  let connected = $state(false)
  let sound = $state(false)
  let audio
  let alarmed = 0
  let statusRequest
  let commandVersion = 0

  const occupied = $derived(busy || stopping || fleeing)
  const ship = $derived(live?.ship)
  const leap = $derived(live?.leap)
  const home = $derived(live?.home)
  const docked = $derived(live?.dock.docked === true)
  const docking = $derived(live?.dock.docking_mode === true)
  const inFlight = $derived(!!ship?.in_space && !docked && !ship.berthed)
  const canMove = $derived(inFlight && !training && !docking && ship.max_speed > 0 && !ship.warp_phase && !leap?.active)
  const guiding = $derived(!!live?.guided?.flight)
  const selectedObject = $derived(destinations.find((object) => object.ball_id === selected))
  const activeRoute = $derived(live?.route && (
    live.flight_phase || (live.guided?.flight === 'fly_to' &&
      (String(live.guided.target) === live.route.target ||
        ((live.route.waypoint || live.route.braking_waypoint) && (live.guided.target == null || String(live.guided.target) === '0'))))
  ) ? live.route : null)
  const pinnedTargets = $derived(destinations.filter((object) => pins.has(targetPinKey(object))))
  const pinnedIds = $derived(new Set(pinnedTargets.map((object) => object.ball_id)))
  const nearbyKeys = $derived(new Set(pinnedTargets.map(targetPinKey)))
  const threat = $derived(assessThreat(live?.threats,
    destinations.filter((object) => targetKind(object) === 'NPC / threat'), live?.sensors))
  const search = $derived(query.trim().toLowerCase())
  const hasText = (values, term) => values.some(
    (value) => String(value ?? '').toLowerCase().includes(term),
  )
  const matches = $derived(destinations.filter((object) => (
    (filter === 'all' || (filter === 'pinned' ? pinnedIds.has(object.ball_id) : targetKind(object) === filter)) &&
    hasText([label(object), object.type_name, object.item_id], search)
  )).sort((a, b) => Number(pinnedIds.has(b.ball_id)) - Number(pinnedIds.has(a.ball_id))))
  const missingPins = $derived(filter === 'pinned' ? [...pins].filter(([key, name]) =>
    !nearbyKeys.has(key) && hasText([name, key.slice(5)], search),
  ) : [])

  function updatePin(key, name) {
    const updated = new Map(pins)
    if (updated.has(key)) updated.delete(key)
    else updated.set(key, name)
    pins = updated
    try {
      localStorage.setItem(savedPinsKey, JSON.stringify([...pins].filter(([id]) => id.startsWith('item:'))))
    } catch { /* Pins are still usable for this window. */ }
  }

  function readStatus() {
    statusRequest ??= invoke('continuity_status')
      .then((reading) => {
        live = reading
        connected = true
        connectionError = ''
      })
      .catch((error) => {
        live = null
        connectionError = String(error)
        // Local ball IDs belong to the current connection.
        places.clear()
        pins = new Map([...pins].filter(([key]) => key.startsWith('item:')))
      })
      .finally(() => { statusRequest = undefined })
    return statusRequest
  }

  /** For after a change: a reading already on its way may still show the old state. */
  async function readStatusAgain() {
    await statusRequest
    await readStatus()
  }

  // Automatic scans stay silent. Only the button shows that it is working.
  function refreshDestinations() {
    scanning ??= scanDestinations().finally(() => { scanning = undefined })
    return scanning
  }

  async function refreshNow() {
    refreshing = true
    await refreshDestinations()
    refreshing = false
  }

  async function scanDestinations() {
    try {
      if (!live) return
      // A few places go to structures that have no known position yet.
      const unplaced = destinations.filter((object) => targetKind(object) === 'Assembly' && !places.has(object.ball_id))
        .slice(0, 12).map((object) => object.ball_id)
      const priority = [...new Set([selected, activeRoute?.target, ...pinnedIds, ...unplaced].filter(Boolean))].slice(0, 24)
      const reading = await invoke('continuity_destinations', { priority })
      if (!live) return
      destinations = fillBearings(reading.objects, places, ship?.position)
        .filter((object) => object.ball_id !== String(ship?.ball_id ?? ''))
        .sort((a, b) => a.distance - b.distance)
      const scannedKeys = new Set(destinations.map(targetPinKey))
      if ([...pins.keys()].some((key) => key.startsWith('ball:') && !scannedKeys.has(key))) {
        pins = new Map([...pins].filter(([key]) => key.startsWith('item:') || scannedKeys.has(key)))
      }
      truncated = reading.truncated
      scanRange = reading.distance
      scannedAt = new Date().toLocaleTimeString()
      destinationError = ''
      if (!destinations.some((object) => object.ball_id === selected)) selected = ''
    } catch (error) {
      destinationError = String(error)
    }
  }

  function selectTarget(id) {
    const target = destinations.find((object) => object.ball_id === id)
    if (!target || selected === id) return
    selected = id
    distance = defaultGap(target)
    if (!target.bearing) void refreshDestinations()
  }

  async function control(action, sent) {
    if (occupied) return
    const version = ++commandVersion
    busy = true
    commandError = ''
    message = ''
    try {
      const result = await invoke('continuity_control', { action })
      if (version === commandVersion) message = typeof sent === 'function' ? sent(result) : sent
    } catch (error) {
      if (version === commandVersion) commandError = String(error)
    } finally {
      await readStatus()
      busy = false
    }
  }

  async function stopShip() {
    if (stopping) return
    commandVersion++
    stopping = true
    commandError = ''
    message = ''
    try {
      const result = await invoke('continuity_control', { action: { kind: 'stop' } })
      message = result?.cast === 'cancelled'
        ? 'Stop command sent. The prepared cast was cancelled.'
        : result?.cast === 'underway'
          ? 'Stop command sent. The cast has already departed and cannot be cancelled.'
          : 'Stop command sent.'
    } catch (error) {
      commandError = String(error)
    } finally {
      await readStatus()
      stopping = false
    }
  }

  async function flee() {
    if (fleeing) return
    const version = ++commandVersion
    fleeing = true
    commandError = ''
    message = ''
    try {
      const result = await invoke('continuity_control', { action: { kind: 'flee' } })
      if (version === commandVersion) message = result.text
    } catch (error) {
      if (version === commandVersion) commandError = String(error)
    } finally {
      await readStatus()
      fleeing = false
    }
  }

  function beep(times) {
    if (!audio) return
    for (let i = 0; i < times; i++) {
      const start = audio.currentTime + i * .22
      const tone = audio.createOscillator()
      const volume = audio.createGain()
      tone.frequency.value = times > 1 ? 880 : 620
      volume.gain.setValueAtTime(.12, start)
      volume.gain.exponentialRampToValueAtTime(.001, start + .18)
      tone.connect(volume).connect(audio.destination)
      tone.start(start)
      tone.stop(start + .2)
    }
  }

  // The window may only play sound after a click, so each session starts silent.
  function toggleSound() {
    sound = !sound
    if (!sound) return
    audio ??= new AudioContext()
    void audio.resume()
    beep(1)
  }

  // Sounds once when danger rises, not on every reading.
  $effect(() => {
    const level = live ? threat.level : alarmed
    if (sound && level > alarmed) beep(level === 2 ? 3 : 1)
    alarmed = level
  })

  function fly() {
    if (!selectedObject || !canMove || !(distance >= 1)) return
    const target = selectedObject
    return control(
      { kind: 'fly', ball_id: target.ball_id, distance },
      (result) => {
        if (result.cancelled) return 'Fly to was stopped.'
        if (result.leap && !result.resumed) return 'Leap released. Guided flight did not resume.'
        const hops = result.hops ? `${result.hops} Leap${result.hops === 1 ? '' : 's'}` : ''
        const reason = result.note?.replace(/\.$/, '')
        const method = hops || reason ? [hops, reason].filter(Boolean).join(' · ') : result.offset ? 'Stand-off waypoint' : result.ctrl_brake ? 'Leap and Ctrl brake' : result.brake_leap ? 'Leap and flip-and-brake' : result.leap ? 'Leap boost' : 'Standard approach'
        return method + ' · ' + label(target) + '.'
      },
    )
  }

  function dockAtPub() {
    if (!canMove || guiding) return
    return control({ kind: 'dock' }, 'Docked at The Rusty Thruster, latch to latch.')
  }

  function undock() {
    if (!docked) return
    return control({ kind: 'undock' }, 'Undocked and clear of the latch.')
  }

  async function loadCastSites() {
    castLoading = true
    castError = ''
    try {
      castSites = await invoke('continuity_cast_targets')
      if (!castSites.some((site) => site.id === castSite)) castSite = ''
    } catch (error) {
      castError = String(error)
    } finally {
      castLoading = false
    }
  }

  async function setHome() {
    if (home?.state !== 'unset' && !confirmHome) {
      confirmHome = true
      return
    }
    confirmHome = false
    settingHome = true
    commandError = ''
    message = ''
    try {
      await invoke('continuity_set_home')
      message = 'Home saved at this spot.'
    } catch (error) {
      commandError = String(error)
    } finally {
      await readStatus()
      settingHome = false
    }
  }

  function prepareCast(action) {
    return control(action, (result) => {
      if (result.arrival) return result.arrival.outcome === 'arrived'
        ? result.arrival.text || 'Cast landed.'
        : 'Cast ended away from its aim · ' + (result.arrival.text || result.arrival.outcome)
      if (result.quote?.castable === false) return result.quote.why_not || 'The game reports that this cast is unavailable.'
      if (result.quote?.break_warning || result.quote?.warning) return 'Local aim clear. Review the partial-cast warning in-game.'
      return result.moved
        ? 'Repositioned and replotted. Local aim is clear. Review and cast in-game.'
        : 'Local aim is clear. Review and cast in-game.'
    })
  }

  async function refresh() {
    await readStatus()
    if (live) await refreshDestinations()
  }

  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(savedPinsKey) ?? '[]')
      if (Array.isArray(saved)) pins = new Map(saved.filter((entry) =>
        Array.isArray(entry) && /^item:\d+$/.test(entry[0]) && typeof entry[1] === 'string',
      ))
    } catch { /* Continue without saved pins. */ }
    void refresh()
    const timer = setInterval(refresh, 3000)
    return () => clearInterval(timer)
  })
</script>

<div class={['glow', { danger: live && threat.level === 2 }]} aria-hidden="true"></div>
<main class="flight">
  <header>
    <Emblem width={34} />
    <div class="title">
      <h1>Continuity</h1>
      <p>{ship?.ship_name || 'Flight control'}{live?.character ? ' · ' + live.character : ''}</p>
    </div>
    <span class={['connection', { linked: live }]}>{live ? 'LINKED' : 'GHOST PROTOCOL'}</span>
  </header>

  {#if connectionError}
    <GhostProtocolSetup error={connectionError} onretry={refresh} />
  {/if}

  {#if connected}
  <div class={['threat', 'level-' + (live ? threat.level : 0)]}>
    <div role="status"><strong>{live ? threat.title : 'Connection lost'}</strong><span>{live ? threat.text : 'Threats are unknown.'}</span></div>
    <button aria-pressed={sound} onclick={toggleSound}>Sound {sound ? 'on' : 'off'}</button>
  </div>

  <div class="readouts" aria-label="Ship telemetry">
    <div><small>Speed</small><strong>{speed(ship?.speed)}</strong></div>
    <div><small>Throttle</small><strong>{throttleLabel(ship?.speed_fraction)}</strong></div>
    <div><small>State</small><strong>{docked ? 'Docked' : docking ? 'Docking' : ship?.berthed ? 'Berthed' : ship?.mode_name || '—'}</strong></div>
  </div>

  {#if live}<ModulePanel modules={live.modules} locked={training || guiding || !!live.flight_phase} onchange={readStatusAgain} />{/if}

  <section aria-label="Nearby map">
    <NavigationMap
      objects={destinations}
      selection={selected}
      gap={distance}
      route={activeRoute}
      {ship}
      {pinnedIds}
      forward={live?.forward}
      onselect={selectTarget}
    />
  </section>

  <section aria-labelledby="destinations-heading">
    <div class="section-head">
      <h2 id="destinations-heading">Nearby targets</h2>
      <button onclick={refreshNow} disabled={refreshing || !live}>Refresh</button>
    </div>
    {#if !live || destinationError}<p class="hint">Last read {scannedAt || 'never'}</p>{/if}
    <div class="filters">
      <select aria-label="Target filter" bind:value={filter}>
        {#each filters as [value, name] (value)}<option {value}>{name}</option>{/each}
      </select>
      <input aria-label="Search by name, type or item ID" placeholder="Search" type="search" bind:value={query} />
    </div>
    {#if matches.length || missingPins.length}
      <ul class="targets" aria-label="Nearby objects">
        {#each matches as object (object.ball_id)}
          <li>
            <button
              class="target"
              aria-pressed={selected === object.ball_id}
              disabled={!live}
              onclick={() => selectTarget(object.ball_id)}
            >
              <span>{label(object)}<small>{targetKind(object) === 'Assembly' && object.owned === true
                ? 'Your structure'
                : targetKind(object) === 'Object' ? object.type_name : targetKind(object)}</small></span>
              <b>{range(object.distance)}</b>
            </button>
            <button class="pin" aria-label={'Pin ' + label(object)} aria-pressed={pinnedIds.has(object.ball_id)}
              onclick={() => updatePin(targetPinKey(object), label(object))}
            ><span aria-hidden="true">{pinnedIds.has(object.ball_id) ? '★' : '☆'}</span></button>
          </li>
        {/each}
        {#each missingPins as [key, name] (key)}
          <li>
            <div class="target missing"><span>{name}<small>Outside the latest scan</small></span></div>
            <button class="pin" aria-label={'Pin ' + name} aria-pressed="true" onclick={() => updatePin(key, name)}>
              <span aria-hidden="true">★</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if destinationError}
      <p class="feedback" role="alert">{destinationError}</p>
    {:else if !matches.length && !missingPins.length}
      <p class="hint">{filter === 'pinned' && !pins.size ? 'Star a nearby target to pin it.' : live
        ? query || filter !== 'all' ? 'No targets match this filter.' : scannedAt ? 'Nothing nearby.' : 'Scanning…'
        : 'Connect Ghost Protocol to scan nearby targets.'}</p>
    {:else if truncated}
      <p class="hint">Ghost Protocol returned the nearest available objects.</p>
    {/if}
    {#if selectedObject}
      <p class="hint">Selected · {label(selectedObject)}{selectedObject.bearing ? '' : ' · bearing pending'}</p>
    {/if}
    <div class="controls">
      <label>Stop distance (m) <input aria-label="Stop distance in metres" type="number" min="1" step="1" bind:value={distance} /></label>
      <button class="primary" onclick={fly} disabled={occupied || !canMove || !selectedObject || !(distance >= 1)}>Fly to</button>
    </div>
  </section>

  <section aria-labelledby="home-heading">
    <h2 id="home-heading">Home</h2>
    <p class="hint">{!home
      ? 'Connect Ghost Protocol to check Home.'
      : home.state === 'unset'
        ? 'Home is unset. Stop in clear space near your structure, then set it.'
        : home.state === 'unreadable'
          ? home.error
          : (home.landmark
              ? 'Clear point ' + range(home.landmark.distance) + ' from ' + home.landmark.name
              : 'Clear point in open space') + ' · ' + (home.state === 'elsewhere'
              ? 'In a different system'
              : home.state === 'unresolved'
                ? 'Range unavailable'
                : home.state === 'here' ? 'You are here' : range(home.distance) + ' away')}</p>
    <div class="controls">
      <button class="primary" onclick={() => prepareCast({ kind: 'cast_home' })}
        disabled={occupied || settingHome || !canMove || guiding || home?.state !== 'ready'}>Return to Home</button>
      <button onclick={dockAtPub} disabled={occupied || settingHome || !canMove || guiding}>Dock at the pub</button>
      <button onclick={undock} disabled={occupied || !docked || training}>Undock</button>
      <button onclick={setHome} disabled={occupied || settingHome || !inFlight || training || guiding}>
        {confirmHome ? 'Replace saved Home' : home?.state === 'unset' ? 'Set Home here' : 'Move Home here'}
      </button>
      {#if confirmHome}<button onclick={() => { confirmHome = false }}>Keep current Home</button>{/if}
    </div>
  </section>

  <MiningPanel target={selectedObject} available={inFlight && !training && !occupied && !guiding && !leap?.active}
    canTravel={canMove && !occupied && !guiding} homeReady={home?.state === 'here'} live={!!live} {training}
    trip={training ? null : tripReport} />

  <details class="advanced" bind:open={() => advanced || training, (open) => { advanced = open }}>
    <summary>Advanced <small>Cast · Training · Manual flight</small></summary>
  <section aria-labelledby="cast-heading">
    <div class="section-head">
      <h2 id="cast-heading">In-system cast</h2>
      <button onclick={loadCastSites} disabled={castLoading || !inFlight}>Load cast sites</button>
    </div>
    {#if castSites?.length}
      <div class="controls">
        <label>Cast destination
          <select bind:value={castSite} disabled={busy || castLoading}>
            <option value="">Select a site</option>
            {#each castSites as site (site.id)}
              <option value={site.id}>{site.name || site.id} · {range(site.distance)}</option>
            {/each}
          </select>
        </label>
        <button class="primary" onclick={() => prepareCast({ kind: 'prepare_cast', target_id: castSite, launch: true })} disabled={occupied || !canMove || guiding || !castSite}>
          Cast
        </button>
        <button onclick={() => prepareCast({ kind: 'prepare_cast', target_id: castSite, launch: false })}
          disabled={occupied || !canMove || guiding || !castSite}>Find clear aim</button>
      </div>
    {:else if castSites && !castLoading}
      <p class="hint">No in-system cast sites in the current list.</p>
    {/if}
    {#if castError}<p class="feedback" role="alert">{castError}</p>{/if}
    <p class="hint">Cast checks the aim, moves sideways if needed, then starts the cast. Stop ship cancels it while it charges. Find clear aim only plots it.</p>
  </section>

  <TrainingPanel
    site={castSites?.find((site) => site.id === castSite)}
    homeReady={home?.state === 'here'}
    available={canMove && !occupied && !guiding}
    phase={live?.flight_phase}
    {stopping}
    ontakeover={stopShip}
    bind:running={training}
    bind:report={tripReport}
  />

  <section aria-labelledby="control-heading">
    <h2 id="control-heading">Manual flight</h2>
    <div class="controls">
      <label>Throttle (%) <input aria-label="Throttle percentage" type="number" min="-25" max="100" step="1" bind:value={throttle} /></label>
      <button
        onclick={() => control({ kind: 'throttle', fraction: throttle / 100 }, 'Throttle set to ' + throttle + '%.')}
        disabled={occupied || !canMove || !Number.isFinite(throttle) || throttle < -25 || throttle > 100}
      >Set</button>
    </div>
    {#if leap}
      <div class="controls">
        <button
          onclick={() => control({ kind: 'leap' }, 'Leap pulse released.')}
          disabled={occupied || !canMove || guiding || !leap.ready}
        >Leap · {leap.pulse_seconds} s</button>
        <button
          onclick={() => control({ kind: 'release_leap' }, 'Leap release sent.')}
          disabled={occupied || !leap.active}
        >Release Leap</button>
      </div>
      {#if leap.active}
        <p class="hint">Leap is active and holding full throttle.</p>
      {:else if guiding}
        <p class="hint">Stop guided flight before using Leap.</p>
      {:else if inFlight && !leap.ready && leap.reason}
        <p class="hint">Leap unavailable · {leap.reason.replaceAll('_', ' ')}</p>
      {/if}
    {/if}
    {#if docked || ship?.berthed}
      <p class="hint">Undock to enable flight controls.</p>
    {:else if inFlight && ship.max_speed === 0}
      <p class="hint">The ship cannot move. Check propulsion and active modules in-game.</p>
    {/if}
    <FlightCalibration {inFlight} />
  </section>
  </details>
  {/if}

  <footer class={{ idle: !connected && !message && !commandError }}>
  {#if commandError}
    <p class="feedback" role="alert">{commandError}</p>
  {:else}
    <p class="feedback" role="status">{stopping
      ? 'Stopping…'
      : busy
        ? live?.flight_phase || 'Waiting for the game client…'
      : fleeing
        ? live?.flight_phase || 'Fleeing…'
      : live?.guided?.flight
        ? 'Guided flight · ' + live.guided.flight.replaceAll('_', ' ')
        : live?.guided?.last_end && message
          ? message + ' · Last guided flight: ' + live.guided.last_end
          : message}</p>
  {/if}
    {#if connected}
      <div class="urgent">
        <button class="stop" onclick={stopShip} disabled={stopping || (live && !inFlight && !busy && !fleeing && !training)}>Stop ship</button>
        <button class="flee" onclick={flee} disabled={fleeing || !inFlight} title="Leaps away. Stays there if nobody follows, otherwise casts Home.">Flee</button>
      </div>
    {/if}
  </footer>
</main>

<style>
  .flight { width: 100%; padding: 14px; }
  header { padding: 0 0 10px; margin-bottom: 12px; }
  .title { flex: 1; min-width: 0; }
  /* The start screen's glow, dimmer so that readings stay legible. It turns red in danger. */
  .glow { position: fixed; z-index: -1; inset: -190px 0 auto; height: 620px; pointer-events: none; opacity: .5;
    background: radial-gradient(closest-side, #ffbd7966, #e57a3040 35%, #aa4c221c 68%, transparent); }
  .glow.danger { background: radial-gradient(closest-side, #ff7d7d80, #d63c3c55 35%, #8f222226 68%, transparent); }
  @media (prefers-reduced-motion: no-preference) {
    .glow { animation: breathe 5.6s ease-in-out infinite; }
    .glow.danger { animation-duration: 1.6s; }
  }
  @keyframes breathe { 0%, 100% { opacity: .35; } 50% { opacity: .75; } }
  .flight section { background: color-mix(in srgb, var(--panel) 88%, transparent); }
  h1 { font-size: 25px; line-height: 1.15; margin: 0; }
  h2 { font-size: 16px; margin: 0; }
  p { margin: 0; font-size: 13px; }
  button { padding: 6px 10px; min-height: 36px; font-size: 13px; }
  :is(button,input):focus-visible { outline: 2px solid var(--amber); outline-offset: 3px; }
  .connection { color: var(--muted); font: 11px ui-monospace, monospace; }
  .connection.linked { color: var(--mint); }
  .readouts { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; }
  .readouts div { background: var(--well); border: 1px solid var(--border); padding: 7px 9px; }
  .readouts strong { overflow-wrap: anywhere; }
  section { padding: 11px; margin-block: 10px; }
  .section-head, .controls { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .section-head { justify-content: space-between; }
  .controls { margin-top: 9px; align-items: end; }
  label { display: block; color: var(--muted); font-size: 12px; margin-top: 6px; }
  input { display: block; min-width: 0; width: 100%; padding: 6px 8px; min-height: 32px; font-size: 13px; }
  .controls input { width: 7.5rem; min-height: 36px; }
  .controls label { min-width: 0; max-width: 100%; }
  .controls select { display: block; max-width: 100%; min-height: 36px; padding: 5px 8px; }
  .filters { display: flex; gap: 6px; margin-block: 8px; }
  .filters select { padding: 4px 8px; font-size: 13px; }
  .pin[aria-pressed='true'] { border-color: var(--amber); color: var(--amber); }
  .targets { max-height: 142px; overflow: auto; margin: 5px 0 0; padding: 3px; list-style: none; }
  .targets li { display: flex; align-items: stretch; gap: 5px; }
  .targets li + li { margin-top: 3px; }
  .target { flex: 1; min-width: 0; display: flex; justify-content: space-between; gap: 8px; align-items: center; text-align: left; }
  .target[aria-pressed='true'] { border-color: var(--amber); background: #422d20; }
  .target span { min-width: 0; overflow-wrap: anywhere; }
  .target small { font-size: 10px; }
  .target b { flex: none; color: var(--amber); font-size: 12px; }
  .target.missing { padding: 6px 10px; color: var(--muted); font-size: 13px; }
  .pin { width: 36px; flex: none; padding: 2px; font-size: 17px; }
  .threat { display: flex; justify-content: space-between; align-items: center; gap: 10px; padding: 8px 11px; margin-bottom: 8px; border: 1px solid #5f8068; background: #1f2a22; font-size: 13px; }
  .threat strong, .threat span { display: block; }
  .threat button { flex: none; }
  .threat.level-1 { border-color: #d09a55; background: #3d2c17; }
  .threat.level-2 { border-color: #ff8087; background: #4a1f1f; }
  .advanced { border: 1px solid var(--border); padding: 0 8px; }
  .advanced summary { cursor: pointer; margin-top: 0; padding: 10px 3px; font-weight: 600; }
  .advanced summary small { display: inline; margin-left: 6px; }
  footer { position: sticky; bottom: 0; z-index: 3; margin: 10px -14px -14px; padding: 8px 14px 12px; border-top: 1px solid var(--border); background: var(--canvas); color: var(--ink); font: inherit; }
  .idle { display: none; }
  .urgent { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .urgent button { min-height: 44px; font-weight: 650; }
  .stop { border-color: #b77363; color: #ffb4a1; }
  .flee { border-color: #ff8087; background: #5a2323; }
  .hint { margin-top: 6px; color: var(--muted); }
  .feedback:not(:empty) { margin-bottom: 7px; }
  [role='alert'] { color: #ffb4a1; }
</style>
