import assert from 'node:assert/strict'
import { test } from 'node:test'
import { bcs } from '@mysten/sui/bcs'
import { actionName, eve, live, MAX_LOTS, offers, parsePrice, priceOf, readOffers, splitLots } from './shop.mjs'

test('an amount is split into lots that add up to it', () => {
  const [homeostatic, , , fuel] = offers
  assert.deepEqual(splitLots(homeostatic, 12), [10, 1, 1])
  for (const amount of [1, 9, 1234, 13_999]) {
    const lots = splitLots(fuel, amount)
    assert.equal(lots.reduce((sum, lot) => sum + lot, 0), amount)
    assert.equal(lots.reduce((sum, lot) => sum + priceOf(fuel, lot), 0n), priceOf(fuel, amount))
    assert(lots.length <= MAX_LOTS)
  }
  for (const amount of [0, -1, 1.5, NaN]) assert.throws(() => splitLots(fuel, amount), /whole/)
  assert.throws(() => splitLots(fuel, 1e9), /too much/)
})

test('prices match the pub list', () => {
  const eve = Object.fromEntries(offers.map((offer) => [offer.name, Number(priceOf(offer, 1000)) / 1e9]))
  assert.deepEqual(eve, {
    'Homeostatic Inoculation': 20_000, 'Psyche Inoculation': 20_000, 'Thermal Salve': 20_000, 'C-Fuel': 200,
  })
})

const seller = '0x' + 'a'.repeat(64)
/** An action as the chain returns it. */
function action(offer, lot, { price = priceOf(offer, lot), max = BigInt(lot) * offer.base, coin = live.eve.slice(2) } = {}) {
  const pay = bcs.struct('P', { a: bcs.u64(), r: bcs.Address, c: bcs.string() }).serialize({ a: price, r: seller, c: coin })
  const option = bcs.option(bcs.u64())
  const take = bcs.struct('W', { t: option, v: option, a: option, b: option })
    .serialize({ t: offer.type, v: null, a: BigInt(lot) * offer.base, b: max })
  return { key: actionName(offer, lot), value: { requirements: [
    { type_name: live.inventoryTypes.slice(2) + '::inventory::Withdrawal', component_id: '7', data: take.toBase64() },
    { type_name: 'b'.repeat(64) + '::payment::Payment', component_id: null, data: pay.toBase64() },
  ] } }
}

test('offers are read from the chain and odd ones are left out', () => {
  const fuel = offers[3]
  const read = (...contents) => readOffers({ contents })
  const [found] = read(...fuel.lots.map((lot) => action(fuel, lot)))
  assert.deepEqual(found, { ...fuel, bay: '7', recipient: seller, payment: '0x' + 'b'.repeat(64) })
  assert.deepEqual(read(action(fuel, 1, { max: 5n * fuel.base })), [])
  assert.deepEqual(read(action(fuel, 1, { coin: '2::sui::SUI' })), [])
  assert.deepEqual(read(action(fuel, 10)), [], 'needs the smallest lot')
  assert.deepEqual(read(action(fuel, 1), action(fuel, 10, { price: 10n }))[0].lots, [1])
  assert.deepEqual(read({ key: 'pelusium.pickup', value: { requirements: [] } }), [])
  assert.deepEqual(readOffers(undefined), [])
})

test('prices are typed in EVE', () => {
  assert.equal(parsePrice('20'), 20_000_000_000n)
  assert.equal(parsePrice(' 0,2 '), 200_000_000n)
  for (const text of ['', '0', '-1', 'abc', '1.0000000001', '1e3']) assert.throws(() => parsePrice(text))
  for (const { price } of offers) assert.equal(parsePrice(eve(price)), price)
})
