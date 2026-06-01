import json
import os
from pathlib import Path
import subprocess
import sys


PACKAGE_ROOT = Path(__file__).parents[1]


def run_worker_text(request: str) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["PYTHONPATH"] = os.pathsep.join(
        filter(None, (str(PACKAGE_ROOT / "src"), env.get("PYTHONPATH")))
    )
    return subprocess.run(
        [sys.executable, "-m", "sdmflow_plugin_sdk.worker"],
        input=request,
        text=True,
        capture_output=True,
        cwd=PACKAGE_ROOT,
        env=env,
        check=False,
    )


def run_worker(request: dict[str, object]) -> subprocess.CompletedProcess[str]:
    return run_worker_text(json.dumps(request) + "\n")


def test_worker_writes_one_line_handshake_response() -> None:
    result = run_worker({"operation": "handshake"})

    assert result.returncode == 0
    assert result.stderr == ""
    assert result.stdout == (
        '{"capabilities":["cpu"],'
        '"plugin_name":"sdmflow-plugin-sdk",'
        '"plugin_version":"0.1.0",'
        '"protocol_version":"1.0"}\n'
    )


def test_worker_rejects_unknown_operation_with_structured_error() -> None:
    result = run_worker({"operation": "fit"})

    assert result.returncode != 0
    assert result.stderr == ""
    assert result.stdout == (
        '{"error":{"code":"unknown_operation","operation":"fit"}}\n'
    )


def test_worker_rejects_malformed_json_with_structured_error() -> None:
    result = run_worker_text("{not-json}\n")

    assert result.returncode != 0
    assert result.stderr == ""
    assert result.stdout == '{"error":{"code":"invalid_request"}}\n'


def test_worker_rejects_empty_input_with_structured_error() -> None:
    result = run_worker_text("")

    assert result.returncode != 0
    assert result.stderr == ""
    assert result.stdout == '{"error":{"code":"invalid_request"}}\n'


def test_worker_rejects_non_object_json_with_structured_error() -> None:
    result = run_worker_text("[]\n")

    assert result.returncode != 0
    assert result.stderr == ""
    assert result.stdout == '{"error":{"code":"invalid_request"}}\n'
