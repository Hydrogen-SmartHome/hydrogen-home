import hap from 'hap-nodejs'
const { Accessory, Service, Characteristic: C, uuid, HapStatusError, HAPStatus } = hap

export function accessory(entity, request) {
  const { id, name, kind, capabilities: caps } = entity
  const type = {
    climate: Service.Thermostat, light: Service.Lightbulb, switch: Service.Switch, cover: Service.WindowCovering,
    lock: Service.LockMechanism, media_player: Service.Switch
  }[kind]
  if (!type) return
  const device = new Accessory(name, uuid.generate('hydrogen:' + id))
  const service = device.addService(type, name)
  const updates = []
  async function send(action, data = {}) {
    const { results } = await request('/services/' + kind + '/' + action, { entity_id: id, data })
    if (!results[0]?.ok) throw new HapStatusError(HAPStatus.SERVICE_COMMUNICATION_FAILURE)
  }
  function bind(key, read, write) {
    const characteristic = service.getCharacteristic(key)
    let value
    characteristic.onGet(() => {
      if (value == null) throw new HapStatusError(HAPStatus.SERVICE_COMMUNICATION_FAILURE)
      return value
    })
    if (write) characteristic.onSet(write)
    updates.push(state => {
      value = state && !['unknown', 'unavailable'].includes(state.v) ? read(state.v, state.a) : undefined
      if (value != null) characteristic.updateValue(value)
    })
    return characteristic
  }

  if (kind === 'climate') {
    const modes = ['off', 'heat', 'cool', caps?.modes?.includes('auto') ? 'auto' : 'heat_cool']
    const supported = modes.map((_, i) => i).filter(i => !i || caps?.modes?.includes(modes[i]))
    if (entity.unit === '°F' || supported.length < 2) return
    bind(C.CurrentTemperature, (_, a) => a.current_temperature)
    bind(C.TargetTemperature, (_, a) => a.temperature, temperature => send('set_temperature', { temperature }))
      .setProps({ minValue: caps.min_temp ?? 10, maxValue: caps.max_temp ?? 38, minStep: caps.step ?? 0.5 })
    bind(C.CurrentHeatingCoolingState, (_, a) => ({ heating: 1, cooling: 2 })[a.hvac_action] ?? 0)
    bind(C.TargetHeatingCoolingState, v => modes.includes(v) ? modes.indexOf(v) : undefined,
      i => send('set_mode', { mode: modes[i] })).setProps({ validValues: supported })
  } else if (kind === 'cover') {
    const position = (v, a) => a.position ?? (v === 'closed' ? 0 : 100)
    bind(C.CurrentPosition, position)
    const target = bind(C.TargetPosition, position, p =>
      p === 0 ? send('close') : p === 100 ? send('open') : send('set_position', { position: p }))
    if (!caps?.position) target.setProps({ minStep: 100 })
    bind(C.PositionState, v => v === 'opening' ? 1 : v === 'closing' ? 0 : 2)
  } else if (kind === 'lock') {
    bind(C.LockCurrentState, v => ({ locked: 1, unlocked: 0, open: 0, jammed: 2 })[v] ?? 3)
    bind(C.LockTargetState, v => ['locked', 'locking'].includes(v) ? 1 : 0,
      locked => send(locked ? 'lock' : 'unlock'))
  } else {
    bind(C.On, v => v !== 'off', on => send(on ? 'turn_on' : 'turn_off'))
    if (kind === 'light' && caps?.brightness) {
      bind(C.Brightness, (v, a) => Math.round((a.brightness ?? 255) * 100 / 255),
        pct => pct ? send('turn_on', { brightness_pct: pct }) : send('turn_off'))
    }
  }
  return { device, refresh: states => updates.forEach(update => update(states[id])) }
}
