<script>
  import { summarize } from './sections.mjs'
  import { mass } from './cargo.mjs'
  import types from './types.json'
  let {
    ship, fuel, review, canReviewPower, native, draft, setDraft,
    icon, label, hint, message,
  } = $props()
  const industrial = ['98511', '97517', '95302', '97518', '99033', '98999']
  const essentials = ['95323', '98692', '98662', '98838', '98308', '96055']
  let grid = $derived(ship.grid)
  let loads = $derived(grid.modules.contents)
  let generators = $derived(grid.generators.contents)
  let capacity = $derived(
    generators.reduce(
      (n, g) => n + (g.value.online ? Number(g.value.max_output_mw) / 1e9 : 0),
      0,
    ),
  )
  const mw = (n) => Number(n.toFixed(5)) + ' MW'
  const draw = (m) => Number(m.value.active_draw_at_last_settled) / 1e9
  const demand = (m) => Number(m.value.module_spec.power_req) / 1e9
  const wanted = (m) => draft[m.key] ?? m.value.desired_online
  const part = (m) => ship.components.find((c) => c.key === m.key)
  const title = (m) => label(part(m))
  let groups = $derived.by(() => {
    const sections = summarize(ship)
    const result = new Map()
    for (const m of loads) {
      const section = sections.find((s) =>
        s.modules.some((x) => x.key === m.key),
      )
      const key = section?.title || 'Other loads'
      if (!result.has(key)) result.set(key, [])
      result.get(key).push(m)
    }
    return [...result]
  })
  let changes = $derived(
    loads
      .filter((m) => wanted(m) !== m.value.desired_online)
      .map((m) => ({ key: m.key, on: wanted(m), title: title(m) })),
  )
  let projected = $derived(
    loads.reduce((n, m) => n + (wanted(m) ? demand(m) : 0), 0),
  )
  let hours = $derived(
    fuel.rate && fuel.draw && projected > 0 && projected <= capacity + 1e-8
      ? ((fuel.seconds / 3600) * fuel.draw) / projected
      : null,
  )
  function preset(mode) {
    const next = {}
    for (const m of loads) {
      const type = String(part(m)?.data.type_id)
      if (mode === 'Full operation') next[m.key] = true
      else if (essentials.includes(type)) next[m.key] = true
      else if (industrial.includes(type)) next[m.key] = mode === 'Industrial'
      else if (mode === 'Standby') next[m.key] = false
    }
    setDraft(next)
  }
  const isPending = (m) => wanted(m) !== m.value.desired_online
  const grantStatus = (m) =>
    draw(m) > 0
      ? 'Granted'
      : !m.value.desired_online
        ? 'Off'
        : demand(m)
          ? 'No grant'
          : 'Requested'
</script>

<section>
  <div class="bus">
    <div>
      <small>SETTLED LOAD / ONLINE CAPACITY</small>
      <h2>{mw(fuel.draw || 0)} / {mw(capacity)}</h2>
    </div>
    <div>
      <small>PLANNED DEMAND</small>
      <h2>{mw(projected)}</h2>
    </div>
    <div>
      <small>PROJECTED ENDURANCE</small>
      <h2>
        {hours == null
          ? '—'
          : hours.toLocaleString('en-US', { maximumFractionDigits: 1 }) + ' h'}
      </h2>
    </div>
  </div>
  <progress
    aria-label="Planned generator utilization"
    max={capacity || 1}
    value={projected}
  ></progress>
  {#if projected > capacity + 1e-8}<p role="alert">
      Demand exceeds online capacity. Some loads may lose power.
    </p>{/if}
  <small>
    Estimate assumes full grants at rated demand and constant fuel efficiency.
    Last settlement {new Date(Number(grid.last_settled_ms)).toLocaleString()}.
  </small>
  <div class="bus">
    {#each generators as g, i}<div>
        <small class={g.value.online ? 'live' : ''}>
          Generator {i + 1} · {g.value.online ? 'Online' : 'Offline'}
        </small>{mw(Number(g.value.max_output_mw) / 1e9)} · {types[
          g.value.fuel_type
        ] || '—'}
      </div>{/each}
    {#each grid.bays.contents as b, i}<div>
        <small class={b.value.online ? 'live' : ''}>
          Fuel bay {i + 1} · {b.value.online ? 'Online' : 'Offline'}
        </small>{mass(Number(b.value.fuel.quantity) / 1e9)} · {types[
          b.value.fuel.fuel_type
        ] || 'Empty'}
      </div>{/each}
  </div>
</section>
<div class="controls">
  {#each ['Standby', 'Industrial', 'Full operation'] as mode}<button
      onclick={() => preset(mode)}
    >
      {mode}
    </button>{/each}
  <button onclick={() => setDraft({})}>Reset</button>
  <button
    class="primary"
    disabled={!canReviewPower || !changes.length}
    onclick={() => review({ changes, projected: mw(projected), hours })}
  >
    Review {changes.length}
    {changes.length === 1 ? 'change' : 'changes'}{native ? ' in Brave ↗' : ''}
  </button>
  {#if message}<p class="feedback" role="status">{message}</p>{/if}
</div>
<small>
  Standby requests command, docking, storage, hatch and stellar array only.
  Industrial adds production and nursery equipment while preserving other
  requests. Full operation requests every load.
</small>
{#if !native || ship.snapshot}{@render hint()}{/if}
<div class="deck">
  <small>
    Select a module to stage its power request. Review changes before signing.
  </small>
  {#each groups as [name, modules]}
    <h2>
      {name} <span>{mw(modules.reduce((n, m) => n + draw(m), 0))} drawn</span>
    </h2>
    <div class="tiles">
      {#each modules as m (m.key)}
        <button
          class={['module ta-tile', { pending: isPending(m) }]}
          role="switch"
          aria-checked={wanted(m)}
          aria-label={title(m) +
            ' power request ' +
            m.key +
            ', ' +
            grantStatus(m) +
            ', drawing ' +
            mw(draw(m)) +
            (isPending(m) ? ', pending' : '')}
          title={title(m) +
            ' · ' +
            grantStatus(m) +
            ' · Drawing ' +
            mw(draw(m)) +
            ' of ' +
            mw(demand(m)) +
            ' rated'}
          onclick={() => setDraft({ ...draft, [m.key]: !wanted(m) })}
        >
          <span class="topline">
            <span>{isPending(m) ? 'Pending' : grantStatus(m)}</span>#{String(
              m.key,
            ).slice(-5)}
          </span>
          <span class="artwork">{@render icon(part(m)?.data.type_id)}</span>
          <strong>{title(m)}</strong>
          <span class="reading">
            <span class="toggle"></span>{demand(m).toFixed(3)} MW
            <span>{wanted(m) ? 'On' : 'Off'}</span>
          </span>
          {#if demand(m) > 0}<span
              class="meter"
              style:--grant={Math.min(100, (draw(m) / demand(m)) * 100) + '%'}
            ></span>{/if}
        </button>
      {/each}
    </div>
  {/each}
</div>

<style>
  .bus,
  .controls {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
  }
  .bus > div {
    flex: 1;
    min-width: 145px;
    margin-top: 8px;
  }
  .controls {
    position: sticky;
    top: 0;
    background: var(--canvas);
    padding: 12px 0;
    z-index: 2;
  }
  .controls button {
    font-size: 13px;
    padding: 8px;
  }
  .primary {
    margin-left: auto;
  }
  .feedback {
    flex-basis: 100%;
    margin: 0;
    overflow-wrap: anywhere;
  }

  .deck {
    padding: 16px 0;
    background: radial-gradient(ellipse at 12% 35%, #70342338, transparent 70%);
  }
  .deck h2 {
    display: flex;
    align-items: center;
    gap: 14px;
    font: 14px monospace;
    text-transform: uppercase;
    letter-spacing: 1px;
    margin: 22px 0 8px;
    color: #efe8d9;
  }
  .deck h2 span {
    font-size: 11px;
    color: #b9b5ad;
    letter-spacing: 0;
  }
  .deck h2::after {
    content: '';
    flex: 1;
    height: 1px;
    background: #d8cab440;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 158px), 1fr));
    gap: 10px;
  }
  .module {
    position: relative;
    isolation: isolate;
    display: grid;
    grid-template-rows: auto 1fr auto 1fr;
    justify-items: center;
    width: 100%;
    aspect-ratio: 1;
    min-height: 178px;
    padding: 10px;
    border: 1px solid #e4d7be30;
    border-radius: 0;
    background: #211912a8;
    color: #faf3e6;
    font: 12px monospace;
    text-transform: uppercase;
    --signal: #b4afa7;
    --line: #f4ead280;
  }
  .module[aria-checked='true'] {
    --signal: #ff6b2b;
  }
  .module.pending {
    --line: #ffb459;
    background: #48281788;
  }
  .topline,
  .reading {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .topline {
    justify-content: space-between;
    font-size: 10px;
    opacity: 0.76;
  }
  .pending .topline span {
    background: #ffc271;
    color: #281100;
    padding: 1px 3px;
  }
  .artwork {
    align-self: center;
    display: grid;
    place-items: center;
    min-height: 60px;
  }
  .artwork :global(img) {
    width: 56px;
    height: 56px;
    object-fit: contain;
    filter: grayscale(1) brightness(1.35);
  }
  strong {
    font: bold 13px/1.2 monospace;
    letter-spacing: 0.6px;
    padding: 0 6px;
    min-height: 32px;
    text-wrap: balance;
  }
  .reading {
    align-self: end;
    color: var(--signal);
  }
  .reading span:last-child {
    margin-left: auto;
    font-size: 11px;
  }
  .toggle {
    width: 15px;
    height: 27px;
    border: 1px solid;
    padding: 2px;
    background: var(--well);
  }
  .toggle::before {
    content: '';
    display: block;
    height: 10px;
    background: currentColor;
    transform: translateY(11px);
  }
  [aria-checked='true'] .toggle::before {
    transform: none;
    box-shadow: 0 0 7px #ff5b1c88;
  }
  .meter {
    position: absolute;
    right: 6px;
    top: 24%;
    height: 48%;
    width: 4px;
    background: linear-gradient(
      to top,
      currentColor var(--grant),
      #8884 var(--grant)
    );
    opacity: 0.45;
    mask: repeating-linear-gradient(black 0 4px, transparent 4px 6px);
  }
  .module:is(:hover:enabled, :focus-visible) {
    background: #fffdf6;
    color: #171617;
    --signal: #585652;
    border-color: #fffdf6;
    outline: 1px solid #fffdf6;
    outline-offset: 2px;
  }
  .module[aria-checked='true']:is(:hover, :focus-visible) {
    --signal: #bf3900;
  }
  .module:is(:hover, :focus-visible) .artwork :global(img) {
    filter: grayscale(1) contrast(1.4);
  }
  .controls button {
    border-radius: 0;
    font: 12px monospace;
    text-transform: uppercase;
  }
  .controls .primary {
    background: #411f14;
    color: #ff9058;
    border-color: #ff7135;
    padding-right: 25px;
    background-image: repeating-linear-gradient(
      120deg,
      transparent 0 5px,
      #ff7235 5px 9px
    );
    background-size: 13px 100%;
    background-repeat: no-repeat;
    background-position: right;
  }
  .controls button:hover:enabled {
    background: #fffaf0;
    color: #171617;
    border-color: #fffaf0;
  }
</style>
