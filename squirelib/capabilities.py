"""What each capability of a device model offers the window, from the Rust core's options (squire_core::options),
and the edits it builds. Nothing here knows bytes: a Change is an edit (squire_core::edit's JSON) for one model; the
Rust core builds, checks and sends its packets (rust.planned for Show bytes, core.apply_change for Apply).

DeviceCapabilities holds a model's capabilities in devices.json's order; `caps["dpi"]` is one of them. A capability
without choices (battery, profile, layout) is a plain Capability, so `"kb_layout" in caps` still answers."""
from dataclasses import dataclass, field
from typing import Optional

from . import kb_lighting, rust


def rgb(color: Optional[str], what: str = "colour") -> str:
    """#rrggbb, lower case; raises ValueError otherwise."""
    try:
        raw = bytes.fromhex((color or "").lstrip("#"))
    except ValueError:
        raw = b""
    if len(raw) != 3:
        raise ValueError(f"{what} {color!r} is not #rrggbb")
    return "#" + raw.hex()


@dataclass(frozen=True)
class Change:
    """One edit for the model `device`. Building it checks its values in the Rust core (ValueError if refused);
    `fixed` = its packets, or None for an edit built on a value read first (surface, lift-off, DPI stages)."""
    device: str
    edit: dict
    fixed: Optional[list] = field(default=None, compare=False)

    @classmethod
    def of(cls, device: str, edit: dict) -> "Change":
        return cls(device, edit, rust.planned(device, edit))

    def commands(self, settings=None) -> list:
        """Every packet this change sends, in order. One built on a read is built on `settings` (the settings the
        device holds when it is written); ValueError if the core refuses it there."""
        if self.fixed is not None:
            return list(self.fixed)
        if settings is None:
            raise ValueError("built on a value read first: no settings given")
        return rust.planned(self.device, self.edit, settings)


class Capability:
    """One capability of a model: `name` (devices.json's key) and `options` (its choices, or {})."""

    def __init__(self, name: str, device: str, options: dict):
        self.name, self.device, self.options = name, device, options

    def _change(self, **edit) -> Change:
        return Change.of(self.device, edit)


class LedZones(Capability):
    """LED zones (Keris II Origin: logo, wheel, side): mode, brightness, colour per zone."""

    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.zones = tuple(options["zones"])
        self.modes = tuple(options["modes"])
        self.write_modes = tuple(options["write_modes"])

    @staticmethod
    def matches(wanted: dict, actual: Optional[dict]) -> bool:
        """Whether a zone read as `actual` shows `wanted`: the mode; for a lit mode the brightness; the colour only
        for the modes that have one (the read-back rule of the write)."""
        if not actual or actual["mode"] != wanted["mode"]:
            return False
        if wanted["mode"] == "off":
            return True
        if actual["brightness"] != wanted["brightness"]:
            return False
        return wanted["mode"] not in ("static", "breathing", "react") or actual["color"] == wanted["color"]

    def change(self, zone: str, mode: str, brightness: int, color: str = "#000000") -> Change:
        return self._change(kind="led", zone=zone, mode=mode, brightness=int(brightness), color=color)


class Dpi(Capability):
    """DPI per stage (X = Y, with the stage colour), the active stage and the stage count."""

    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.stages, self.min, self.max, self.step = (options[k] for k in ("stages", "min", "max", "step"))

    def change(self, stage: int, dpi: int, color: Optional[str] = None) -> Change:
        """One stage (1-based); without `color` the one read just before is written back."""
        return self._change(kind="dpi", stage=stage, dpi=dpi, color=rgb(color) if color else None)

    def active_stage_change(self, stage: int) -> Change:
        return self._change(kind="active_stage", stage=stage)

    def stage_count_change(self, count: int) -> Change:
        return self._change(kind="stage_count", count=count)


class Polling(Capability):
    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.write_hz = dict(zip(options["write_hz"], options["write_codes"]))   # Hz -> code (low 3 bits of the read)

    def change(self, hz: int) -> Change:
        return self._change(kind="polling", hz=hz)


class Sensor(Capability):
    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.tuning_degrees = tuple(options["tuning_degrees"])

    def snapping_change(self, on: bool) -> Change:
        return self._change(kind="angle_snapping", on=bool(on))

    def tuning_change(self, degrees: int) -> Change:
        return self._change(kind="angle_tuning", degrees=degrees)


class Surface(Capability):
    """Lift-off and the surface preset (one command): only Armoury Crate's presets, never an unknown surface."""

    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.no_surface = options["no_surface"]
        self.no_surface_name = options["no_surface_name"]
        self.surfaces = {s["id"]: s["name"] for s in options["surfaces"]}
        # the parameters written with each preset; None for "no surface"
        self.surface_params = {**{s["id"]: s["params"] for s in options["surfaces"]}, self.no_surface: None}
        self.liftoff_codes = tuple(options["liftoff"])   # the lift-off names (low, high)

    def surface_name(self, surface_id: Optional[int]) -> Optional[str]:
        if surface_id is None:
            return None
        if surface_id == self.no_surface:
            return self.no_surface_name
        return self.surfaces.get(surface_id, f"unknown (0x{surface_id:02x})")

    def keeps(self, surface_id: Optional[int], surface_params: Optional[str]) -> bool:
        """Whether a lift-off write can carry this surface back unchanged: no surface, or a preset with the
        parameters read (a surface Squire does not know may be a calibration: never overwritten)."""
        if surface_id == self.no_surface:
            return True
        try:
            return surface_id in self.surfaces and surface_params is not None and len(bytes.fromhex(surface_params)) == 3
        except ValueError:
            return False

    def liftoff_change(self, liftoff: str) -> Change:
        return self._change(kind="liftoff", liftoff=liftoff)

    def surface_change(self, surface_id: int) -> Change:
        return self._change(kind="surface", id=surface_id)


class Power(Capability):
    """Mouse auto power-off and low-battery warning, always written together."""

    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.power_off_codes = tuple(options["power_off_minutes"])   # minutes, None = never
        self.warning_levels = tuple(options["warning_levels"])

    def change(self, power_off_minutes: Optional[int], low_warning: int) -> Change:
        return self._change(kind="power", off_minutes=power_off_minutes, low_warning=low_warning)


class KbSleep(Capability):
    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.codes = dict(zip(options["minutes"], options["codes"]))   # minutes (None = never) -> code read back

    def change(self, minutes: Optional[int]) -> Change:
        return self._change(kind="kb_sleep", minutes=minutes)


class KbWarning(Capability):
    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.levels = tuple(options["levels"])   # 0 = never

    def change(self, percent: int) -> Change:
        return self._change(kind="kb_warning", percent=percent)


class PerKey(Capability):
    """Per-key colours: never saved, nothing read back but the effect."""

    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.keys = tuple(options["keys"])
        self._layouts = {True: options["iso"], False: options["ansi"], None: options["unknown_layout"]}
        self.layouts = {name: [list(row) for row in rows] for name, rows in options["rows"].items()}   # drawing rows

    def key_ids(self, iso: Optional[bool]) -> list:
        """Every key id of the layout once, in drawing order (ISO unless the keyboard reported ANSI)."""
        return list(self._layouts[iso if iso in (True, False) else None])

    def change(self, colours: dict) -> Change:
        """{key id: "#rrggbb"} -> the packets of 14 keys each."""
        return self._change(kind="kb_keys", colours={str(key): rgb(c) for key, c in colours.items()})


class KbLighting(Capability):
    """Keyboard lighting: the effects Squire writes, their speeds and options; a value is checked and normalised by
    the Rust core (fields kb_lighting.FIELDS)."""

    def __init__(self, name, device, options):
        super().__init__(name, device, options)
        self.effects = list(options["effects"])
        self.speeds = {effect: tuple(names) for effect, names in options["speeds"].items()}
        self.directions = {effect: tuple(names) for effect, names in options["directions"].items()}
        self.thickness = tuple(options["thickness"])
        self.colour_modes = tuple(options["colour_modes"])
        self.quicksand_modes = tuple(options["quicksand_modes"])
        self.gradients = {g: tuple(tuple(stop) for stop in stops) for g, stops in options["gradient_stops"].items()}
        self.quicksand_scale = tuple(options["quicksand_scale"])

    effect_read = staticmethod(kb_lighting.effect_read)

    def value(self, effect: str, brightness: int, color: Optional[str] = "#ffffff", speed: Optional[str] = None,
              gradient: Optional[str] = None, direction: Optional[str] = None, *, thickness: Optional[str] = None,
              mode: Optional[str] = None, color2: Optional[str] = None, background: Optional[str] = None) -> dict:
        """The lighting as Squire writes it: every field of kb_lighting.FIELDS, None for one the effect does not use.
        ValueError if the core would refuse it."""
        return rust.lighting_value(self.device, {
            "effect": effect, "brightness": brightness, "color": color, "speed": speed, "gradient": gradient,
            "direction": direction, "thickness": thickness, "mode": mode, "color2": color2, "background": background})

    def value_from(self, stored: dict) -> dict:
        """value() from a dict with (some of) the fields, e.g. a remembered or pending value."""
        return rust.lighting_value(self.device, {f: stored.get(f) for f in kb_lighting.FIELDS})

    def gradient_stops_of(self, gradient: Optional[str]) -> tuple:
        """((position %, "rrggbb"), ...) of a preset or a custom "POS:RRGGBB,..." gradient; ValueError otherwise."""
        return tuple(rust.gradient_stops(self.device, gradient))

    def change(self, value: dict) -> Change:
        """Write a normalised value; the read-back is the effect in 12 00 [9]."""
        return self._change(kind="kb_lighting", light=dict(value))


CLASSES = {"led_zones": LedZones, "dpi": Dpi, "polling": Polling, "sensor": Sensor, "surface": Surface,
           "power": Power, "kb_sleep": KbSleep, "kb_warning": KbWarning, "per_key": PerKey, "kb_lighting": KbLighting}


class DeviceCapabilities:
    """The capabilities of one device model, in devices.json's order; `caps["dpi"]` is one of them."""

    def __init__(self, model, options: Optional[dict] = None):
        """`options`: the core's options for the model (default: asked from the core; tests pass their own)."""
        options = rust.options(model.id) if options is None else options
        self.id = model.id           # the model id: what CAPABILITIES is keyed by
        self.kind = model.kind
        self.save_command = bytes.fromhex(options["save_command"]) if options.get("save_command") else None
        self.items = {name: CLASSES.get(name, Capability)(name, model.id, options.get(name, {}))
                      for name in model.capabilities}

    def __getitem__(self, name: str) -> Capability:
        return self.items[name]

    def __contains__(self, name: str) -> bool:
        return name in self.items

    def __iter__(self):
        return iter(self.items.values())
