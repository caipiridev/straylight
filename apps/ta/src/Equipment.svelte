<script>
  import { summarize } from './sections.mjs'
  let { ship, icon, label } = $props()
  function equipment(ship) {
    const parts = ship.components.filter(
      (c) =>
        c.data?.type_id != null || ['Generator', 'FuelBay'].includes(c.type),
    )
    const installed = new Set(parts.map((c) => c.key))
    const groups = summarize(ship)
      .map((section) => ({
        title: section.title,
        modules: section.modules.filter((m) => installed.delete(m.key)),
      }))
      .filter((group) => group.modules.length)
    if (installed.size)
      groups.push({
        title: groups.length ? 'Other equipment' : 'Equipment',
        modules: parts.filter((c) => installed.has(c.key)),
      })
    return groups.map((group) => {
      const cards = new Map()
      for (const module of group.modules) {
        const key = JSON.stringify([
          module.type,
          module.data.type_id,
          module.label,
          module.state,
        ])
        if (!cards.has(key)) cards.set(key, { module, count: 0, draw: 0 })
        const card = cards.get(key)
        card.count++
        card.draw += module.draw || 0
      }
      return { ...group, cards: [...cards.values()] }
    })
  }
  let groups = $derived(equipment(ship))
</script>

<div class="summary">
  <strong>
    {groups.reduce((n, g) => n + g.modules.length, 0)} installed components
  </strong>
  <small>Power at last settlement</small>
</div>
{#each groups as group}
  <section>
    <h2>{group.title} <small>× {group.modules.length}</small></h2>
    <div class="equipment">
      {#each group.cards as card}
        <div class="part ta-tile">
          {@render icon(card.module.data.type_id)}
          <div>
            <b>
              {card.module.type === 'FuelBay' ? 'Fuel bay' : label(card.module)}
            </b>
            {#if card.module.state}
              <small
                class={['Granted', 'Online'].includes(card.module.state)
                  ? 'live'
                  : ''}
              >
                {card.module.state}{card.draw
                  ? ' · ' + Number(card.draw.toFixed(5)) + ' MW'
                  : ''}
              </small>
            {/if}
          </div>
          {#if card.count > 1}<em>×{card.count}</em>{/if}
        </div>
      {/each}
    </div>
  </section>
{:else}
  <p>No installed equipment found.</p>
{/each}

<style>
  .summary,
  h2,
  .part {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .summary {
    margin: 18px 0;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  section {
    padding: 12px;
    background: transparent;
    border: 0;
    padding: 0;
  }
  h2 {
    font-size: 15px;
    margin: 0 0 10px;
    border-left: 3px solid var(--amber);
    padding-left: 9px;
  }
  .equipment {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(152px, 100%), 1fr));
    gap: 10px;
  }
  .part {
    background: var(--well);
    flex-direction: column;
    text-align: center;
    justify-content: center;
    aspect-ratio: 1;
    color: #faf3e6;
    text-transform: uppercase;
    font: 12px monospace;
    border: 1px solid var(--border);
    padding: 11px;
    min-height: 68px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .part :global(img) {
    margin: 0;
    width: 54px;
    height: 54px;
    filter: grayscale(1) brightness(1.35);
    flex: none;
  }
  em {
    position: absolute;
    right: 8px;
    top: 6px;
    color: var(--amber);
    font: 14px monospace;
  }
</style>
