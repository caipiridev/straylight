<script>
  import { onMount } from 'svelte'
  import { clusterMarkers, mapExtent, markerName, relativePoint, targetGeometry, targetKind } from './navigation-map.mjs'
  import { placeLabels, radarRadius, radarRings, turn } from './radar.mjs'
  import { HOSTILE_RANGE } from './threat.mjs'

  const TOP = Math.PI / 2
  const linearKey = 'straylight.continuity.radar-linear'

  let { objects, selection, gap, route, ship, forward, pinnedIds, onselect } = $props()
  let canvas
  let bounds = $state({ width: 0, height: 0 })
  let zoom = $state(0)
  let linear = $state(false)
  let yaw = $state(0)
  let pitch = $state(TOP)
  let hitTargets = []
  let drag
  const top = $derived(pitch === TOP && yaw === 0)

  const colours = {
    'Your structures': '#75d59b',
    'Other assemblies': '#70adf1',
    Asteroids: '#aeb5bd',
    NPCs: '#ff666d',
    Loot: '#a2afa1',
    'Other targets': '#c1815e',
  }

  function markerColour(object) {
    switch (targetKind(object)) {
      case 'Assembly': return colours[object.owned === true ? 'Your structures' : 'Other assemblies']
      case 'Asteroid': return colours.Asteroids
      case 'NPC / threat': return colours.NPCs
      case 'Loot': return colours.Loot
      default: return colours['Other targets']
    }
  }

  const markers = $derived(objects.map((object) => ({
    object, position: targetGeometry(object)?.centre,
  })).filter((marker) => marker.position))
  const dots = $derived(clusterMarkers(markers))
  const selected = $derived(objects.find((object) => object.ball_id === selection))
  const preview = $derived(targetGeometry(selected, gap))
  const routeObject = $derived(route && objects.find((object) => object.ball_id === route.target))
  const course = $derived(route
    ? relativePoint(route.waypoint, ship?.position) ?? targetGeometry(routeObject, route.gap)?.stop
    : null)
  const braking = $derived(relativePoint(route?.braking_waypoint, ship?.position))
  const extent = $derived(zoom || mapExtent([
    ...markers.map((marker) => marker.position), preview?.stop, course, braking,
  ].map((point) => point && [Math.hypot(...point), 0, 0])))

  function draw() {
    const { width, height } = bounds
    if (!canvas || !width || !height) return
    const density = window.devicePixelRatio || 1
    canvas.width = Math.round(width * density)
    canvas.height = Math.round(height * density)
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    ctx.scale(density, density)
    hitTargets = []

    const centre = [width / 2, height / 2]
    const radius = Math.max(12, Math.min(...centre) - 13)
    // Moves a point to its place on the chosen scale, keeping its direction.
    const place = (point) => {
      const metres = Math.hypot(...point)
      const ratio = metres ? radarRadius(metres, extent, radius, !linear) / metres : 0
      return point.map((axis) => axis * ratio)
    }
    const onScreen = (placed) => {
      const [x, y] = turn(placed, yaw, pitch)
      return [centre[0] + x, centre[1] + y]
    }
    const project = (point) => onScreen(place(point))
    const visible = ([x, y]) => x >= 5 && x <= width - 5 && y >= 5 && y <= height - 5
    const line = (from, to, colour, dash = []) => {
      ctx.beginPath()
      ctx.strokeStyle = colour
      ctx.setLineDash(dash)
      ctx.moveTo(...from)
      ctx.lineTo(...to)
      ctx.stroke()
      ctx.setLineDash([])
    }
    const circle = (point, size, colour, fill = false) => {
      ctx.beginPath()
      ctx.arc(...point, size, 0, Math.PI * 2)
      ctx[fill ? 'fillStyle' : 'strokeStyle'] = colour
      ctx[fill ? 'fill' : 'stroke']()
    }

    ctx.fillStyle = '#18120e'
    ctx.fillRect(0, 0, width, height)
    ctx.lineWidth = 1
    const ring = (metres, colour) => {
      const size = radarRadius(metres, extent, radius, !linear)
      ctx.beginPath()
      ctx.strokeStyle = colour
      ctx.setLineDash([2, 4])
      ctx.ellipse(...centre, size, size * Math.abs(Math.sin(pitch)), 0, 0, Math.PI * 2)
      ctx.stroke()
      ctx.setLineDash([])
      return size * Math.abs(Math.sin(pitch))
    }
    const hostile = markers.some(({ object }) => targetKind(object) === 'NPC / threat')
    ctx.font = '10px ui-monospace, monospace'
    ctx.textAlign = 'center'
    const ringNumber = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 })
    let last = 0
    for (const metres of radarRings(extent, radius, Math.hypot(...centre), !linear)) {
      const height = ring(metres, '#80644d')
      const y = centre[1] - height
      if (y < 12 || height - last < 13) continue
      last = height
      const text = metres < 1000 ? `${metres} m` : `${ringNumber.format(metres / 1000)} km`
      const half = ctx.measureText(text).width / 2 + 3
      ctx.fillStyle = '#18120e'
      ctx.fillRect(centre[0] - half, y - 7, half * 2, 13)
      ctx.fillStyle = '#d5bda5'
      ctx.fillText(text, centre[0], y + 3)
    }
    if (hostile) {
      ctx.lineWidth = 1.6
      ring(HOSTILE_RANGE, colours.NPCs)
      ctx.lineWidth = 1
    }

    if (preview?.stop) {
      const end = project(preview.stop)
      line(centre, end, '#cf945e', [4, 4])
      line(end, project(preview.centre), '#725039', [2, 4])
      if (visible(end)) circle(end, 5, '#ffb46f')
    }
    if (course) {
      const end = project(course)
      line(centre, end, '#ffb46f')
      if (visible(end)) circle(end, 6, '#ffb46f')
    }
    if (braking) {
      const end = project(braking)
      line(centre, end, '#c6a9dc', [3, 4])
      if (visible(end)) circle(end, 5, '#c6a9dc')
    }

    const names = []
    for (const { object, position, members } of dots) {
      const placed = place(position)
      const point = onScreen(placed)
      if (!visible(point)) continue
      const contacts = members.length ? members : [object]
      const focused = contacts.find((contact) => contact.ball_id === selection) ??
        contacts.find((contact) => contact.ball_id === route?.target)
      const kind = targetKind(object)
      const colour = markerColour(object)
      const size = members.length > 1 ? 9 : kind === 'Asteroid' ? 7 : kind === 'Loot' ? 3 : 5
      // A stem shows how far a contact is above or below the ship.
      if (pitch !== TOP) line(point, onScreen([placed[0], 0, placed[2]]), colour + '66')
      if (kind === 'Asteroid') {
        ctx.beginPath()
        ctx.fillStyle = colour + '88'
        ctx.arc(...point, size, Math.PI / 2, Math.PI * 1.5)
        ctx.fill()
        circle(point, size, colour + 'cc')
      } else if (kind === 'Loot') {
        circle(point, size, colour, true)
      } else {
        const [x, y] = point
        ctx.beginPath()
        ctx.fillStyle = colour
        ctx.moveTo(x, y - size)
        ctx.lineTo(x + size, y)
        ctx.lineTo(x, y + size)
        ctx.lineTo(x - size, y)
        ctx.fill()
      }
      if (members.length > 1) {
        ctx.font = 'bold 9px ui-monospace, monospace'
        ctx.textBaseline = 'middle'
        ctx.fillStyle = '#18120e'
        ctx.fillText(String(members.length), ...point)
        ctx.textBaseline = 'alphabetic'
      }
      if (focused) circle(point, size + 4, '#f7dec5')
      if (contacts.some((contact) => pinnedIds.has(contact.ball_id))) {
        circle(point, size + (focused ? 7 : 4), '#ffb46f')
      }
      hitTargets.push({ id: (focused ?? object).ball_id, point })
      // One name for a group, taken from its nearest contact.
      const text = focused ? focused.name?.trim() || focused.type_name : markerName(object, members)
      if (text) {
        const first = focused ? 0 : { 'NPC / threat': 1, Asteroid: 2 }[kind] ?? (object.owned === true ? 3 : 4)
        names.push({ text, colour, point, gap: size + 4, first })
      }
    }
    ctx.font = '9px ui-monospace, monospace'
    ctx.textAlign = 'left'
    names.sort((a, b) => a.first - b.first)
    for (const { text, colour, x, y } of placeLabels(names.map((name) => {
      const short = name.text.length > 18 ? name.text.slice(0, 17) + '…' : name.text
      return { ...name, text: short, x: name.point[0] + name.gap, y: name.point[1] + 3, width: ctx.measureText(short).width }
    }), width)) {
      ctx.fillStyle = colour + 'b3'
      ctx.fillText(text, x, y)
    }
    circle(centre, 3.5, '#fff0d4', true)
    if (Array.isArray(forward)) {
      const nose = turn(forward, yaw, pitch)
      const norm = Math.hypot(...forward)
      if (norm > .001) line(centre, [centre[0] + 13 * nose[0] / norm, centre[1] + 13 * nose[1] / norm], '#fff0d4')
    }
  }

  const rotate = (across, down) => {
    yaw -= across
    pitch = Math.max(-TOP, Math.min(TOP, pitch + down))
  }

  function flip() {
    const flat = top
    yaw = flat ? .5 : 0
    pitch = flat ? .6 : TOP
  }

  function press(event) {
    if (event.button !== 0) return
    drag = { x: event.clientX, y: event.clientY, moved: false }
    canvas.setPointerCapture(event.pointerId)
  }

  function move(event) {
    if (!drag) return
    const across = event.clientX - drag.x
    const down = event.clientY - drag.y
    // A click may wobble a little without turning the view.
    if (!drag.moved && Math.hypot(across, down) < 4) return
    drag = { x: event.clientX, y: event.clientY, moved: true }
    rotate(across * .01, down * .01)
  }

  function release(event) {
    if (drag && !drag.moved) pick(event)
    drag = undefined
  }

  function key(event) {
    const steps = { ArrowLeft: [-.1, 0], ArrowRight: [.1, 0], ArrowUp: [0, -.1], ArrowDown: [0, .1] }
    const step = steps[event.key]
    if (!step) return
    event.preventDefault()
    rotate(...step)
  }

  function changeScale() {
    linear = !linear
    try { localStorage.setItem(linearKey, String(linear)) } catch { /* Kept for this window. */ }
  }

  function pick(event) {
    const rect = canvas.getBoundingClientRect()
    const x = event.clientX - rect.left
    const y = event.clientY - rect.top
    let best
    let smallest = 12
    for (const target of hitTargets) {
      const distance = Math.hypot(target.point[0] - x, target.point[1] - y)
      if (distance < smallest) {
        best = target.id
        smallest = distance
      }
    }
    if (best) onselect(best)
  }

  onMount(() => {
    try { linear = localStorage.getItem(linearKey) === 'true' } catch { /* Use the default. */ }
    const observer = new ResizeObserver(([entry]) => {
      bounds = { width: entry.contentRect.width, height: entry.contentRect.height }
    })
    observer.observe(canvas)
    return () => observer.disconnect()
  })

  $effect(draw)
</script>

<div class="map-heading">
  <h2>Radar</h2>
  <div class="tools">
  <button onclick={flip}>{top ? '3D' : 'Top view'}</button>
  <button aria-label="Radar scale" onclick={changeScale}>{linear ? 'Linear' : 'Log'}</button>
  <select aria-label="Map range" bind:value={zoom}>
    <option value={0}>Auto range</option>
    <option value={2_000}>2 km</option>
    <option value={10_000}>10 km</option>
    <option value={30_000}>30 km</option>
    <option value={100_000}>100 km</option>
    <option value={200_000}>200 km</option>
    <option value={500_000}>500 km</option>
  </select>
  </div>
</div>
<div class="map-surface">
  <!-- Arrow keys turn the view. The nearby-target list selects by keyboard. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
  <canvas
    bind:this={canvas}
    tabindex="0"
    title="Drag to rotate"
    onpointerdown={press}
    onpointermove={move}
    onpointerup={release}
    onpointercancel={() => { drag = undefined }}
    onkeydown={key}
    aria-label={`Nearby map, ${dots.length} markers for ${markers.length} contacts${selected ? ', selected ' + (selected.name || selected.type_name) : ''}`}
  ></canvas>
  {#if !markers.length}<span class="empty">Waiting for target bearings</span>{/if}
</div>
<p class="legend" aria-label="Map legend">
  {#each Object.entries(colours) as [label, colour] (label)}
    <span><span aria-hidden="true" style:color={colour}>{label === 'Asteroids' ? '◐' : label === 'Loot' ? '●' : '◆'}</span> {label}</span>
  {/each}
  <span class="course">○ Stop point</span>
  {#if course}<span class="course">━ Active leg</span>{/if}
  {#if braking}<span class="braking">┄ Braking waypoint</span>{/if}
  {#if markers.some(({ object }) => targetKind(object) === 'NPC / threat')}
    <span><span aria-hidden="true" style:color={colours.NPCs}>◌</span> 30 km hostile range</span>
  {/if}
</p>

<style>
  .map-heading { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  h2 { font-size: 16px; margin: 0; }
  p { color: var(--muted); font-size: 11px; margin: 0; }
  .tools { display: flex; gap: 5px; }
  button { padding: 4px 8px; font-size: 12px; }
  :is(canvas,button):focus-visible { outline: 2px solid var(--amber); outline-offset: 2px; }
  select { padding: 4px 7px; font-size: 12px; }
  select:focus-visible { outline: 2px solid var(--amber); outline-offset: 3px; }
  .map-surface { position: relative; margin-top: 8px; border: 1px solid var(--border); }
  canvas { width: 100%; height: clamp(220px, 38vh, 360px); display: block; cursor: grab; touch-action: none; }
  .empty { position: absolute; inset: auto 0 10px; text-align: center; color: var(--muted); pointer-events: none; font-size: 11px; }
  .legend { display: flex; gap: 4px 13px; flex-wrap: wrap; margin-top: 6px; }
  .legend .course { color: var(--amber); }
  .legend .braking { color: #c6a9dc; }
</style>
