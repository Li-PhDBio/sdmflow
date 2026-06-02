from dataclasses import FrozenInstanceError

import pytest

from sdmflow_plugin_sdk import Capability, Handshake


def test_capability_contains_required_worker_features() -> None:
    assert {capability.value for capability in Capability} >= {
        "cpu",
        "cuda",
        "checkpoint",
        "parameter_space",
    }


def test_handshake_is_immutable_and_copies_capabilities() -> None:
    capabilities = [Capability.cpu, Capability.checkpoint]
    handshake = Handshake(
        protocol_version="1.0",
        plugin_name="example-worker",
        plugin_version="2.3.4",
        capabilities=capabilities,
    )

    capabilities.append(Capability.cuda)

    assert handshake.capabilities == (Capability.cpu, Capability.checkpoint)
    with pytest.raises(FrozenInstanceError):
        handshake.plugin_name = "changed-worker"


def test_handshake_to_json_is_stable() -> None:
    handshake = Handshake(
        protocol_version="1.0",
        plugin_name="example-worker",
        plugin_version="2.3.4",
        capabilities=(Capability.cpu, Capability.checkpoint),
    )

    expected = (
        '{"capabilities":["cpu","checkpoint"],'
        '"plugin_name":"example-worker",'
        '"plugin_version":"2.3.4",'
        '"protocol_version":"1.0"}'
    )
    assert handshake.to_json() == expected
    assert handshake.to_json() == expected
