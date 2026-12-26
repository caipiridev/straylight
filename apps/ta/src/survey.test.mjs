import assert from 'node:assert/strict'
import test from 'node:test'
import { choices, filterSurvey, risk } from './survey.mjs'

const rows = [
  { site_id: '1', site: 'Harbor', belt: 'Transitional belt 1', kelvin: 240 },
  { site_id: '2', site: 'Bridge 1', belt: 'Transitional belt 1', kelvin: 240, rock: 'Flint', materials: ['Nickel-iron', 'Olivine'] },
  { site_id: '3', site: 'Quarry', belt: 'Outer belt 1', kelvin: 120, rock: 'Char', materials: null },
  { site_id: '4', site: 'Hot Cluster', belt: 'Inner belt 1', kelvin: 850 },
  { site_id: '5', site: 'Old Cluster', belt: 'Inner belt 1', kelvin: 850, rock: 'Ingot' },
]
const ids = (filters) => filterSurvey(rows, filters).map((row) => row.site_id).join('')

test('known asteroids lead, hot ones trail and hot unscouted sites are hidden', () => {
  assert.equal(ids(), '2315')
})

test('belt, material and name narrow the list', () => {
  assert.equal(ids({ belt: 'Transitional belt 1' }), '21')
  assert.equal(ids({ material: 'Nickel-iron' }), '2')
  assert.equal(ids({ name: ' qua' }), '3')
  assert.equal(ids({ name: 'flint', belt: 'Outer belt 1' }), '')
  assert.deepEqual(choices(rows, (row) => row.materials ?? []), ['Nickel-iron', 'Olivine'])
})

test('risk follows the number of hostiles last seen', () => {
  assert.deepEqual([null, 0, 4, 5].map(risk), ['', 'Quiet', 'Watch', 'Guarded'])
})
