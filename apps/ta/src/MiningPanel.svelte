<script>
  import { invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import { targetKind } from './navigation-map.mjs'
  import { tripLines } from './trip.mjs'
  import { area, choices, filterSurvey, risk, rowKey, tooHot } from './survey.mjs'

  let { target, available, canTravel, homeReady, live, training, trip } = $props()
  let rows = $state.raw([])
  let surveyed = $state(false)
  let surveyIssue = $state('')
  let belt = $state('')
  let material = $state('')
  let name = $state('')
  let picked = $state('')
  let leaving = $state(false)
  const shown = $derived(filterSurvey(rows, { belt, material, name }))
  const pick = $derived(shown.find((row) => rowKey(row) === picked))
  const day = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' })
  const known = (row) => [
    row.materials?.join(', '),
    (row.count > 1 ? row.count + ' seen ' : 'Seen ') + day.format(row.seen * 1000),
  ].filter(Boolean).join(' · ')

  async function readSurvey() {
    try {
      rows = await invoke('continuity_survey')
      surveyed = true
      surveyIssue = ''
    } catch (error) { surveyIssue = String(error) }
  }
  // Reads on connecting, once a minute, and when a trip ends.
  $effect(() => {
    if (!live || training) return
    void readSurvey()
    const timer = setInterval(readSurvey, 60000)
    return () => clearInterval(timer)
  })

  async function travel() {
    leaving = true
    surveyIssue = ''
    try {
      await invoke('continuity_start_training',
        { exercise: 'mine', targetId: pick.site_id, rock: pick.rock ?? null })
    } catch (error) { surveyIssue = String(error) }
    finally { leaving = false }
  }
  let open = $state(false)
  let running = $state(false)
  let status = $state('')
  let issue = $state('')
  let pending = $state(false)
  const asteroid = $derived(target && targetKind(target) === 'Asteroid' ? target : null)

  async function refresh() {
    try {
      const reading = await invoke('continuity_mining_status')
      running = reading.running
      status = reading.message
    } catch (error) { issue = String(error) }
  }
  onMount(() => {
    const timer = setInterval(() => { if (open || running) void refresh() }, 2000)
    return () => clearInterval(timer)
  })

  async function action(command, args) {
    pending = true
    issue = ''
    try {
      await invoke(command, args)
      await refresh()
    } catch (reason) { issue = String(reason) }
    finally { pending = false }
  }
</script>

<section aria-labelledby="mining-heading">
  <h2 id="mining-heading">Mining</h2>
  <div class="filters">
    <select aria-label="Belt" bind:value={belt}>
      <option value="">All belts</option>
      {#each choices(rows.filter((row) => row.rock || !tooHot(row)), (row) => row.belt) as option (option)}<option>{option}</option>{/each}
    </select>
    <select aria-label="Material" bind:value={material}>
      <option value="">All materials</option>
      {#each choices(rows, (row) => row.materials ?? []) as option (option)}<option>{option}</option>{/each}
    </select>
    <input type="search" aria-label="Asteroid or site" placeholder="Asteroid or site" bind:value={name} />
  </div>
  <ul aria-label="Known asteroids and sites">
    {#each shown as row (rowKey(row))}
      <li><button class="rock" aria-pressed={rowKey(row) === picked} onclick={() => { picked = rowKey(row) }}>
        <span><b>{row.rock ?? 'Not scouted'}</b> · {area(row)}
          {#if row.rock}<small>{known(row)}</small>{/if}</span>
        <span class={['risk', risk(row.hostiles)]}>{tooHot(row) ? 'Too hot' : risk(row.hostiles)}</span>
      </button></li>
    {:else}
      <li class="none">{surveyed ? 'Nothing matches.' : 'Reading the map…'}</li>
    {/each}
  </ul>
  {#if pick}
    <p>{tooHot(pick)
      ? `${pick.belt} is ${pick.kelvin} K, over the 400 K limit.`
      : `Casts to ${area(pick)}, mines ${pick.rock ?? 'the nearest asteroid'} for 5 minutes, then returns Home.`}</p>
  {/if}
  <button class="primary go" onclick={travel}
    disabled={!pick || tooHot(pick) || leaving || training || !canTravel || !homeReady}>{pick ? 'Mine at ' + pick.site : 'Select an asteroid'}</button>
  {#if pick && !tooHot(pick) && !homeReady && !training}<p>Trips start at Home.</p>{/if}
  {#if surveyIssue}<p role="alert">{surveyIssue}</p>{/if}

  {#if trip?.summary}
    <div class="trip" role="status">
      <strong>Last trip{trip.summary.rock ? ' · ' + trip.summary.rock : ''}</strong>
      <dl>
        {#each tripLines(trip.summary) as [title, text] (title)}<dt>{title}</dt><dd>{text}</dd>{/each}
      </dl>
      {#if trip.outcome}<p>{trip.outcome}</p>{/if}
    </div>
  {/if}

  <details bind:open>
    <summary>Mine the selected target</summary>
    {#if asteroid}
      <p>{asteroid.name || asteroid.type_name} · {(asteroid.distance / 1000).toFixed(2)} km</p>
    {:else}
      <p>Select an asteroid within 2.5 km, then stop the ship.</p>
    {/if}
    <p>Uses online Cutting Lasers and checks for new ore chunks about once a minute or while cooling.</p>
    <p>The onboard processor collects finished output and refines ore scooped in this run.</p>
    <div class="mining-actions">
      {#if running}
        <button onclick={() => action('continuity_stop_mining')} disabled={pending}>Stop mining</button>
      {:else}
        <button class="primary" disabled={pending || !available || !asteroid || !(asteroid.distance <= 2500)}
          onclick={() => action('continuity_start_mining', { target: asteroid.ball_id })}>Start auto-mining</button>
      {/if}
    </div>
    {#if issue}<p role="alert">{issue}</p>{/if}
    {#if status}<p role="status">{status}</p>{/if}
  </details>
</section>

<style>
  section { padding: 11px; margin-block: 10px; }
  h2 { font-size: 16px; margin: 0; }
  .filters { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-block: 8px; }
  .filters input { grid-column: 1 / -1; }
  .filters :is(select, input) { min-width: 0; padding: 5px 8px; font-size: 13px; min-height: 36px; }
  ul { list-style: none; margin: 0; padding: 3px; height: 216px; overflow: auto; }
  li + li { margin-top: 3px; }
  .none { color: var(--muted); font-size: 13px; padding: 8px 3px; }
  .rock { width: 100%; display: flex; justify-content: space-between; align-items: center; gap: 8px; text-align: left; }
  .rock small { color: var(--muted); }
  .rock[aria-pressed='true'] { border-color: var(--amber); background: #422d20; }
  .risk { flex: none; font-size: 12px; color: var(--muted); }
  .Guarded { color: #ff9ca2; }
  .Watch { color: var(--amber); }
  .Quiet { color: var(--mint); }
  .go { width: 100%; margin-top: 6px; }
  .trip { margin-top: 10px; padding: 8px 10px; background: var(--well); border: 1px solid var(--border); font-size: 13px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 3px 12px; margin: 6px 0 0; }
  dt { color: var(--muted); }
  dd { margin: 0; }
  details { margin-top: 10px; }
  summary { margin-top: 0; cursor: pointer; color: var(--amber); }
  p { margin: 6px 0; font-size: 13px; }
  .mining-actions { display: flex; flex-wrap: wrap; align-items: end; gap: 8px; margin-block: 8px; }
  button { font-size: 13px; padding: 6px 9px; min-height: 36px; }
</style>
