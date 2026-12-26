<script>
  import types from './types.json'
  function equipment(s) {
    return s.equipment
      .map((id) => (String(id) === '98662' ? 'DES' : types[id]))
      .filter(Boolean)
  }
  let {
    fleet,
    profiles,
    customize,
    fleetWallet,
    fleetSeen,
    fleetSaved,
    scanning,
    scanned,
    scanError,
    busy,
    selectShip,
    pubArt,
    pubId,
    volume,
    short,
    native,
    skipIntro,
    last,
    rescan,
    toggle,
  } = $props()
  import { readLocal } from './localFleet.mjs'
  let editing = $state.raw(null),
    nickname = $state(''),
    art = $state(''),
    issue = $state(''),
    editor,
    loading = $state(false)
  let historyDialog
  let samples = $derived(editing ? readLocal('rates:' + editing.id, []) : [])
  let peak = $derived(Math.max(0, ...samples.map((s) => s.rate)))
  let favorites = $state(false)
  let needsFuel = $state(false)
  const low = (s) => s.empty || (s.seconds != null && s.seconds <= 86400)
  const fuelOrder = (s) => s.empty ? 0 : s.seconds
  function save(id, values) {
    try {
      customize(id, { ...profiles[id], ...values })
      issue = ''
      return true
    } catch {
      issue = 'Could not save locally. Try a smaller image.'
      return false
    }
  }
  function edit(s) {
    editing = s
    nickname = profiles[s.id]?.name || ''
    art = profiles[s.id]?.art || ''
    issue = ''
    editor.showModal()
  }
  function upload(e) {
    const file = e.target.files[0]
    if (!file) return
    if (
      !['image/jpeg', 'image/png', 'image/webp'].includes(file.type) ||
      file.size > 2500000
    ) {
      issue = 'Choose PNG, JPEG or WebP under 2.5 MB.'
      return
    }
    const reader = new FileReader()
    const target = editing
    loading = true
    reader.onload = () => {
      if (editing === target) {
        art = reader.result
        issue = ''
      }
    }
    reader.onerror = () => (issue = 'Image unavailable.')
    reader.onloadend = () => (loading = false)
    reader.readAsDataURL(file)
  }
  let filter = $state('')
  let cards = $derived(
    fleet
      .filter((s) => !favorites || profiles[s.id]?.favorite)
      .filter((s) => !needsFuel || low(s))
      .filter((s) =>
        [profiles[s.id]?.name, s.title, s.gameId, s.id, s.via, ...equipment(s)]
          .join(' ')
          .toLowerCase()
          .includes(filter.trim().toLowerCase()),
      )
      .sort(
        (a, b) =>
          (needsFuel ? fuelOrder(a) - fuelOrder(b) : 0) ||
          Number(!!profiles[b.id]?.favorite) -
            Number(!!profiles[a.id]?.favorite) ||
          Number(b.id === last) - Number(a.id === last) ||
          a.title.localeCompare(b.title),
      ),
  )
</script>

<div class="mast">
  <div>
    <small class="live">STILLNESS / SUI TESTNET</small>
    <h1>Fleet</h1>
    {#if fleetWallet}<small title={fleetWallet}>
        {short(fleetWallet)} · {fleet.length} structures
      </small>{/if}
    {#if fleetSeen}<small>
      {fleetSaved ? 'Saved scan' : 'Last scanned'} · {new Date(fleetSeen).toLocaleString()}
    </small>{/if}
  </div>
  {#if fleetWallet}
    <input
      type="search"
      aria-label="Filter fleet"
      placeholder="Search fleet or equipment"
      bind:value={filter}
    />
    <button aria-pressed={favorites} onclick={() => (favorites = !favorites)}>
      {favorites ? '★ Favourites only' : '☆ Favourites'}
    </button>
    <button disabled={scanning || busy} onclick={rescan}>Rescan</button>
  {/if}
</div>
{#if scanning}<p role="status">Checking wallet and character holdings…</p>{/if}
{#if scanError}<p role="alert">{scanError}</p>{/if}
{#if fleetWallet && !cards.length && (scanned || fleet.length) && !scanning}<p>
    {fleet.length || filter || favorites || needsFuel
      ? 'No matching structures.'
      : 'No accessible Stillness structures found.'}
  </p>{/if}
{#if fleet.length}
  <div class="metrics">
    <article>
      <small>GRID ONLINE</small><strong>
        {fleet.filter((s) => s.online).length} / {fleet.length}
      </strong>
    </article>
    <article>
      <small>FUEL ≤ 24 H</small><strong>{fleet.filter(low).length}</strong>
    </article>
    <article>
      <small>ENDURANCE UNKNOWN</small><strong>
        {fleet.filter((s) => s.seconds == null && !s.empty).length}
      </strong>
    </article>
    <article>
      <small>FREE STORAGE</small><strong>
        {volume(fleet.reduce((n, s) => n + s.capacity - s.used, 0))} m³
      </strong>
    </article>
  </div>
  <button aria-pressed={needsFuel} onclick={() => (needsFuel = !needsFuel)}>
    Low fuel only
  </button>
{/if}
{#if issue && !editing}<p role="alert">{issue}</p>{/if}
<div class="ships">
  {#each cards as s (s.id)}
    <div class="card">
      <button disabled={busy} onclick={() => selectShip(s.id)} class="vessel">
        {#if profiles[s.id]?.art || s.id === pubId}<img
            src={profiles[s.id]?.art || pubArt}
            alt=""
          />{/if}
        <small class={s.online ? 'live' : ''}>
          {s.online == null
            ? 'Grid unknown'
            : s.online
              ? '● Grid online'
              : '○ Grid offline'}{s.id === last ? ' · Last opened' : ''}
        </small>
        <h2>{profiles[s.id]?.name || s.title} ↗</h2>
        <small>{s.via} · {s.gameId}</small>
        {#if s.id !== pubId && equipment(s).length}
          <small title={equipment(s).join(', ')}>
            {equipment(s).slice(0, 3).join(' · ')}{equipment(s).length > 3
              ? ' +' + (equipment(s).length - 3)
              : ''}
          </small>
        {/if}
        <div class="readings">
          <div>
            <small>Fuel estimate</small>{s.seconds == null
              ? '—'
              : (s.seconds / 3600).toLocaleString('en-US', {
                  maximumFractionDigits: 1,
                }) + ' h'}
          </div>
          <div>
            <small>Storage</small>{s.capacity
              ? volume(s.used) + ' / ' + volume(s.capacity) + ' m³'
              : '—'}
          </div>
        </div>
        {#if s.capacity}<progress value={s.used} max={s.capacity}
          ></progress>{/if}
      </button>
      {#if low(s)}<p role="status">
          {s.empty ? 'No fuel in online bays' : 'Refuel within 24 hours'}
        </p>{/if}
      <div class="actions">
        <button
          aria-pressed={!!profiles[s.id]?.favorite}
          aria-label={'Favourite ' + s.title}
          onclick={() => save(s.id, { favorite: !profiles[s.id]?.favorite })}
        >
          {profiles[s.id]?.favorite ? '★' : '☆'}
        </button>
        <button onclick={() => edit(s)}>Customise</button>
        <button
          onclick={() => {
            editing = s
            issue = ''
            historyDialog.showModal()
          }}
        >
          Fuel history
        </button>
      </div>
    </div>
  {/each}
</div>
<dialog
  bind:this={editor}
  onclose={() => {
    editing = null
    issue = ''
  }}
>
  <h2>{editing?.title}</h2>
  <small>Saved on this device for this app or browser origin.</small>
  <label>Nickname<input maxlength="60" bind:value={nickname} /></label>
  <input
    type="file"
    aria-label="Custom artwork"
    accept="image/png,image/jpeg,image/webp"
    onchange={upload}
  />
  {#if art}<img class="preview" src={art} alt="Custom artwork" /><button
      onclick={() => (art = '')}
    >
      Remove artwork
    </button>{/if}
  {#if issue}<p role="alert">{issue}</p>{/if}
  <div class="actions">
    <button onclick={() => editor.close()}>Cancel</button><button
      class="primary"
      disabled={loading}
      onclick={() => {
        if (save(editing.id, { name: nickname.trim(), art })) editor.close()
      }}
    >
      Save locally
    </button>
  </div>
</dialog>
<dialog bind:this={historyDialog} onclose={() => (editing = null)}>
  <h2>{editing?.title} · Fuel history</h2>
  <small>
    Estimated kg/h · Local samples from scans and open structure readings
  </small>
  {#if samples.length}
    <div class="chart">
      {#each samples as sample}
        <div
          class="bar"
          title={new Date(sample.time).toLocaleString() +
            ' · ' +
            sample.rate.toFixed(2) +
            ' kg/h'}
          style:height={Math.max(1, (sample.rate / peak) * 100) + '%'}
        ></div>
      {/each}
    </div>
    <small>Oldest to newest · Peak {peak.toFixed(2)} kg/h</small>
    <details>
      <summary>Sample times</summary>{#each samples as sample}<small>
          {new Date(sample.time).toLocaleString()} · {sample.rate.toFixed(2)} kg/h
        </small>{/each}
    </details>
  {:else}<p>No consumption estimate recorded yet.</p>{/if}
  <button onclick={() => historyDialog.close()}>Close</button>
</dialog>
{#if native}<label>
    <input type="checkbox" checked={!skipIntro} onchange={toggle} /> Play boot sequence
    at startup
  </label>{/if}

<style>
  .card {
    display: flex;
    flex-direction: column;
    background: var(--panel);
    min-width: 0;
  }
  .vessel {
    flex: 1;
    width: 100%;
  }
  .actions {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    padding: 9px;
  }
  .actions button {
    font-size: 13px;
    padding: 7px 10px;
  }
  button[aria-pressed='true'] {
    color: var(--amber);
    border-color: var(--amber);
  }
  .preview {
    display: block;
    width: 100%;
    height: 130px;
    float: none;
    margin: 10px 0;
  }
  .chart {
    height: 130px;
    background: var(--canvas);
    display: flex;
    align-items: end;
    gap: 2px;
    margin: 16px 0;
  }
  .bar {
    background: var(--mint);
    flex: 1;
    max-width: 32px;
  }
  .card p {
    margin: 8px;
  }
  dialog button {
    margin-top: 10px;
  }

  .mast,
  .readings {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
  }
  .mast {
    margin: 28px 0 18px;
  }
  .mast > div {
    margin-right: auto;
  }
  .mast input {
    max-width: 320px;
  }
  .ships {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(315px, 100%), 1fr));
    gap: 14px;
    margin: 18px 0;
  }
  .vessel {
    position: relative;
    isolation: isolate;
    text-align: left;
    background: var(--panel);
    border-top: 2px solid var(--amber);
    padding: 19px;
    overflow-wrap: anywhere;
    align-content: start;
  }
  .vessel:hover {
    background: var(--raised);
  }
  .vessel img {
    position: absolute;
    top: 0;
    right: 0;
    width: 54%;
    height: 100px;
    margin: 0;
    object-fit: cover;
    z-index: -1;
    mask-image: linear-gradient(to right, transparent, #000);
    opacity: 0.62;
  }
  h2 {
    font-size: 21px;
    text-shadow: 0 1px 5px #000;
    margin-bottom: 3px;
  }
  .readings {
    border-top: 1px solid var(--border);
    margin-top: 20px;
    padding-top: 12px;
    justify-content: space-between;
    font: 14px monospace;
  }
  progress {
    margin: 14px 0 0;
    accent-color: var(--amber);
    height: 5px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 18px 0;
    color: var(--muted);
    font-size: 13px;
  }
  label input {
    min-width: auto;
    flex: none;
    accent-color: var(--amber);
  }
</style>
