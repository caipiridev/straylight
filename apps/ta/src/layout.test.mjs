import test from 'node:test'
import assert from 'node:assert/strict'
import { decodeSections, summarize } from './sections.mjs'
import { metadataTx } from './wallet.mjs'
const layout = {
  sections: { size: '2' },
  module_to_section: { size: '2' },
  section_ids: { contents: ['20', '10'] },
}
const row = (json, key) => ({
  name: { json },
  value: { json: { module_ids: { contents: [key] } } },
})
const components = [
  { key: '1', data: { type_id: '98662' } },
  { key: '2', data: { type_id: '95323' } },
]
test('keeps section order and joins power by module ID', () => {
  const ship = {
    components,
    stores: [],
    sections: decodeSections(
      layout,
      [row('10', '1'), row('20', '2')],
      components,
    ),
    grid: {
      modules: {
        contents: [
          {
            key: '1',
            value: {
              desired_online: true,
              active_draw_at_last_settled: '10000000',
            },
          },
        ],
      },
    },
  }
  const [a, b] = summarize(ship)
  assert.equal(a.title, 'Command & Engineering')
  assert.equal(b.draw, 0.01)
  assert.equal(b.modules[0].state, 'Granted')
})
test('rejects duplicate and unknown module assignments', () => {
  for (const bad of ['1', '3'])
    assert.throws(() =>
      decodeSections(layout, [row('10', '1'), row('20', bad)], components),
    )
})
test('requires action support and verifies owner before metadata edit', async () => {
  const ship = { id: '0x' + '1'.repeat(64), cap: '0x' + '2'.repeat(64) }
  const edit = { name: 'Station', description: '', url: '' }
  assert.throws(() => metadataTx(ship, edit))
  const t = metadataTx({ ...ship, admin: ['edit_metadata'] }, edit)
  assert.deepEqual(
    t.getData().commands.map((c) => c.MoveCall.function),
    ['interact', 'verify_owner', 'edit', 'complete_request'],
  )
})
