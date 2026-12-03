#!/usr/bin/env python3
"""Capture an isolated trace-backend garage regression under xvfb-run.
Usage: xvfb-run -a python3 qualification/physics/capture_garage.py BINARY OUTPUT
"""
import json
import pathlib
import subprocess
import sys
import time

binary = pathlib.Path(sys.argv[1]).resolve()
out = pathlib.Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=False)
with (out / "runtime.log").open("w") as log:
    process = subprocess.Popen([str(binary), "play", "--pilot", "--out", str(out), "--telemetry", "--record", str(out / "drive.ftd")], stdout=log, stderr=log)
    def state():
        path = out / "telemetry.jsonl"
        if not path.exists():
            return None
        lines = path.read_text().split("\n")[:-1]
        return json.loads(lines[-1])["state"] if lines else None
    try:
        deadline = time.monotonic() + 55
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(f"game exited with {process.returncode}; see runtime.log")
            current = state()
            if current and current["s"] > 65:
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("did not reach the moving turn")
        window = subprocess.check_output(["xdotool", "search", "--name", "^Fanatec Test Drive$"]).decode().splitlines()[-1]
        subprocess.run(["xdotool", "windowfocus", window], check=True)
        subprocess.run(["xdotool", "key", "g"], check=True)
        time.sleep(0.5)
        entry = state()
        subprocess.run(["import", "-window", window, str(out / "garage-entry.png")], check=True)
        time.sleep(5)
        exit_state = state()
        subprocess.run(["import", "-window", window, str(out / "garage-after-five-seconds.png")], check=True)
        (out / "pause.json").write_text(json.dumps({"entry": entry, "exit": exit_state, "same": entry == exit_state}, indent=2))
        subprocess.run(["xdotool", "key", "g"], check=True)
        time.sleep(1)
        subprocess.run(["xdotool", "key", "Escape"], check=True)
        process.wait(timeout=15)
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=15)
