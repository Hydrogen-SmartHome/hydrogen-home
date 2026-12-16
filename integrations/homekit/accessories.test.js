import test from 'node:test'
import assert from 'node:assert/strict'
import hap from 'hap-nodejs'
import { accessory } from './accessories.js'

const { Characteristic: C } = hap
for (const [kind, key, value, action, data] of [
  ['light', C.Brightness, 40, 'turn_on', { brightness_pct: 40 }],
  ['switch', C.On, true, 'turn_on', {}],
  ['cover', C.TargetPosition, 25, 'set_position', { position: 25 }],
  ['lock', C.LockTargetState, 1, 'lock', {}],
  ['climate', C.TargetTemperature, 22, 'set_temperature', { temperature: 22 }]
]) {
  test(kind, async () => {
    const id = kind + '.test'
    let call
    const item = accessory({ kind, id, name: 'Test', capabilities: {
      modes: ['off', 'heat'], position: true, brightness: true
    } }, async (...args) => {
      call = args
      return { results: [{ ok: true }] }
    })
    const characteristic = item.device.services[1].getCharacteristic(key)
    await characteristic.handleSetRequest(value)
    assert.deepEqual(call, ['/services/' + kind + '/' + action, { entity_id: id, data }])
    if (kind === 'light') {
      item.refresh({ [id]: { v: 'on', a: { brightness: 128 } } })
      assert.equal(await characteristic.handleGetRequest(), 50)
      item.refresh({})
      await assert.rejects(characteristic.handleGetRequest())
    }
  })
}
