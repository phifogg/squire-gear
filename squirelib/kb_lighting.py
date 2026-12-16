"""The keyboard lighting's effect groups the window draws and edits by (Falchion RX LP; the choices themselves come
from the Rust core's options, squirelib.capabilities). "off" is AC's black static at 4 %: the keyboard then reads
static (effect_read)."""

OFF = "off"
OPTION_EFFECTS = ("starry-night", "current", "raindrop")            # colour mode, second colour, background
GRADIENT_EFFECTS = ("rainbow", "ripple")                            # gradient, thickness, direction
SECOND_COLOUR = "#ff00ff"               # AC's second colour when switching to double
DIRECTION_ALIASES = {"left-to-right": "right", "right-to-left": "left"}    # names used before 2026-11-22
COLOURLESS = frozenset(["color-cycle", "rainbow", "ripple", "quicksand", OFF])  # no colour to pick
# The fields of a lighting value (capabilities.KbLighting.value); a field the effect does not use is None.
FIELDS = ("effect", "brightness", "color", "speed", "gradient", "direction", "thickness", "mode", "color2",
          "background")


def effect_read(effect: str) -> str:
    """The effect 12 00 [9] reports after `effect` was written ("off" is a black static)."""
    return "static" if effect == OFF else effect
