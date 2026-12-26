const endpoint = 'https://api.pelusium.world/api/logistics/jobs/'
const suiDigits = new Intl.NumberFormat(undefined, { maximumFractionDigits: 3 })

/** Reads jobs from Pelusium's public list. `open` keeps those that any freighter can take now. */
export async function freightJobs(open) {
  const response = await fetch(endpoint + '?limit=50' + (open ? '&market=open' : ''), {
    signal: AbortSignal.timeout(20_000),
  })
  if (!response.ok) throw Error('Pelusium returned ' + response.status)
  return parseJobs(await response.text())
}

export function parseJobs(text) {
  // Item IDs can be too large for a JSON number, so they are read as text.
  const { jobs } = JSON.parse(text.replace(/("type_id":\s*)(\d+)/g, '$1"$2"'))
  if (!Array.isArray(jobs)) throw Error('Pelusium sent an unexpected answer.')
  return jobs.filter((job) => !job.preview && !job.demo)
}

/** The item's type. The ID holds the variant above the lower 32 bits. */
export const itemType = (id) => String(BigInt(id) & 0xffff_ffffn)

export const sui = (mist) => suiDigits.format(Number(mist) / 1e9) + ' SUI'

/** What a freighter earns after Pelusium's fee. */
export function pay({ freight_mist, fees }) {
  return Number(freight_mist) - Number(fees?.freightFeeMist ?? 0)
}
