"""What a read or a write returns, as the Rust core's JSON fills it (same field names), and the wording for a
connection."""
from dataclasses import dataclass, field
from typing import Optional

CONNECTION_LABELS = {"omni": "Omni receiver", "wired": "Wired", "bluetooth": "Bluetooth"}


@dataclass
class Battery:
    device: str              # model id from devices.json ("keris-ii-origin"): the identity
    name: str
    connection: str          # "omni" | "wired" | "bluetooth" (level only: no charging flag, no warning level)
    percent: Optional[int]   # None = not reachable
    charging: bool = False
    status: str = "ok"       # ok | asleep | no-response | no-access | error
    low_warning: Optional[int] = None  # device-configured low-battery warning level in %
    raw: str = ""
    kind: str = ""           # "keyboard" | "mouse": icons and wording only


@dataclass
class WriteResult:
    status: str                    # ok | mismatch | asleep | no-response | no-access | not-found | error | dry-run
    sent: list = field(default_factory=list)       # hex of every packet sent (or that would be sent)
    before: Optional[dict] = None  # value read before the write
    after: Optional[dict] = None   # value read back after the write
    saved: bool = False
    message: str = ""


def connection_label(connection: str) -> str:
    return CONNECTION_LABELS.get(connection, connection)
