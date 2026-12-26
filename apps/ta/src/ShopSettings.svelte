<script>
  import { eve, offers, parsePrice, readOffers } from './shop.mjs'
  import { mass } from './cargo.mjs'

  let { ship, depots, docking, review, canEdit, native, busy, message } = $props()
  // The parent remounts this for each reading of the structure.
  // svelte-ignore state_referenced_locally
  const selling = readOffers(ship.actions)
  // svelte-ignore state_referenced_locally
  let bay = $state(selling[0]?.bay ?? depots[0]?.key)
  let rows = $state(offers.map((offer) => {
    const current = selling.find((entry) => entry.type === offer.type)
    return {
      offer,
      // Fuel in the storage may be the pub's own reserve, so it starts switched off.
      on: selling.length ? !!current : offer.base === 1n,
      price: eve((current ?? offer).price),
    }
  }))
  let error = $state('')
  const locked = $derived(native || !canEdit)

  function stock({ type, base }) {
    const store = depots.find((depot) => depot.key === bay)
    const total = (store?.rows ?? []).filter((row) => row.type_id === type)
      .reduce((sum, row) => sum + BigInt(row.quantity), 0n)
    return base === 1n ? String(total) : mass(Number(total) / 1e9)
  }

  function save(event) {
    event.preventDefault()
    error = ''
    try {
      const chosen = rows.filter((row) => row.on)
        .map(({ offer, price }) => ({ ...offer, price: parsePrice(price), stock: stock(offer) }))
      if (!chosen.length) throw Error('Switch on a product, or close the shop.')
      review({ shop: { bay, selling: chosen } })
    } catch (reason) {
      error = reason.message
    }
  }
</script>

<section>
  <h2>Shop {selling.length ? '· open' : '· closed'}</h2>
  <p>Docked visitors pay in EVE and get the goods in one step. EVE goes to your wallet.</p>
  {#if docking.who !== 'everyone'}<p>Docking is not open to everyone. See Access.</p>{/if}
  <form onsubmit={save}>
    <label>Sell from
      <select bind:value={bay} disabled={locked}>
        {#each depots as depot (depot.key)}<option value={depot.key}>DES {depot.key}</option>{/each}
      </select>
    </label>
    {#each rows as row (row.offer.type)}
      <div class="row">
        <label class="product">
          <input type="checkbox" bind:checked={row.on} disabled={locked} />
          <span>{row.offer.name}<small>{stock(row.offer)} in this DES</small></span>
        </label>
        <label class="price">
          <input inputmode="decimal" aria-label={'Price of ' + row.offer.name} bind:value={row.price} disabled={locked || !row.on} />
          EVE {row.offer.base === 1n ? 'each' : 'per kg'}
        </label>
      </div>
    {/each}
    <p>Buyers can take everything of a product that is on sale from this DES.</p>
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="actions">
      {#if native}
        <button type="button" disabled={busy} onclick={() => review({ shop: null })}>Edit in Brave ↗</button>
      {:else}
        <button class="primary" disabled={locked}>{selling.length ? 'Review changes' : 'Review opening'}</button>
        {#if selling.length}
          <button type="button" disabled={!canEdit} onclick={() => review({ shop: { bay, selling: [] } })}>Close shop</button>
        {/if}
      {/if}
    </div>
  </form>
  {#if message}<p role="status">{message}</p>{/if}
</section>

<style>
  form { display: block; }
  .row { align-items: center; gap: 12px; flex-wrap: wrap; }
  .product, .price { display: flex; align-items: center; gap: 10px; }
  .product input { flex: none; min-width: 0; width: 18px; height: 18px; accent-color: var(--amber); }
  .product span { margin: 0; }
  .product small { display: block; }
  .price input { flex: none; min-width: 0; width: 90px; text-align: right; }
  .actions { display: flex; gap: 10px; }
</style>
