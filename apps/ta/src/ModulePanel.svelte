<script>
  import { invoke } from '@tauri-apps/api/core'
  import { moduleGroup } from './modules.mjs'

  let { modules, locked, onchange } = $props()
  let pending = $state('')
  let issue = $state('')
  const groups = $derived(['Sensors', 'Turrets', 'Flight', 'Industry']
    .map((name) => moduleGroup(modules, name)).filter(Boolean))
  const shield = $derived(moduleGroup(modules, 'Shield', 'active'))

  // A mixed group switches on first.
  async function flip({ name, state }) {
    const online = state !== 'on'
    pending = name
    issue = ''
    try {
      const { left, reason } = await invoke('continuity_switch_modules', { group: name, online })
      if (left.length) issue = `Still ${online ? 'off' : 'on'}: ${left.join(', ')}${reason ? ' · ' + reason : ''}`
    } catch (error) { issue = String(error) }
    await onchange()
    pending = ''
  }
</script>

{#if groups.length || shield}
  <section aria-labelledby="modules-heading">
    <div class="head">
      <h2 id="modules-heading">Modules</h2>
      {#if shield}
        <button class={['shield', shield.state]} aria-pressed={shield.state === 'on'} disabled={!!pending || (locked && shield.state === 'on')}
          title="Displacement Shield, for when the ship is parked" onclick={() => flip(shield)}>
          <span class="dot"></span>Shield {pending === 'Shield' ? '…' : shield.state === 'on' ? 'up' : 'down'}
        </button>
      {/if}
    </div>
    <div class="tiles">
      {#each groups as group (group.name)}
        <button class={['ta-tile', group.state]} role="checkbox" title={group.detail}
          aria-checked={group.state === 'mixed' ? 'mixed' : group.state === 'on'}
          disabled={!!pending || (locked && group.state === 'on')} onclick={() => flip(group)}>
          <span class="toggle"></span>
          <span class="name">{group.name}</span>
          <span>{pending === group.name ? '…' : group.label}</span>
        </button>
      {/each}
    </div>
    {#if issue}<p role="alert">{issue}</p>{/if}
  </section>
{/if}

<style>
  section { padding: 11px; margin-block: 10px; }
  .head { display: flex; align-items: center; justify-content: space-between; }
  h2 { font-size: 16px; margin: 0; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(118px, 1fr)); gap: 6px; margin-top: 8px; }
  .ta-tile { display: flex; align-items: center; gap: 8px; min-width: 0; min-height: 34px; padding: 4px 9px; border: 0;
    border-radius: 0; background: var(--well); color: var(--tone); --line: var(--tone); font: 12px/1.2 ui-monospace, monospace; text-align: left; }
  .ta-tile::after { display: none; }
  .on { --tone: #86d9a3; }
  .off { --tone: #e58a66; }
  .mixed { --tone: #f2d06b; }
  .name { flex: 1; min-width: 0; color: var(--ink); }
  .toggle { flex: none; width: 12px; height: 24px; border: 1px solid; padding: 2px; }
  .toggle::before { content: ''; display: block; height: 6px; background: currentColor; transition: transform .15s; }
  .mixed .toggle::before { transform: translateY(6px); }
  .off .toggle::before { transform: translateY(12px); }
  .on .toggle::before { box-shadow: 0 0 6px #86d9a388; }
  .shield { display: flex; align-items: center; gap: 6px; min-height: 26px; padding: 2px 10px; border-radius: 13px; font-size: 12px;
    background: none; border-color: var(--border); color: var(--muted); }
  .shield.on { border-color: #7db8ea; color: #a9d2f5; background: #1c2a36; }
  .dot { width: 7px; height: 7px; border: 1px solid; border-radius: 50%; }
  .shield.on .dot { background: currentColor; box-shadow: 0 0 6px #7db8ea; }
  p { margin: 7px 0 0; font-size: 13px; color: #ffb4a1; }
  @media (prefers-reduced-motion: reduce) { .toggle::before { transition: none; } }
</style>
