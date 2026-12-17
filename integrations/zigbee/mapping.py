"""Zigbee clusters to Hydrogen entities, and back.

Pure functions with no zigpy import, so they can be tested without a radio. The
runtime (zigbee.py) turns zigpy devices into the plain structures used here.

Supported (ZCL cluster ids):
  0x0006 On/Off, 0x0008 Level, 0x0300 Color      -> light or switch
  0x0402 Temperature, 0x0405 Humidity,
  0x0403 Pressure, 0x0400 Illuminance             -> sensor
  0x0001 Power configuration (battery %)          -> sensor
  0x0406 Occupancy                                -> binary_sensor (occupancy)
  0x0500 IAS zone (contact, motion, water, smoke) -> binary_sensor
  0x0702 Metering (kWh), 0x0B04 Electrical (W)    -> sensor
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple

ON_OFF, LEVEL, COLOR = 0x0006, 0x0008, 0x0300
POWER_CFG, TEMPERATURE, PRESSURE, HUMIDITY, ILLUMINANCE, OCCUPANCY = 0x0001, 0x0402, 0x0403, 0x0405, 0x0400, 0x0406
IAS_ZONE, METERING, ELECTRICAL = 0x0500, 0x0702, 0x0B04

# Home Automation device types that are lights even without level/color clusters.
LIGHT_TYPES = {0x0100, 0x0101, 0x0102, 0x010C, 0x010D, 0x0210, 0x0220}
PLUG_TYPES = {0x0009, 0x0051, 0x010A, 0x010B}

# IAS zone type -> device class
IAS_CLASSES = {0x000D: "motion", 0x0015: "door", 0x0028: "smoke", 0x002A: "moisture", 0x002B: "gas", 0x0225: "sound", 0x0226: "vibration"}

# Color capabilities bits (attribute 0x400A)
CAP_HS, CAP_CT = 0x01, 0x10


@dataclass
class EndpointInfo:
    id: int
    device_type: int = 0
    clusters: List[int] = field(default_factory=list)
    # Facts read during setup: color capabilities, mired range, IAS zone type, meter scaling.
    facts: Dict[str, Any] = field(default_factory=dict)


@dataclass
class DeviceInfo:
    ieee: str
    manufacturer: Optional[str]
    model: Optional[str]
    endpoints: List[EndpointInfo]
    power_source_mains: bool = True


@dataclass
class EntityPlan:
    key: str  # unique within the device: "<endpoint>-<what>"
    endpoint: int
    kind: str
    name: str
    device_class: Optional[str] = None
    unit: Optional[str] = None
    capabilities: Optional[Dict[str, Any]] = None


def device_uid(ieee: str) -> str:
    return "zb-" + ieee.replace(":", "").lower()


def device_name(info: DeviceInfo) -> str:
    return " ".join(x for x in (info.manufacturer, info.model) if x) or "Zigbee device " + info.ieee[-5:]


def entities_for(info: DeviceInfo) -> List[EntityPlan]:
    name = device_name(info)
    out: List[EntityPlan] = []
    battery_done = False
    multi = len([e for e in info.endpoints if ON_OFF in e.clusters]) > 1
    for ep in info.endpoints:
        c = set(ep.clusters)
        suffix = f" {ep.id}" if multi else ""
        if ON_OFF in c:
            if LEVEL in c or COLOR in c or ep.device_type in LIGHT_TYPES:
                caps: Dict[str, Any] = {"brightness": LEVEL in c}
                if COLOR in c:
                    cc = ep.facts.get("color_capabilities")
                    # Without the capabilities attribute, assume colour temperature only.
                    if cc is None or cc & CAP_CT:
                        lo = ep.facts.get("min_mireds") or 153
                        hi = ep.facts.get("max_mireds") or 500
                        caps["color_temp_k"] = [mired_to_k(hi), mired_to_k(lo)]
                    if cc is not None and cc & CAP_HS:
                        caps["color"] = "hs"
                out.append(EntityPlan(f"{ep.id}-light", ep.id, "light", name + suffix, capabilities=caps))
            else:
                dc = "outlet" if ep.device_type in PLUG_TYPES else None
                out.append(EntityPlan(f"{ep.id}-switch", ep.id, "switch", name + suffix, device_class=dc))
        if TEMPERATURE in c:
            out.append(EntityPlan(f"{ep.id}-temperature", ep.id, "sensor", f"{name} Temperature", "temperature", "°C"))
        if HUMIDITY in c:
            out.append(EntityPlan(f"{ep.id}-humidity", ep.id, "sensor", f"{name} Humidity", "humidity", "%"))
        if PRESSURE in c:
            out.append(EntityPlan(f"{ep.id}-pressure", ep.id, "sensor", f"{name} Pressure", "pressure", "hPa"))
        if ILLUMINANCE in c:
            out.append(EntityPlan(f"{ep.id}-illuminance", ep.id, "sensor", f"{name} Illuminance", "illuminance", "lx"))
        if OCCUPANCY in c:
            out.append(EntityPlan(f"{ep.id}-occupancy", ep.id, "binary_sensor", f"{name} Occupancy", "occupancy"))
        if IAS_ZONE in c:
            dc = IAS_CLASSES.get(ep.facts.get("zone_type", -1), "safety")
            out.append(EntityPlan(f"{ep.id}-ias", ep.id, "binary_sensor", f"{name} {dc.capitalize()}", dc))
        if METERING in c:
            out.append(EntityPlan(f"{ep.id}-energy", ep.id, "sensor", f"{name} Energy", "energy", "kWh"))
        if ELECTRICAL in c:
            out.append(EntityPlan(f"{ep.id}-power", ep.id, "sensor", f"{name} Power", "power", "W"))
        if POWER_CFG in c and not battery_done and not info.power_source_mains:
            battery_done = True
            out.append(EntityPlan(f"{ep.id}-battery", ep.id, "sensor", f"{name} Battery", "battery", "%"))
    return out


def mired_to_k(m: float) -> int:
    return int(round(1_000_000 / max(m, 1) / 10) * 10)


def k_to_mired(k: float) -> int:
    return int(round(1_000_000 / max(k, 1)))


def _round1(v: float) -> float:
    return round(v, 1)


def update(plan: EntityPlan, cluster: int, attr: int, value: Any, facts: Dict[str, Any], cache: Dict[str, Any]) -> Optional[Tuple[Any, Dict[str, Any]]]:
    """Turn an attribute report into (state, attributes) for one entity, or None if the
    report doesn't concern it. `cache` keeps partial values (hue before saturation)."""
    what = plan.key.split("-", 1)[1]
    if value is None:
        return None
    if what in ("light", "switch"):
        attrs: Dict[str, Any] = {}
        if cluster == ON_OFF and attr == 0x0000:
            return ("on" if value else "off", attrs)
        if what == "switch":
            return None
        if cluster == LEVEL and attr == 0x0000:
            attrs["brightness"] = int(round(int(value) * 255 / 254))
        elif cluster == COLOR and attr == 0x0007 and value:
            attrs["color_temp_k"] = mired_to_k(int(value))
            attrs["color_mode"] = "color_temp"
        elif cluster == COLOR and attr in (0x0000, 0x0001):
            cache["hue" if attr == 0 else "sat"] = int(value)
            if "hue" in cache and "sat" in cache:
                attrs["hs"] = [_round1(cache["hue"] * 360 / 254), _round1(cache["sat"] * 100 / 254)]
        elif cluster == COLOR and attr == 0x0008:
            attrs["color_mode"] = {0: "hs", 1: "hs", 2: "color_temp"}.get(int(value), "hs")
        else:
            return None
        return (None, attrs)  # attributes only; keep the on/off state
    if what == "temperature" and cluster == TEMPERATURE and attr == 0 and value != -0x8000:
        return (_round1(value / 100), {})
    if what == "humidity" and cluster == HUMIDITY and attr == 0 and value != 0xFFFF:
        return (_round1(value / 100), {})
    if what == "pressure" and cluster == PRESSURE and attr == 0:
        return (_round1(float(value)), {})
    if what == "illuminance" and cluster == ILLUMINANCE and attr == 0:
        lux = 0 if value <= 0 else 10 ** ((value - 1) / 10000)
        return (round(lux), {})
    if what == "occupancy" and cluster == OCCUPANCY and attr == 0:
        return ("on" if int(value) & 1 else "off", {})
    if what == "ias" and cluster == IAS_ZONE and attr == 0x0002:
        return ("on" if int(value) & 1 else "off", {})
    if what == "battery" and cluster == POWER_CFG and attr == 0x0021 and value != 0xFF:
        return (min(100, round(value / 2)), {})
    if what == "energy" and cluster == METERING and attr == 0x0000:
        mul = facts.get("meter_multiplier") or 1
        div = facts.get("meter_divisor") or 1
        return (round(int(value) * mul / div, 3), {})
    if what == "power" and cluster == ELECTRICAL and attr == 0x050B:
        mul = facts.get("power_multiplier") or 1
        div = facts.get("power_divisor") or 1
        return (_round1(int(value) * mul / div), {})
    return None


@dataclass
class Call:
    cluster: int
    command: str
    args: Dict[str, Any] = field(default_factory=dict)


def plan_command(plan: EntityPlan, service: str, data: Dict[str, Any]) -> List[Call]:
    """The cluster commands that carry out a service call."""
    what = plan.key.split("-", 1)[1]
    caps = plan.capabilities or {}
    tenths = int(round(float(data.get("transition", 0)) * 10)) if data.get("transition") is not None else 0
    if what == "switch":
        if service in ("turn_on", "turn_off"):
            return [Call(ON_OFF, "on" if service == "turn_on" else "off")]
        raise ValueError(f"{service} is not supported on a switch")
    if what != "light":
        raise ValueError("this entity takes no commands")
    if service == "turn_off":
        if tenths and caps.get("brightness"):
            return [Call(LEVEL, "move_to_level_with_on_off", {"level": 0, "transition_time": tenths})]
        return [Call(ON_OFF, "off")]
    if service != "turn_on":
        raise ValueError(f"{service} is not supported on a light")
    calls: List[Call] = []
    b = data.get("brightness")
    if b is not None and caps.get("brightness"):
        level = max(1, min(254, int(round(float(b) * 254 / 255))))
        calls.append(Call(LEVEL, "move_to_level_with_on_off", {"level": level, "transition_time": tenths}))
    else:
        calls.append(Call(ON_OFF, "on"))
    k = data.get("color_temp_k")
    if k is not None and caps.get("color_temp_k"):
        lo, hi = caps["color_temp_k"]
        calls.append(Call(COLOR, "move_to_color_temp", {"color_temp_mireds": k_to_mired(min(max(float(k), lo), hi)), "transition_time": tenths}))
    hs = data.get("hs")
    if hs is not None and caps.get("color") == "hs":
        h, s = float(hs[0]), float(hs[1])
        calls.append(Call(COLOR, "move_to_hue_and_saturation", {"hue": int(round((h % 360) * 254 / 360)), "saturation": int(round(min(max(s, 0), 100) * 254 / 100)), "transition_time": tenths}))
    return calls


# Attributes to read when a device is set up or comes back, per cluster.
INITIAL_READS = {
    ON_OFF: [0x0000],
    LEVEL: [0x0000],
    COLOR: [0x0007, 0x0000, 0x0001, 0x0008],
    TEMPERATURE: [0x0000],
    HUMIDITY: [0x0000],
    PRESSURE: [0x0000],
    ILLUMINANCE: [0x0000],
    OCCUPANCY: [0x0000],
    IAS_ZONE: [0x0002],
    POWER_CFG: [0x0021],
    METERING: [0x0000],
    ELECTRICAL: [0x050B],
}

# Facts read once during setup: (cluster, attribute, fact name)
FACT_READS = [
    (COLOR, 0x400A, "color_capabilities"),
    (COLOR, 0x400B, "min_mireds"),
    (COLOR, 0x400C, "max_mireds"),
    (IAS_ZONE, 0x0001, "zone_type"),
    (METERING, 0x0301, "meter_multiplier"),
    (METERING, 0x0302, "meter_divisor"),
    (ELECTRICAL, 0x0604, "power_multiplier"),
    (ELECTRICAL, 0x0605, "power_divisor"),
]


def lux(raw: int) -> float:
    """Exposed for tests: the ZCL illuminance encoding."""
    return 0 if raw <= 0 else math.pow(10, (raw - 1) / 10000)
