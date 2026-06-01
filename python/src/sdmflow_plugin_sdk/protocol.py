from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from json import dumps


class Capability(str, Enum):
    cpu = "cpu"
    cuda = "cuda"
    checkpoint = "checkpoint"
    parameter_space = "parameter_space"


@dataclass(frozen=True, slots=True)
class Handshake:
    protocol_version: str
    plugin_name: str
    plugin_version: str
    capabilities: tuple[Capability, ...]

    def __post_init__(self) -> None:
        object.__setattr__(
            self,
            "capabilities",
            tuple(Capability(capability) for capability in self.capabilities),
        )

    def to_json(self) -> str:
        return dumps(
            {
                "protocol_version": self.protocol_version,
                "plugin_name": self.plugin_name,
                "plugin_version": self.plugin_version,
                "capabilities": [
                    capability.value for capability in self.capabilities
                ],
            },
            sort_keys=True,
            separators=(",", ":"),
        )
