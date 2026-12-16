import hap from 'hap-nodejs'
import { randomBytes, randomInt } from 'node:crypto'
import { mkdirSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { accessory } from './accessories.js'

const { HYDROGEN_TOKEN, HYDROGEN_URL = 'http://127.0.0.1:8123', HYDROGEN_ENTITIES } = process.env
if (!HYDROGEN_TOKEN) throw Error('Enter a Hydrogen API token in Settings')
async function request(path, body) {
  const response = await fetch(HYDROGEN_URL + '/api' + path, {
    method: body ? 'POST' : 'GET',
    headers: { Authorization: 'Bearer ' + HYDROGEN_TOKEN, 'Content-Type': 'application/json' },
    body: JSON.stringify(body), signal: AbortSignal.timeout(6000), redirect: 'error'
  })
  if (!response.ok) throw Error(path + ' returned HTTP ' + response.status)
  return response.json()
}

process.umask(0o077)
const dir = fileURLToPath(new URL('./pairing/', import.meta.url))
mkdirSync(dir, { recursive: true })
hap.HAPStorage.setCustomStoragePath(dir)
const identity = dir + 'identity.json'
if (!existsSync(identity)) {
  const username = '02:' + randomBytes(5).toString('hex').match(/../g).join(':').toUpperCase()
  const pincode = [1000, 100, 1000].map(n => String(randomInt(n, 2*n)).slice(1)).join('-')
  writeFileSync(identity, JSON.stringify({ username, pincode }), { flag: 'wx' })
}
const credentials = JSON.parse(readFileSync(identity))
const bridge = new hap.Bridge('Hydrogen', hap.uuid.generate('hydrogen:' + credentials.username))
const selected = HYDROGEN_ENTITIES?.split(',').map(id => id.trim())
const devices = []
for (const entity of await request('/entities')) {
  if (selected ? !selected.includes(entity.id) : entity.hidden || entity.kind === 'lock') continue
  const item = accessory(entity, request)
  if (item) {
    bridge.addBridgedAccessory(item.device)
    devices.push(item)
  }
}
if (!devices.length) throw Error('No supported entities selected')
async function refresh() {
  let states = {}
  try { states = await request('/states') }
  catch (error) { console.error(error.message) }
  for (const item of devices) item.refresh(states)
  setTimeout(refresh, 2000)
}
await refresh()
await bridge.publish({ ...credentials, category: hap.Categories.BRIDGE, port: 51826 })
console.log('Hydrogen bridge started. Device count = %d', devices.length)
if (process.stdout.isTTY) console.log('Apple Home pairing code:', credentials.pincode)
