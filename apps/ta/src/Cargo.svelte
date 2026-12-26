<script>
  import { mass } from './cargo.mjs'
  import types from './types.json'
  import { planBatch, stackVolume } from './cargo.mjs'
  let {
    ship,
    icon,
    review,
    canEdit,
    busy,
    volume,
    stack,
    message,
    initialBay,
  } = $props()
  function startingBay() {
    return initialBay ?? 0
  }
  let index = $state(startingBay()),
    grid = $state(true),
    inspector = $state(true),
    query = $state(''),
    selected = $state.raw([]),
    anchor = $state.raw(null)
  let sort = $state('name'),
    direction = $state(1),
    hover = $state(''),
    dragging = $state(false)
  let menu,
    editor,
    destination = $state(''),
    drafts = $state([]),
    error = $state('')
  let store = $derived(ship.stores[index])
  const des = (s) => String(s.type_id) === '98662'
  const title = (s) =>
    des(s)
      ? 'DES ' + String.fromCharCode(65 + ship.stores.filter(des).indexOf(s))
      : types[s.type_id] || s.label
  const name = (x) => types[x.type_id] || String(x.type_id)
  let targets = $derived(
    ship.stores.filter((s) => des(s) && s !== store && s.rows),
  )
  let enabled = $derived(canEdit && store && des(store) && targets.length > 0)
  function displayAmount(item) {
    if (Number(item.decimals) !== 9) return stack(item)
    return mass(Number(item.quantity) / 1e9)
  }
  function displayVolume(raw) {
    if (raw > 0n && raw < 10000000n) return '<0.01'
    return (Number(raw) / 1e9).toFixed(2)
  }
  const numeric = (x) =>
    sort === 'quantity'
      ? BigInt(x.quantity) * 10n ** (18n - BigInt(x.decimals))
      : stackVolume(x)
  let items = $derived(
    (store?.rows || [])
      .filter((x) =>
        (name(x) + ' ' + x.variant_id)
          .toLowerCase()
          .includes(query.trim().toLowerCase()),
      )
      .sort((a, b) => {
        if (sort === 'name') return direction * name(a).localeCompare(name(b))
        return direction * Number(numeric(a) - numeric(b))
      }),
  )
  let focus = $derived(selected.at(-1) || items[0])
  function reset() {
    selected = []
    anchor = null
    error = ''
  }
  function pick(x, event) {
    if (event.shiftKey && items.includes(anchor)) {
      const a = items.indexOf(anchor),
        b = items.indexOf(x)
      selected = items.slice(Math.min(a, b), Math.max(a, b) + 1)
    } else {
      anchor = x
      selected = event.ctrlKey || event.metaKey ? toggle(x) : [x]
    }
  }
  function toggle(x) {
    return selected.includes(x)
      ? selected.filter((v) => v !== x)
      : [...selected, x]
  }
  function start(e, x) {
    if (!enabled) {
      e.preventDefault()
      return
    }
    if (!selected.includes(x)) selected = [x]
    dragging = true
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('text/plain', selected.map(name).join(', '))
  }
  function end() {
    dragging = false
    hover = ''
  }
  function edit(target) {
    menu.close()
    if (!enabled || !target) return
    destination = target.key
    drafts = (selected.length ? selected : [focus]).map((item) => ({
      item,
      input: stack(item).replaceAll(',', '').replace(' kg', ''),
    }))
    error = ''
    editor.showModal()
  }
  function drop(e, s) {
    e.preventDefault()
    if (dragging && targets.includes(s)) edit(s)
    end()
  }
  function submit(e) {
    e.preventDefault()
    try {
      const move = planBatch(ship, store.key, destination, drafts)
      editor.close()
      review({ move })
    } catch (err) {
      error = err.message
    }
  }
  function context(e, x) {
    e.preventDefault()
    if (!selected.includes(x)) selected = [x]
    menu.style.left = Math.max(0, Math.min(e.clientX, innerWidth - 235)) + 'px'
    menu.style.top = Math.max(0, Math.min(e.clientY, innerHeight - 205)) + 'px'
    menu.showModal()
  }
</script>

{#if store}
  <div class="tools">
    <input
      aria-label="Filter inventory"
      placeholder="Filter by item or variant"
      bind:value={query}
      oninput={reset}
    />
    <button aria-pressed={!grid} onclick={() => (grid = false)}>☷ List</button>
    <button aria-pressed={grid} onclick={() => (grid = true)}>▦ Grid</button>
    <button aria-expanded={inspector} onclick={() => (inspector = !inspector)}>
      {inspector ? 'Hide' : 'Show'} details
    </button>
  </div>
  <div class={['console', { compact: !inspector }]}>
    <aside>
      <small>Containers</small>
      {#each ship.stores as s, i}
        <button
          class={['bay ta-tile', { over: hover === s.key }]}
          aria-pressed={index === i}
          onclick={() => {
            index = i
            query = ''
            reset()
          }}
          ondragover={(e) => {
            if (dragging && targets.includes(s)) {
              e.preventDefault()
              hover = s.key
            }
          }}
          ondragleave={() => (hover = '')}
          ondrop={(e) => drop(e, s)}
        >
          <span class="bay-title">
            {@render icon(s.type_id)}<b>{title(s)}</b>
          </span><small>{s.key}</small>
          <progress max={Number(s.capacity) || 1} value={Number(s.used)}
          ></progress>
          <small>{volume(s.used)} / {volume(s.capacity)} m³</small>
          {#if dragging && targets.includes(s)}Drop to review{/if}
        </button>
      {/each}
      {#if ship.manifest}<small>Shared access</small>{ship.manifest.name} · {ship
          .manifest.members.length}{/if}
    </aside>
    <div class="hold">
      <div class="tools">
        <strong>{title(store)}</strong><small>{items.length} stacks</small>
        {#if selected.length}<button onclick={reset}>
            Clear {selected.length}
          </button>{/if}
        {#if enabled && focus}<button
            class="primary"
            onclick={() => edit(targets[0])}
          >
            Move {selected.length || 1}
          </button>{/if}
      </div>
      <progress max={Number(store.capacity) || 1} value={Number(store.used)}
      ></progress>
      <div class="columns">
        <input
          type="checkbox"
          aria-label="Select all visible stacks"
          checked={!!items.length && selected.length === items.length}
          disabled={!items.length}
          onchange={(e) =>
            (selected = e.currentTarget.checked ? [...items] : [])}
        />
        {#each [['name', 'Item'], ['quantity', 'Quantity'], ['volume', 'm³']] as col}
          <button
            onclick={() => {
              direction = sort === col[0] ? -direction : 1
              sort = col[0]
            }}
          >
            {col[1]}{sort === col[0] ? (direction === 1 ? ' ↑' : ' ↓') : ''}
          </button>
        {/each}
      </div>
      <div class={grid ? 'rack' : 'ledger'}>
        {#each items as item (item)}
          <div
            class={[
              'entry',
              { marked: selected.includes(item), 'ta-tile': grid },
            ]}
          >
            <input
              type="checkbox"
              aria-label={'Select ' + name(item) + ' ' + item.variant_id}
              checked={selected.includes(item)}
              onchange={() => {
                selected = toggle(item)
                anchor = item
              }}
            />
            <button
              class="stack"
              aria-pressed={selected.includes(item)}
              draggable={!!enabled}
              ondragstart={(e) => start(e, item)}
              ondragend={end}
              onclick={(e) => pick(item, e)}
              oncontextmenu={(e) => context(e, item)}
            >
              <span>{@render icon(item.type_id)}{name(item)}</span>
              <span title={stack(item)}>{displayAmount(item)}</span><span
                title={Number(stackVolume(item)) / 1e9 + ' m³'}
              >
                {displayVolume(stackVolume(item))}
              </span>
            </button>
          </div>
        {:else}<p>
            {!store.rows
              ? 'Contents unavailable'
              : query
                ? 'No matches'
                : 'Empty container'}
          </p>{/each}
      </div>
      {#if enabled}<small>
          Drag stacks to another DES or choose Move. Shift selects a range.
        </small>{/if}
      {#if message}<p role="status">{message}</p>{/if}
    </div>
    {#if inspector && focus}
      <div class="inspect">
        <small>
          {selected.length > 1
            ? selected.length + ' selected'
            : 'Stack details'}
        </small>
        {@render icon(focus.type_id)}
        <h2>{name(focus)}</h2>
        <small>Variant {focus.variant_id}</small>
        <p>
          {displayAmount(focus)}<br />{displayVolume(stackVolume(focus))} m³
        </p>
        {#if selected.length > 1}<p>
            Selected volume<br />{displayVolume(
              selected.reduce((n, x) => n + stackVolume(x), 0n),
            )} m³
          </p>{/if}
        {#if enabled}{#each targets as target}
            <button onclick={() => edit(target)}>
              Move to {title(target)} ↗<small>
                {volume(BigInt(target.capacity) - BigInt(target.used))} m³ free
              </small>
            </button>
          {/each}{/if}
      </div>
    {/if}
  </div>
{:else}<p>No on-chain inventory on this object.</p>{/if}
<dialog
  class="context"
  bind:this={menu}
  aria-label="Stack actions"
  onpointerdown={(e) => {
    if (e.target === menu) menu.close()
  }}
>
  <button
    onclick={() => {
      inspector = true
      menu.close()
    }}
  >
    Inspect selection
  </button>
  {#if enabled}{#each targets as s}<button onclick={() => edit(s)}>
        Move to {title(s)}
      </button>{/each}{/if}
  <button
    onclick={() => {
      reset()
      menu.close()
    }}
  >
    Clear selection
  </button>
</dialog>
<dialog bind:this={editor}>
  <h2>Move from {store ? title(store) : ''}</h2>
  <form onsubmit={submit}>
    <label>
      Destination<select bind:value={destination}>
        {#each targets as t}<option value={t.key}>
            {title(t)} · {volume(BigInt(t.capacity) - BigInt(t.used))} m³ free
          </option>{/each}
      </select>
    </label>
    {#each drafts as d}
      <label>
        {name(d.item)} · Variant {d.item.variant_id} · {stack(d.item)} available<input
          aria-label={'Quantity ' + d.item.variant_id}
          inputmode="decimal"
          required
          bind:value={d.input}
        />
      </label>
    {/each}
    {#if error}<p role="alert">{error}</p>{/if}
    <button type="button" onclick={() => editor.close()}>Cancel</button><button
      class="primary"
      disabled={!enabled || busy}
    >
      Review transfer
    </button>
  </form>
</dialog>

<style>
  .tools,
  .entry,
  .columns {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .tools {
    margin: 12px 0;
  }
  .tools input {
    margin-right: auto;
    max-width: 340px;
  }
  button,
  input,
  select {
    padding: 7px 10px;
    font-size: 13px;
  }
  button:not(.stack)[aria-pressed='true'],
  .marked,
  .bay.over {
    background: #33291c;
    color: var(--amber);
    box-shadow: inset 3px 0 var(--amber);
    border-color: var(--amber);
  }
  aside {
    position: sticky;
    top: 10px;
    align-self: start;
    max-height: 85vh;
    overflow: auto;
  }
  .console {
    display: grid;
    grid-template-columns: 180px minmax(0, 1fr) 196px;
    gap: 16px;
  }
  .compact {
    grid-template-columns: 180px minmax(0, 1fr);
  }
  .bay,
  .inspect button,
  .context button {
    display: block;
    width: 100%;
    text-align: left;
    margin: 8px 0;
  }
  .bay {
    padding: 13px;
  }
  .bay.over {
    outline: 2px dashed var(--amber);
  }
  progress {
    accent-color: var(--amber);
    height: 5px;
    margin: 6px 0;
  }
  .inspect {
    background: var(--panel);
    border-top: 2px solid var(--amber);
    padding: 16px;
    align-self: start;
  }
  .inspect :global(img) {
    float: none;
    display: block;
    width: 76px;
    height: 76px;
    margin: 12px auto;
  }
  .inspect p {
    border-top: 1px solid var(--border);
    padding-top: 10px;
    font: 13px/1.6 monospace;
  }
  .hold {
    min-width: 0;
  }
  .hold .primary {
    margin-left: auto;
  }
  .columns,
  .stack {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 31% 18%;
    gap: 0;
    text-align: right;
  }
  .columns {
    grid-template-columns: 26px minmax(0, 1fr) 31% 18%;
    background: var(--raised);
  }
  .columns button,
  .stack {
    background: transparent;
    border: 0;
    text-align: right;
    padding: 6px 4px;
    min-width: 0;
  }
  .columns button {
    font: 11px monospace;
    color: var(--muted);
  }
  .columns button:first-of-type {
    text-align: left;
  }
  .entry {
    border-bottom: 1px solid var(--border);
    gap: 0;
    flex-wrap: nowrap;
  }
  .entry:hover {
    background: #3b3025;
  }
  input[type='checkbox'] {
    min-width: 0;
    width: 14px;
    flex: none;
    margin: 6px;
    accent-color: var(--amber);
  }
  .stack {
    flex: 1;
    align-items: center;
    font: 12px/1.5 monospace;
    padding: 5px 0;
    overflow-wrap: anywhere;
  }
  .stack[draggable='true'] {
    cursor: grab;
  }
  .stack span {
    padding: 0 4px;
  }
  .stack span:first-child {
    display: flex;
    align-items: center;
    text-align: left;
    gap: 8px;
    font: 600 13px var(--font-ui);
  }
  .stack :global(img) {
    width: 32px;
    height: 32px;
    margin: 0;
    float: none;
    flex: none;
    pointer-events: none;
  }
  .rack {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(135px, 1fr));
    gap: 10px;
  }
  .bay-title {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .bay-title :global(img) {
    width: 32px;
    height: 32px;
    margin: 0;
    filter: grayscale(1) brightness(1.3);
  }
  .bay {
    background: var(--well);
    border-radius: 0;
    font: 13px monospace;
    text-transform: uppercase;
  }
  .bay::after {
    display: none;
  }
  .bay:hover:enabled,
  .bay:focus-visible {
    background: #fffaf0;
    color: #171617;
    border-color: #fffaf0;
  }
  .bay:is(:hover, :focus-visible) small {
    color: #484443;
  }
  .bay :global(*) {
    pointer-events: none;
  }
  .console progress {
    mask: repeating-linear-gradient(90deg, black 0 6px, transparent 6px 8px);
    height: 7px;
  }
  .rack {
    margin-top: 10px;
  }
  .rack .entry {
    background: var(--well);
    color: #faf3e6;
    aspect-ratio: 1;
    min-height: 164px;
  }
  .rack .entry.marked {
    background: #462716;
    --line: #ff7935;
    color: #ff9959;
    border-color: #f97435;
  }
  .rack .entry:is(:hover, :has(:focus-visible)) {
    background: #fffaf0;
    color: #171617;
  }
  .rack .stack {
    height: 100%;
    font: 13px monospace;
  }
  .rack .stack span:first-child {
    font: bold 12px/1.3 monospace;
    text-transform: uppercase;
    letter-spacing: 0.5px;
  }
  .rack input {
    z-index: 1;
    accent-color: #ff7026;
  }
  .rack .stack span:last-child {
    font: 11px monospace;
    opacity: 0.8;
  }
  .rack .entry {
    position: relative;
    border: 1px solid var(--border);
  }
  .rack input {
    position: absolute;
    top: 3px;
    left: 3px;
  }
  .rack .stack,
  .rack .stack span:first-child {
    display: block;
    text-align: center;
    padding: 6px;
  }
  .rack .stack :global(img) {
    display: block;
    width: 54px;
    height: 54px;
    margin: 0 auto 6px;
  }
  .rack .stack span:last-child {
    display: block;
    margin-top: 3px;
  }
  .rack .stack span:last-child::after {
    content: ' m³';
  }
  .rack .entry:is(:hover, :has(:focus-visible)) .stack :global(img),
  .bay:is(:hover, :focus-visible) :global(img) {
    background: var(--panel);
    border-radius: 50%;
    padding: 3px;
  }
  .context {
    margin: 0;
    width: 225px;
    padding: 8px;
  }
  label {
    display: grid;
    width: 100%;
    gap: 10px;
    font: 13px monospace;
  }
  dialog {
    max-height: 85vh;
    overflow: auto;
  }
  @media (max-width: 1000px) {
    .console,
    .compact {
      grid-template-columns: minmax(0, 1fr) 190px;
    }
    .compact {
      grid-template-columns: 1fr;
    }
    aside {
      position: static;
      grid-column: 1/-1;
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 8px;
    }
    .bay {
      width: auto;
      flex: 1;
      min-width: 150px;
    }
  }
  @media (max-width: 760px) {
    .console {
      display: block;
    }
    .stack span:first-child {
      display: block;
    }
    .stack :global(img) {
      display: block;
    }
    .columns button {
      padding: 6px 0;
      font-size: 10px;
    }
    .inspect {
      margin-top: 12px;
    }
    .stack {
      font-size: 11px;
    }
  }
</style>
