export function readLocal(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem('ta:' + key)) ?? fallback
  } catch {
    return fallback
  }
}
export function saveLocal(key, data) {
  localStorage.setItem('ta:' + key, JSON.stringify(data))
}
export function recordFuel(id, rate) {
  if (!Number.isFinite(rate)) return
  const key = 'rates:' + id
  const samples = readLocal(key, [])
  const time = Date.now()
  if (time - (samples.at(-1)?.time || 0) < 60000) return
  samples.push({ time, rate: rate * 3600 })
  saveLocal(key, samples.slice(-180))
}
