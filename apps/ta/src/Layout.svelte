<script>
  import { summarize } from './sections.mjs'
  let { ship, icon, hint, label, review, canEdit } = $props()
  const cache = $derived('ta:layout:1:' + ship.id)
  let issue = $state('')
  function read() {
    try {
      return JSON.parse(localStorage.getItem(cache)) || {}
    } catch {
      return {}
    }
  }
  let prefs = $state(read())
  function save(next) {
    prefs = next
    try {
      localStorage.setItem(cache, JSON.stringify(next))
      issue = ''
    } catch {
      issue = 'Local storage unavailable. Changes last until the tab closes.'
    }
  }
  let sections = $derived(summarize(ship))
  let rows = $derived(Math.max(3, Math.ceil(sections.length / 5) + 1))
  function first() {
    return ship.sections[0]?.id
  }
  let selected = $state(first())
  let expanded = $state({ [first()]: true })
  let tilted = $derived(prefs.tilted ?? true)
  let drag = $state(null),
    over = $state(-1)
  function name(s) {
    return prefs.names?.[s.id] || s.title
  }
  function positions() {
    const taken = new Set(),
      map = {}
    for (const s of sections) {
      const n = prefs.cells?.[s.id]
      if (Number.isInteger(n) && n >= 0 && n < rows * 5 && !taken.has(n)) {
        map[s.id] = n
        taken.add(n)
      }
    }
    // The entrance and engineering records form the left arm of the pub.
    const pubPositions = {
      '1000001815599': 5,
      '1000001540170': 6,
      '1000000791500': 2,
      '1000001848980': 7,
      '1000001850621': 12,
    }
    const order = [
      2,
      6,
      7,
      12,
      8,
      ...Array.from({ length: rows * 5 }, (_, i) => i),
    ]
    for (const s of sections)
      if (map[s.id] == null) {
        const suggested = pubPositions[s.id]
        const n =
          suggested != null && !taken.has(suggested)
            ? suggested
            : order.find((i) => !taken.has(i))
        map[s.id] = n
        taken.add(n)
      }
    return map
  }
  let cells = $derived(positions())
  function pick(id) {
    selected = id
    expanded[id] = true
  }
  function move(id, n) {
    if (n < 0 || n >= rows * 5) return
    const other = sections.find((s) => cells[s.id] === n)
    const updated = { ...cells, [id]: n }
    if (other) updated[other.id] = cells[id]
    save({ ...prefs, cells: updated })
    pick(id)
  }
  function cellAt(e) {
    const hit = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest('[data-cell]')
    return hit ? Number(hit.dataset.cell) : -1
  }
  function start(e, id) {
    if (e.button !== 0) return
    e.currentTarget.setPointerCapture(e.pointerId)
    drag = id
    over = cells[id]
    pick(id)
  }
  function drop(e) {
    if (drag) move(drag, cellAt(e))
    drag = null
    over = -1
  }
  function arrows(e, id) {
    const n = cells[id]
    const offsets = {
      ArrowUp: -5,
      ArrowDown: 5,
      ArrowLeft: n % 5 ? -1 : 0,
      ArrowRight: n % 5 !== 4 ? 1 : 0,
    }
    if (e.key in offsets) {
      e.preventDefault()
      move(id, n + offsets[e.key])
    }
  }
  const mw = (x) => Number(x.toFixed(5)) + ' MW'
</script>

<section class="map">
  <div class="row">
    <div>
      <h2>Section layout</h2>
      <small>
        {sections.length} sections · {sections.reduce(
          (v, s) => v + s.modules.length,
          0,
        )} modules · local schematic
      </small>
    </div>
    <button
      onclick={() => {
        save({ ...prefs, tilted: !tilted })
      }}
    >
      {tilted ? 'Flat view' : '3D view'}
    </button>
    <button onclick={() => save({ ...prefs, cells: {} })}>
      Reset positions
    </button>
  </div>
  <div class="scroll">
    <div
      class={tilted ? 'board tilt' : 'board'}
      style:grid-template-rows={'repeat(' + rows + ',90px)'}
    >
      {#each Array(rows * 5) as _, n}
        <div class={over === n ? 'slot over' : 'slot'} data-cell={n}></div>
      {/each}
      {#each sections as s, i (s.id)}
        <button
          class={selected === s.id ? 'tile selected' : 'tile'}
          data-cell={cells[s.id]}
          data-section={s.id}
          style:grid-column={(cells[s.id] % 5) + 1 + ' / span 1'}
          style:grid-row={Math.floor(cells[s.id] / 5) + 1 + ' / span 1'}
          aria-pressed={selected === s.id}
          title={name(s)}
          onclick={() => pick(s.id)}
          onpointerdown={(e) => start(e, s.id)}
          onpointermove={(e) => {
            if (drag) over = cellAt(e)
          }}
          onpointerup={drop}
          onpointercancel={() => {
            drag = null
            over = -1
          }}
          onkeydown={(e) => arrows(e, s.id)}
        >
          <small>
            {String(i + 1).padStart(2, '0')} · {s.modules.length} modules
          </small><b>
            {name(s) === 'Command & Engineering' &&
            s.modules.some((m) => String(m.data.type_id) === '98692')
              ? 'Command · Dock'
              : name(s)}
          </b><small>
            {mw(s.draw)}{s.off ? ' · ' + s.off + ' inactive' : ''}
          </small>
        </button>
      {/each}
    </div>
  </div>
  <small>
    Select a section to expand it. Drag or use arrow keys to move it. Occupied
    positions swap. Positions are illustrative. Save your arrangement in the
    desktop app. Brave uses separate storage for each local port.
  </small>
  {#if issue}<p>{issue}</p>{/if}
</section>
{@render hint()}
{#each sections as s, i (s.id)}
  <section class={selected === s.id ? 'group chosen' : 'group'}>
    <button
      class="toggle"
      aria-expanded={!!expanded[s.id]}
      onclick={() => {
        selected = s.id
        expanded[s.id] = !expanded[s.id]
      }}
    >
      <span>{expanded[s.id] ? '−' : '+'}</span><b>{name(s)}</b>
      <small>
        {s.modules.length} modules · {mw(s.draw)} · {s.off} inactive
      </small>
    </button>
    {#each s.modules.filter((m) => m.store) as m}
      <small>
        DES {m.key} · {(Number(m.store.used) / 1e9).toFixed(2)} / {(
          Number(m.store.capacity) / 1e9
        ).toFixed(2)} m³
      </small>
      <progress max={Number(m.store.capacity) || 1} value={Number(m.store.used)}
      ></progress>
    {/each}
    {#if expanded[s.id]}
      <div class="row">
        <label>
          Local name <input
            maxlength="48"
            placeholder={s.title}
            value={prefs.names?.[s.id] || ''}
            onchange={(e) =>
              save({
                ...prefs,
                names: { ...prefs.names, [s.id]: e.currentTarget.value.trim() },
              })}
          />
        </label>
        <code>Section {s.id}</code>
      </div>
      {#each s.modules as m}
        <div class="row">
          <div class="item-label">
            {@render icon(m.data.type_id)}
            <div>{label(m)} <small>{m.key}</small></div>
          </div>
          <span
            class={m.state === 'Off' || m.state === 'No grant'
              ? 'off'
              : 'normal'}
          >
            {m.state || 'No grid data'}{m.toggle ? ' · ' + mw(m.draw) : ''}
          </span>
          {#if m.toggle}<button
              disabled={!canEdit}
              onclick={() => review({ key: m.key, on: !m.on, title: label(m) })}
            >
              {m.on ? 'Turn off' : 'Turn on'}
            </button>{/if}
        </div>
      {/each}
    {/if}
  </section>
{/each}

<style>
  .map {
    background: linear-gradient(145deg, #2d241d, #19130f);
  }
  .map h2 {
    margin: 0;
  }
  .map .row div {
    margin-right: auto;
  }
  .scroll {
    overflow: auto;
  }
  .board {
    display: grid;
    min-width: 715px;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 10px;
    padding: 14px 6px 25px;
    position: relative;
  }
  .tilt {
    transform: perspective(1100px) rotateX(23deg) scale(0.94);
  }
  .slot {
    border: 1px dashed #594739;
    border-radius: 8px;
    background: radial-gradient(#48372b 1px, transparent 1px) 0 0/14px 14px;
  }
  .tile {
    position: absolute;
    inset: 0;
    touch-action: none;
    user-select: none;
    cursor: grab;
    text-align: left;
    background: #3a2b20;
    padding: 7px 10px;
    border-color: #806048;
    overflow: hidden;
  }
  .tilt .tile {
    box-shadow:
      0 6px #251a13,
      0 8px #684c37,
      0 11px 8px #130d09;
  }
  .tile b {
    display: block;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 14px;
  }
  .tile small {
    font-size: 12px;
  }
  .tilt .tile {
    border-radius: 8px;
    background: linear-gradient(130deg, #473326, #30231b);
  }
  .tilt .tile.selected {
    background: linear-gradient(130deg, #1d514f, #133638);
    box-shadow:
      0 6px #0e292c,
      0 8px #499789,
      0 12px 20px #06141b;
  }
  .tile.selected,
  .over,
  .tile:focus-visible {
    background: #153f42;
    border-color: var(--mint);
  }
  .tile.selected b,
  .normal,
  .toggle span {
    color: var(--mint);
  }
  .toggle {
    display: flex;
    align-items: center;
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    gap: 12px;
    padding: 6px 0;
    flex-wrap: wrap;
  }
  .toggle small {
    margin-left: auto;
  }
  .toggle b {
    font-size: 17px;
    overflow-wrap: anywhere;
  }
  .chosen {
    border-color: #4b9088;
  }
  .off {
    color: #ffb985;
  }
  .group {
    padding: 14px 20px;
  }
</style>
