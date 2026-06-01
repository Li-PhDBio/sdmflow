from __future__ import annotations

from json import JSONDecodeError, dumps, loads
import sys
from typing import TextIO

from .protocol import Capability, Handshake


HANDSHAKE = Handshake(
    protocol_version="1.0",
    plugin_name="sdmflow-plugin-sdk",
    plugin_version="0.1.0",
    capabilities=(Capability.cpu,),
)


def main(stdin: TextIO = sys.stdin, stdout: TextIO = sys.stdout) -> int:
    try:
        request = loads(stdin.readline())
    except JSONDecodeError:
        stdout.write('{"error":{"code":"invalid_request"}}\n')
        return 1

    if not isinstance(request, dict):
        stdout.write('{"error":{"code":"invalid_request"}}\n')
        return 1

    operation = request.get("operation")

    if operation == "handshake":
        stdout.write(f"{HANDSHAKE.to_json()}\n")
        return 0

    stdout.write(
        f"{dumps({'error': {'code': 'unknown_operation', 'operation': operation}}, sort_keys=True, separators=(',', ':'))}\n"
    )
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
