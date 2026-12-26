<script>
  import { onMount } from 'svelte'
  import { getWallets } from '@wallet-standard/app'
  import { mass } from '../src/cargo.mjs'
  import { dockedShip, readDockingExchange } from '../src/chain.mjs'
  import { eve, priceOf, readOffers, splitLots } from '../src/shop.mjs'
  import { purchase, settled, wallets } from '../src/wallet.mjs'

  let { structure, reading, refresh } = $props()
  const registry = getWallets()
  const stages = {
    ownership: 'Checking your ship…', simulation: 'Testing the purchase…',
    handoff: 'Opening EVE Vault…', approval: 'Approve the purchase in EVE Vault.',
  }
  let vault = $state.raw(null)
  let account = $state.raw(null)
  let amounts = $state({})
  let picks = $state({})
  let busy = $state(false)
  let message = $state('')
  let failed = $state(false)

  const products = $derived(readOffers(reading?.actions).map((offer) => {
    const stacks = reading.bays.find((bay) => bay.key === offer.bay)?.rows
      ?.filter((row) => row.type_id === offer.type && BigInt(row.quantity) >= offer.base) ?? []
    const item = stacks.find((row) => row.variant_id === picks[offer.type]) ?? stacks[0]
    return { offer, stacks, item, left: item ? Number(BigInt(item.quantity) / offer.base) : 0 }
  }))

  const show = ({ base }, amount) => base === 1n ? amount.toLocaleString() : mass(amount)

  function total(offer, left) {
    const amount = Number(amounts[offer.type] ?? 1)
    try {
      splitLots(offer, amount)
      return amount <= left ? priceOf(offer, amount) : null
    } catch { return null }
  }

  function explain(error) {
    const text = String(error?.message ?? error)
    if (/insufficient balance/i.test(text)) return 'You do not have enough EVE.'
    if (/InsufficientGas|gas (coin|payment|object)/i.test(text)) return 'You need a little SUI for the network fee.'
    if (/ENotDocked/.test(text)) return 'Your ship is not docked any more.'
    if (/EOverCapacity/.test(text)) return 'Your ship does not have enough storage space.'
    if (/EInsufficientQuantity/.test(text)) return 'That is more than is left. Refresh the stock.'
    if (/EWrongAmount|EUnknownAction/.test(text)) return 'The offer has changed. Refresh and try again.'
    if (/reject|denied|cancel/i.test(text)) return 'You cancelled the purchase.'
    return text
  }

  function detect() {
    vault = wallets().find((wallet) => /eve.?vault/i.test(wallet.name)) ?? null
    if (!vault) account = null
  }

  async function run(work) {
    if (busy) return
    busy = true
    failed = false
    message = ''
    try { await work() } catch (error) {
      failed = true
      message = explain(error)
      console.error('Shop action failed', error)
    } finally { busy = false }
  }

  const connect = () => run(async () => {
    const { accounts } = await vault.features['standard:connect'].connect()
    account = accounts.find((entry) => entry.chains.includes('sui:testnet')) ?? null
    if (!account) throw Error('Choose a Stillness account on Sui testnet in EVE Vault.')
  })

  const order = ({ offer, item }) => run(async () => {
    const amount = Number(amounts[offer.type] ?? 1)
    message = 'Looking for your ship…'
    const { docked } = await readDockingExchange(structure)
    const ship = await dockedShip(docked, account.address)
    if (!ship) throw Error('Dock your ship at the pub first.')
    const [bay] = ship.stores.toSorted((a, b) => Number(b.capacity - b.used) - Number(a.capacity - a.used))
    if (!bay) throw Error('Your ship has no on-chain storage. It needs a Docking Exchange Storage module to receive goods.')
    const digest = await purchase({ wallet: vault, account }, structure,
      { ship, bay: bay.key, offer, amount, item }, (stage) => { message = stages[stage] })
    message = 'Checking the purchase…'
    try { await settled(digest) } catch (error) {
      throw Error('Check transaction ' + digest + '. ' + error.message)
    }
    message = 'Bought ' + show(offer, amount) + ' ' + offer.name + ' for ' + eve(priceOf(offer, amount)) +
      ' EVE. It is in the storage of ' + ship.title + '.'
    void refresh()
  })

  onMount(() => {
    detect()
    const offs = [registry.on('register', detect), registry.on('unregister', detect)]
    return () => { for (const off of offs) off() }
  })
</script>

<section id="shop" aria-labelledby="shop-heading">
  <div class="stock-head">
    <div>
      <h2 id="shop-heading">Shop</h2>
      <p>{products.length
        ? 'Dock, pay in EVE and the goods go straight into your ship’s on-chain storage.'
        : reading ? 'The shop is closed right now.' : 'Checking the offers…'}</p>
    </div>
    {#if products.length}
      <div class="tools">
        {#if account}<span class="wallet-help">EVE Vault connected</span>
        {:else if vault}<button onclick={connect} disabled={busy}>Connect EVE Vault</button>
        {:else}<span class="wallet-help">To buy, open this page in a browser with EVE Vault.</span>{/if}
      </div>
    {/if}
  </div>
  {#if message}<p class="notice" role={failed ? 'alert' : 'status'}>{message}</p>{/if}
  {#if products.length}
    <div class="menu">
      {#each products as product (product.offer.type)}
        {const { offer, stacks, item, left } = $derived(product)}
        {const price = $derived(total(offer, left))}
        <article>
          <h3>{offer.name}</h3>
          <p>{eve(offer.price)} EVE {offer.base === 1n ? 'each' : 'per kg'}</p>
          {#if item}
            <p>{show(offer, left)} in stock</p>
            {#if stacks.length > 1}
              <label>Variant
                <select value={item.variant_id} onchange={(event) => { picks[offer.type] = event.currentTarget.value }}>
                  {#each stacks as stack (stack.variant_id)}<option value={stack.variant_id}>{stack.variant_id}</option>{/each}
                </select>
              </label>
            {/if}
            <label>{offer.base === 1n ? 'Amount' : 'Amount in kg'}
              <input type="number" min="1" max={left} step="1" disabled={busy}
                bind:value={() => amounts[offer.type] ?? 1, (value) => { amounts[offer.type] = value }} />
            </label>
            <button disabled={busy || !account || price === null} onclick={() => order(product)}>
              {price === null ? 'Choose a valid amount' : 'Buy for ' + eve(price) + ' EVE'}
            </button>
          {:else}<p>Sold out</p>{/if}
        </article>
      {/each}
    </div>
  {/if}
</section>

<style>
  label { display: grid; gap: 4px; width: 100%; color: var(--muted); font-size: .85rem; }
  select { min-height: 42px; padding: 6px; background: var(--panel); color: inherit; border: 1px solid var(--line); font: inherit; }
</style>
