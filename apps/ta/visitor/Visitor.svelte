<script>
  import AccessCheck from './AccessCheck.svelte'
  import Bar from './Bar.svelte'
  import Shop from './Shop.svelte'
  import { onMount } from 'svelte'
  import { entityId, readDockingExchange } from '../src/chain.mjs'
  import { mass } from '../src/cargo.mjs'
  import types from '../src/types.json'
  import cover from '../src/rusty-thruster.png'
  import fontLicense from '../src/fonts/Oxanium-OFL.txt?url&no-inline'

  const gameId = '1000001838362'
  const structure = entityId(gameId)
  const explorer = 'https://suiscan.xyz/testnet/object/' + structure
  const decimal = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 })
  const timestamp = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })
  let reading = $state.raw(null)
  let pending = $state(false)
  let issue = $state(false)
  let filter = $state('')
  let status = $derived(reading?.access)
  let incomplete = $derived(reading?.bays.some((bay) => bay.rows === null || bay.stale))
  const itemName = ({ type_id }) => types[type_id] || 'Item ' + type_id
  function matching(rows) {
    const term = filter.trim().toLowerCase()
    return rows
      .filter((row) => [itemName(row), row.type_id].some((value) => String(value).toLowerCase().includes(term)))
      .sort((a, b) => itemName(a).localeCompare(itemName(b)))
  }
  function quantity(row) {
    const amount = Number(row.quantity) / 10 ** Number(row.decimals)
    return Number(row.decimals) === 9 ? mass(amount) : decimal.format(amount)
  }
  function volume(raw) {
    const value = Number(raw) / 1e9
    return (value > 0 && value < 0.01 ? '<0.01' : decimal.format(value)) + ' m³'
  }
  async function refresh() {
    if (pending) return
    pending = true
    issue = false
    try {
      const current = await readDockingExchange(structure)
      const checked = new Date()
      const previous = new Map(reading?.bays.map((bay) => [bay.key, bay]))
      const bays = current.bays.map((bay) => {
        if (bay.rows !== null) return { ...bay, balancesChecked: checked, stale: false }
        const cached = previous.get(bay.key)
        if (cached?.rows == null) return bay
        return { ...bay, rows: cached.rows, balancesChecked: cached.balancesChecked, stale: true }
      })
      reading = { ...current, bays, checked }
    } catch (error) {
      console.error('Stillness inventory read failed', error)
      issue = true
    } finally {
      pending = false
    }
  }

  onMount(() => { void refresh() })
</script>

<header>
  <a class="brand" href="#top">
    <svg viewBox="0 0 35 32" width="31" height="28" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
      <path d="M2 3v15l15 11 15-11V3M9 2v12l8 6 8-6V2M17 0v12" />
    </svg>
    <span>Tessier-Ashpool Heavy Industries</span>
  </a>
  <nav aria-label="Pub">
    <a href="#shop">Shop</a>
    <a href="#exchange">Inventory</a>
    <a href="#access">Docking &amp; access</a>
    <a href="#bar">Bar</a>
  </nav>
</header>
<main id="top">
  <div class="hero">
    <img src={cover} alt="Artist’s depiction of The Rusty Thruster and its docking entrance" />
    <div class="intro">
      <div class="eyebrow">STILLNESS / ASSEMBLY {gameId}</div>
      <h1>The Rusty<br />Thruster</h1>
      <p>Cold beer. Hot engines. Bad decisions.</p>
      <a class="hero-action" href="#exchange">Browse exchange inventory ↓</a>
    </div>
  </div>

  <section class="policy" id="access" aria-label="Docking and access">
    <div>
      <div class="eyebrow">DOCKING POLICY</div>
      <strong>{status?.label ?? (issue ? 'Policy unavailable' : 'Awaiting policy read')}</strong>
      <p>{status?.detail ?? (issue ? 'Check docking access in-game.' : 'Checking the structure’s public access settings.')}</p>
      <p class="wallet-help">Dock in-game to trade. The pub’s docking clamp is on the roof of the root section.</p>
    </div>
    {#if !status?.open}<AccessCheck {structure} />{/if}
  </section>

  <Shop {structure} {reading} {refresh} />

  <section id="exchange" aria-labelledby="stock-heading">
    <div class="stock-head">
      <div>
        <h2 id="stock-heading">Exchange inventory</h2>
        <p role="status">{pending
          ? (reading ? 'Refreshing · showing last retrieved balances' : 'Reading Stillness…')
          : reading ? 'Stillness checked ' + timestamp.format(reading.checked) : 'Awaiting inventory read'}</p>
      </div>
      <div class="tools">
        <label><span class="sr-only">Filter items</span><input type="search" placeholder="Filter items" bind:value={filter} /></label>
        <button onclick={refresh} disabled={pending}>Refresh</button>
      </div>
    </div>
    {#if issue}
      <p class="notice" role="alert">
        {reading ? 'Could not refresh Stillness. The balances below are from the last successful read.' : 'Stillness inventory is unavailable. Use Refresh to try again.'}
      </p>
    {:else if incomplete}
      <p class="notice" role="status">Some bay balances could not be refreshed.</p>
    {/if}
    {#if reading?.bays.length}
      <div class="bays">
        {#each reading.bays as bay, index (bay.key)}
          {const rows = $derived(bay.rows ? matching(bay.rows) : null)}
          <article>
            <div class="bay-head">
              <div>
                <h3>Bay {index + 1}</h3>
                <small class="bay-id">Module {bay.key}</small>
              </div>
              <span class={["power", { powered: bay.powered === true }]}>
                {bay.powered === true ? 'Power granted' : bay.powered === false ? 'No power grant' : 'Power unknown'}
              </span>
            </div>
            {#if bay.stale}
              <p class="bay-message saved-balances">Saved balances from {timestamp.format(bay.balancesChecked)}.</p>
            {/if}
            <div class="capacity">
              <label for={'usage-' + bay.key}>Occupied volume</label>
              <span>{volume(bay.used)} / {volume(bay.capacity)}</span>
              <progress id={'usage-' + bay.key} value={bay.used} max={Number(bay.capacity) || 1}></progress>
            </div>
            {#if !rows}
              <p class="bay-message">Balances unavailable. Refresh to retry this bay.</p>
            {:else if !bay.rows.length}
              <p class="bay-message">This bay is empty.</p>
            {:else if !rows.length}
              <p class="bay-message">No items match the filter.</p>
            {:else}
              <table>
                <caption class="sr-only">Bay {index + 1} inventory</caption>
                <thead><tr><th scope="col">Item</th><th scope="col">Quantity</th></tr></thead>
                <tbody>
                  {#each rows as row (row.type_id + '/' + row.variant_id)}
                    <tr>
                      <th scope="row">
                        {itemName(row)}
                        {#if bay.rows.some((other) => other !== row && other.type_id === row.type_id)}
                          <small>Variant {row.variant_id}</small>
                        {/if}
                      </th>
                      <td>{quantity(row)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          </article>
        {/each}
      </div>
    {:else if reading}
      <p class="notice">No Docking Exchange Storage modules were found on the structure.</p>
    {/if}
  </section>
  <Bar />
</main>
<footer>
  <span>Operated by The Outer Rim Coalition</span>
  <div class="footer-links">
    <a href={explorer} target="_blank" rel="noreferrer">View assembly on Sui testnet ↗</a>
    <a href={fontLicense}>Font license</a>
  </div>
</footer>
