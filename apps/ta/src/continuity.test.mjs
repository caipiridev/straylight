import test from 'node:test'
import assert from 'node:assert/strict'
import { placeLabels, radarRadius, radarRings, turn } from './radar.mjs'
import { moduleGroup } from './modules.mjs'
import { clusterMarkers, fillBearings, markerName } from './navigation-map.mjs'
import { core, dockingAccess, visitorAccess } from './chain.mjs'
import { dockingTx } from './wallet.mjs'
import { itemType, parseJobs, pay } from './freight.mjs'
import { tripLines } from './trip.mjs'
import { assessThreat } from './threat.mjs'

const none = { locked_by: [], attacked_by: [] }
const at = (...km) => km.map((distance) => ({ distance: distance * 1000 }))

test('the logarithmic radar puts the chosen range on the same circle as the linear one', () => {
  assert.equal(radarRadius(0, 200_000, 150, true), 0)
  assert.ok(Math.abs(radarRadius(200_000, 200_000, 150, true) - 150) < 1e-9)
  assert.ok(radarRadius(3_000, 200_000, 150, true) > radarRadius(3_000, 200_000, 150, false))
  assert.deepEqual(radarRings(200_000, 150, 180, true).slice(-3), [30_000, 100_000, 300_000])
  assert.deepEqual(radarRings(200_000, 150, 200, false).slice(0, 5), [50_000, 100_000, 150_000, 200_000, 250_000])
})

test('the top view shows X and Z, and a level view shows height', () => {
  const top = turn([3, 9, 5], 0, Math.PI / 2)
  assert.ok(Math.abs(top[0] - 3) < 1e-9 && Math.abs(top[1] - 5) < 1e-9)
  const level = turn([3, 9, 5], 0, 0)
  assert.ok(Math.abs(level[1] + 9) < 1e-9)
})

test('labels never cover each other and stay inside the map', () => {
  const label = (x, y) => ({ x, y, width: 40, gap: 8 })
  assert.equal(placeLabels([label(10, 10), label(20, 12), label(10, 40)], 300).length, 2)
  assert.equal(placeLabels([label(280, 10)], 300)[0].x, 224)
})

test('advice follows the number and range of hostiles', () => {
  assert.equal(assessThreat(none, []).level, 0)
  assert.equal(assessThreat(none, at(24, 25, 27)).level, 1)
  assert.equal(assessThreat(none, at(24, 25, 26, 27, 28)).level, 2)
  assert.equal(assessThreat(none, at(19)).level, 2)
  assert.equal(assessThreat(none, at(60, 70, 80, 90, 95)).level, 0)
})

test('a lock warns and an attack always advises leaving', () => {
  assert.match(assessThreat({ ...none, locked_by: ['1', '2'] }, at(24, 25)).title, /Locked by 2 ships/)
  assert.equal(assessThreat({ ...none, locked_by: ['1'] }, []).level, 1)
  assert.equal(assessThreat({ ...none, attacked_by: ['1'] }, []).level, 2)
  assert.match(assessThreat(null, []).text, /no lock warnings/)
})

test('an empty view is not called safe while the sensors are off', () => {
  assert.equal(assessThreat(none, [], false).title, 'Sensors are off')
  assert.equal(assessThreat(none, [], true).level, 0)
  assert.equal(assessThreat(none, [], null).level, 0)
  assert.equal(assessThreat(none, at(10), false).level, 2)
})

test('a module button is on, off or mixed', () => {
  const tubes = (...states) => states.map((online) => ({ group: 'Sensors', name: 'Ion Tube', online }))
  assert.equal(moduleGroup(tubes(true, true), 'Sensors').state, 'on')
  assert.equal(moduleGroup(tubes(false, false), 'Sensors').label, 'Off')
  const mixed = moduleGroup(tubes(true, false, false), 'Sensors')
  assert.deepEqual([mixed.state, mixed.label, mixed.detail], ['mixed', '1 of 3', 'On: Ion Tube\nOff: Ion Tube ×2'])
  assert.equal(moduleGroup(tubes(true), 'Flight'), null)
})

const structure = (ball_id, owner, distance, more) => ({
  ball_id, category_id: 6, type_name: 'Assembly', name: 'Assembly #' + ball_id,
  owner_id: owner, owner_name: 'Owner ' + owner, distance, ...more,
})

test('structures share a marker by owner and place', () => {
  const at = (object, x) => ({ object, position: [x, 0, 0] })
  const groups = clusterMarkers([
    at(structure('1', 7, 0), 19_000), at(structure('2', 8, 0), 19_100), at(structure('3', 7, 0), 19_300),
    at(structure('4', 7, 0), 38_000), at(structure('5', null, 0), 19_000), at(structure('6', null, 0), 19_000),
  ])
  assert.deepEqual(groups.map(({ members }) => members.map((member) => member.ball_id).join()), ['1,3', '2', '4', '', ''])
  assert.equal(markerName(groups[0].object, groups[0].members), 'Owner 7')
  assert.equal(markerName(structure('9', 1, 0, { owned: true, name: 'Pub' }), [1]), 'Pub')
})

test('a structure left out of a scan keeps its place until its range disagrees', () => {
  const places = new Map()
  const bearing = { direction: [1, 0, 0], centre_distance: 10_000, distance: 9_900 }
  fillBearings([structure('1', 7, 9_900, { bearing })], places, [500, 0, 0])
  // The ship has moved 4 km closer.
  const [seen] = fillBearings([structure('1', 7, 5_900)], places, [4_500, 0, 0])
  assert.deepEqual([seen.bearing.centre_distance, seen.bearing.distance], [6_000, 5_900])
  const [moved] = fillBearings([structure('1', 7, 30_000)], places, [4_500, 0, 0])
  assert.equal(moved.bearing, undefined)
  assert.equal(places.size, 0)
})

test('a trip summary leaves out what is unknown', () => {
  const quiet = { seconds: 966, gained: null, ore_left: 0, hostiles: [], most: 0, nearest: null, damage: 0 }
  assert.deepEqual(tripLines(quiet), [['Time', '16 min'], ['Hostiles', 'None seen'], ['Hull', 'No damage']])
  const lines = Object.fromEntries(tripLines({ ...quiet, gained: { Feldspar: 5, Olivine: 80 }, ore_left: 9,
    hostiles: ['Grave Shambler'], most: 3, nearest: 21_600, damage: 12.4 }))
  assert.equal(lines.Gained, 'Olivine 80 kg, Feldspar 5 kg')
  assert.equal(lines['Ore left'], '9 kg')
  assert.equal(lines.Hostiles, 'Up to 3, nearest 22 km · Grave Shambler')
  assert.match(lines.Hull, /12 points/)
})

test('freight jobs keep exact item IDs and leave out samples', () => {
  const jobs = parseJobs('{"jobs":[{"job_id":"a","type_id":1662152441498,"freight_mist":200000000,' +
    '"fees":{"freightFeeMist":"3000000"}},{"job_id":"b","type_id": 9223372036854873754,"freight_mist":5},' +
    '{"job_id":"c","type_id":1,"preview":true}]}')
  assert.deepEqual(jobs.map((job) => job.job_id), ['a', 'b'])
  assert.deepEqual(jobs.map((job) => itemType(job.type_id)), ['97946', '97946'])
  assert.deepEqual(jobs.map(pay), [197_000_000, 5])
  assert.throws(() => parseJobs('{}'))
})

test('docking opens and closes with its own rule only', () => {
  const rule = (value, action = null) => ({ key: { permission: core.slice(2) + '::docking::Dock', action }, value })
  const policy = (contents, more) => ({ open: false, manifest: '0x1', status: { '@variant': 'Owned' }, rules: { contents }, ...more })
  const who = (...args) => { const access = dockingAccess(policy(...args)); return [access.who, access.rule] }
  assert.deepEqual(who([]), ['list', false])
  assert.deepEqual(who([], { manifest: null }), ['owner', false])
  assert.deepEqual(who([], { open: true }), ['everyone', false])
  assert.deepEqual(who([rule([])]), ['everyone', true])
  assert.deepEqual(who([rule([{}])]), ['custom', false])
  assert.deepEqual(who([rule([], 'visit')]), ['custom', false])
  assert.deepEqual(who([rule({ unread: true })]), ['custom', false])
  assert.equal(dockingAccess(undefined).who, 'unknown')
  assert.equal(visitorAccess(policy([rule([])])).open, true)
  assert.equal(visitorAccess(policy([])).open, undefined)

  const ship = (contents) => ({ id: '0x' + '1'.repeat(64), cap: '0x' + '2'.repeat(64), policy: policy(contents) })
  const calls = (t) => t.getData().commands.flatMap(({ MoveCall }) => MoveCall ? [MoveCall.function] : [])
  assert.deepEqual(calls(dockingTx(ship([]), true)), ['set_rule', 'verify_owner', 'complete_request'])
  assert.deepEqual(calls(dockingTx(ship([rule([])]), false)), ['clear_rule', 'verify_owner', 'complete_request'])
  assert.throws(() => dockingTx(ship([rule([])]), true))
  assert.throws(() => dockingTx(ship([]), false))
})
