<script>
  import { onMount } from 'svelte'
  import { activity } from './chain.mjs'
  import { mass } from './cargo.mjs'
  import types from './types.json'
  let { ship, overview, navigate, fuel, volume, label } = $props()
  let rows = $state.raw([]),
    cursor = $state(null),
    loading = $state(false),
    error = $state(''),
    filter = $state('All')
  const actions = {
    ItemMinted: 'Received from game',
    ItemBurned: 'Sent to game',
    ItemWithdrawn: 'Withdrawn',
    ItemDeposited: 'Deposited',
  }
  let visible = $derived(
    overview
      ? rows.slice(0, 4)
      : rows.filter((r) => filter === 'All' || r.category === filter),
  )
  let unpowered = $derived(
    ship.grid?.modules.contents.filter(
      ({ value: v }) =>
        v.desired_online &&
        Number(v.module_spec?.power_req) > 0 &&
        !Number(v.active_draw_at_last_settled),
    ) || [],
  )
  const mw = (value) => Number((Number(value) / 1e9).toFixed(5)) + ' MW'
  function describe(type, d) {
    const module = ship.components.find((c) => c.key === d.module_id)
    const name = module ? label(module) : 'Module'
    if (Object.hasOwn(actions, type) && d.key) {
      const store = ship.stores.find((s) => s.key === d.component_id)
      const item = ship.stores
        .flatMap((s) => s.rows || [])
        .find(
          (x) =>
            x.type_id === d.key.type_id && x.variant_id === d.key.variant_id,
        )
      const amount =
        item?.decimals == 9
          ? mass(Number(d.quantity) / 1e9)
          : item?.decimals == 0
            ? BigInt(d.quantity).toLocaleString('en-US')
            : d.quantity + ' base units'
      return [
        'Cargo',
        actions[type] +
          ' · ' +
          (types[d.key.type_id] || d.key.type_id) +
          ' · ' +
          amount,
        (store?.type_id == '98662' ? 'DES ' : 'Container ') +
          d.component_id +
          ' · Variant ' +
          d.key.variant_id,
      ]
    }
    switch (type) {
      case 'FuelAdded':
        return [
          'Power',
          'Fuel added · ' + mass(Number(d.amount) / 1e9),
          types[d.fuel_type],
        ]
      case 'MetadataChanged':
        return ['Structure', 'Metadata updated', d.name]
      case 'DrawChanged':
        return [
          'Power',
          name + ' draw · ' + mw(d.active_draw),
          'Power draw changed',
        ]
      case 'PowerSpecChanged':
        return [
          'Power',
          name + ' requirement · ' + mw(d.power_req),
          'Power requirement changed',
        ]
      case 'DesiredStateChanged':
        return ['Power', name + ' · Requested ' + (d.online ? 'on' : 'off')]
      case 'GeneratorOutputChanged':
        return ['Power', 'Generator limit · ' + mw(d.max_output_mw)]
      default:
        return ['Structure', type.replace(/([a-z])([A-Z])/g, '$1 $2')]
    }
  }
  async function more() {
    if (loading) return
    loading = true
    error = ''
    try {
      const page = await activity(ship.id, cursor)
      const next = []
      for (const tx of page.nodes.reverse()) {
        const events = tx.effects?.events
        function record([category, title, note]) {
          next.push({
            category,
            title,
            note,
            time: tx.effects?.timestamp,
            sender: tx.sender?.address,
            digest: tx.digest,
          })
        }
        if (tx.effects?.status !== 'SUCCESS') continue
        for (const { contents } of events?.nodes || []) {
          if (contents?.json?.entity_id === ship.id)
            record(
              describe(contents.type.repr.split('::').pop(), contents.json),
            )
        }
        if (events?.pageInfo.hasNextPage)
          record([
            'Structure',
            'Additional events omitted',
            'First 20 events inspected for this transaction',
          ])
      }
      rows = [...rows, ...next]
      cursor = page.pageInfo.hasPreviousPage ? page.pageInfo.startCursor : null
    } catch (err) {
      error = err.message
    } finally {
      loading = false
    }
  }
  onMount(() => {
    if (!ship.snapshot) more()
  })
</script>

<div class={overview ? 'brief' : 'timeline'}>
  {#if overview}
    <section>
      <small>CAPTAIN’S OVERVIEW</small>
      <h2>
        {ship.manifest?.name || 'Structure access'}{ship.manifest
          ? ' · ' + ship.manifest.members.length + ' members'
          : ''}
      </h2>
      {#each ship.stores as s, i}
        <button class="store" onclick={() => navigate(0, i)}>
          {String(s.type_id) === '98662'
            ? 'DES ' +
              String.fromCharCode(
                65 +
                  ship.stores
                    .filter((x) => String(x.type_id) === '98662')
                    .indexOf(s),
              )
            : s.label || 'Container ' + (i + 1)}
          <span>{volume(BigInt(s.capacity) - BigInt(s.used))} m³ free ↗</span>
          <progress max={Number(s.capacity) || 1} value={Number(s.used)}
          ></progress>
        </button>
      {:else}<p>No on-chain storage.</p>{/each}
      {#if ship.grid}
        <h2>Engineering</h2>
        {#if !ship.grid.on_at_last_settled}<p>
            Grid offline at last settlement.
          </p>
        {:else if unpowered.length}<p>
            {unpowered.length} requested modules without a power grant.
          </p>
        {:else}<p>All requested loads supplied at last settlement.</p>{/if}
        {#if fuel.seconds != null}<small>
            Estimated depletion at steady load
          </small>
          <p>
            {new Date(Date.now() + fuel.seconds * 1000).toLocaleString()}
          </p>{/if}
        <button onclick={() => navigate(1)}>Engineering ↗</button>
      {/if}
    </section>
  {/if}
  <section>
    <div class="bar">
      <h2>{overview ? 'Recent activity' : 'Activity timeline'}</h2>
      {#if overview}<button onclick={() => navigate(7)}>View timeline ↗</button>
      {:else}<select aria-label="Activity category" bind:value={filter}>
          {#each ['All', 'Cargo', 'Power', 'Structure'] as category}<option>
              {category}
            </option>{/each}
        </select>{/if}
    </div>
    {#if ship.snapshot}<p>Refresh the structure to load live activity.</p>
    {:else}
      {#each visible as entry}
        <details>
          <summary>
            <small>
              {entry.time
                ? new Date(entry.time).toLocaleString()
                : 'Time unavailable'} · {entry.category}
            </small>{entry.title}
          </summary>
          {#if entry.note}<p>{entry.note}</p>{/if}
          <small>Sender</small><code>{entry.sender || 'Unavailable'}</code>
          <small>Transaction</small><code>{entry.digest}</code>
        </details>
      {:else}{#if !loading && !error}<p>
            No matching structure events in the loaded transactions.
          </p>{/if}{/each}
      {#if error}<p role="alert">{error}</p>{/if}
      {#if loading}<p>Reading Sui activity…</p>
      {:else if error || (!overview && cursor)}<button onclick={more}>
          {error ? 'Retry' : 'Load older transactions'}
        </button>{/if}
    {/if}
  </section>
</div>

<style>
  .brief {
    display: grid;
    grid-template-columns: 1fr 1.2fr;
    gap: 14px;
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }
  .store {
    width: 100%;
    text-align: left;
    margin-bottom: 8px;
  }
  .store span {
    float: right;
    color: var(--mint);
  }
  progress {
    margin: 8px 0 0;
  }
  details {
    border-left: 2px solid var(--amber);
    padding-left: 14px;
    margin: 16px 0;
  }
  summary {
    margin: 0;
    list-style: none;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  summary:hover,
  details[open] summary {
    color: var(--amber);
  }
  code {
    margin-bottom: 10px;
  }
  @media (max-width: 800px) {
    .brief {
      display: block;
    }
  }
</style>
