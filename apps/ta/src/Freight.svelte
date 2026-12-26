<script>
  import { onMount } from 'svelte'
  import types from './types.json'
  import { freightJobs, itemType, pay, sui } from './freight.mjs'

  let open = $state(true)
  let jobs = $state.raw(null)
  let error = $state('')
  let loading = $state(false)
  let latest = 0

  const short = (id) => id ? id.slice(0, 6) + '…' + id.slice(-4) : 'Unknown'
  const date = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

  async function load(market = open) {
    const token = ++latest
    open = market
    loading = true
    error = ''
    try {
      const found = await freightJobs(market)
      if (token === latest) jobs = found
    } catch (reason) {
      if (token !== latest) return
      jobs = null
      error = 'Could not read the jobs from Pelusium. Try again.'
      console.error('Pelusium read failed', reason)
    } finally {
      if (token === latest) loading = false
    }
  }

  onMount(() => { load() })
</script>

<section aria-labelledby="freight-heading">
  <div class="job-heading">
    <h2 id="freight-heading">Freight jobs</h2>
    <div class="choices" role="group" aria-label="Which jobs">
      <button aria-pressed={open} onclick={() => load(true)}>Open</button>
      <button aria-pressed={!open} onclick={() => load(false)}>All</button>
    </div>
    <button disabled={loading} onclick={() => load()}>Refresh</button>
  </div>
  <p>From Pelusium, view only. Take a job on pelusium.world.</p>
  <div aria-live="polite">
    {#if error}<p>{error}</p>
    {:else if !jobs}<p>Loading jobs…</p>
    {:else if !jobs.length}<p>{open ? 'No open jobs right now.' : 'No jobs yet.'}</p>{/if}
  </div>
  {#each jobs ?? [] as job (job.job_id)}
    <div class="job">
      <div>
        <strong>{types[itemType(job.type_id)] || 'Item ' + itemType(job.type_id)} × {job.quantity}</strong>
        <span>{job.pickupSystemName || short(job.pickup_ssu)} → {job.dropoffSystemName || short(job.dropoff_ssu)}</span>
        {#if job.deadlineMs}<small>Deadline {date.format(job.deadlineMs)}</small>{/if}
      </div>
      <div class="pay">
        <strong>{sui(pay(job))}</strong>
        <small>After Pelusium’s fee</small>
        <small>{Number(job.requiredBondMist) ? 'Bond ' + sui(job.requiredBondMist) : 'No bond'}</small>
        <small class="status">{job.status}</small>
      </div>
    </div>
  {/each}
</section>

<style>
  .job-heading { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .job-heading h2 { margin: 0 auto 0 0; }
  .choices { display: flex; }
  [aria-pressed='true'] { background: var(--amber); color: #18120e; }
  .job { display: flex; justify-content: space-between; gap: 16px; padding: 12px 0; border-top: 1px solid var(--border); }
  .job > div { display: grid; gap: 3px; }
  .pay { text-align: right; }
  small { color: var(--muted); text-transform: none; letter-spacing: 0; }
  .status { text-transform: capitalize; }
</style>
