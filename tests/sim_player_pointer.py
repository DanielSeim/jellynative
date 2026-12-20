#!/usr/bin/env python3
"""Exercise the player pointer contract using a synthetic clip and the Linux simulator."""
import argparse
from contextlib import ExitStack
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import threading
import time

import mock_jf
from player_pointer import MARKERS, PAUSED_FRAME, POSITION, grade
from serve_fixtures import FixtureServer


def start_server(stack, server):
    stack.enter_context(server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    stack.callback(server.shutdown)
    return server.server_address[1]


def stop_simulator(simulator):
    if simulator.poll() is None:
        simulator.terminate()
    try:
        simulator.wait(timeout=5)
    except subprocess.TimeoutExpired:
        simulator.kill()
        simulator.wait()


def exercise(binary, out):
    media = out / "media"
    runtime = out / "runtime"
    out.mkdir()
    media.mkdir()
    runtime.mkdir()
    subprocess.run(
        [
            "ffmpeg", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "testsrc2=size=480x270:rate=24:duration=120",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=120",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "24", "-pix_fmt", "yuv420p",
            "-c:a", "ac3", "-shortest", str(media / "pointer.mkv"),
        ],
        check=True,
        timeout=45,
    )

    with ExitStack() as stack:
        media_log = stack.enter_context((out / "media.log").open("w", buffering=1))
        media_port = start_server(stack, FixtureServer(media, 0, sink=lambda line: print(line, file=media_log),
                                                       bind="127.0.0.1"))
        server_port = start_server(stack, ThreadingHTTPServer(("127.0.0.1", 0), mock_jf.Handler))
        (runtime / "jellyfin.json").write_text(json.dumps({
            "version": 1,
            "server": f"http://127.0.0.1:{server_port}",
            "token": mock_jf.TOKEN,
            "user_id": mock_jf.USER_ID,
            "user_name": "Fixture Viewer",
            "server_id": mock_jf.SERVER_ID,
            "server_name": "Fixture Server",
            "server_version": "10.11.0",
        }))
        (runtime / "nativejelly-playurl").write_text(json.dumps({
            "url": f"http://127.0.0.1:{media_port}/pointer.mkv", "vcodec": "h264", "acodec": "ac3", "fps": 24.0,
        }))
        for trigger in ("noidle", "clocksink", "focus"):
            (runtime / f"nativejelly-{trigger}").touch()

        sim_log = stack.enter_context((out / "sim.log").open("w"))
        sim = subprocess.Popen(
            [str(binary.resolve()), "127.0.0.1", str(server_port)],
            stdout=sim_log,
            stderr=subprocess.STDOUT,
            env={**os.environ, "NJ_RUNTIME_DIR": str(runtime.resolve()), "NJ_APP_DIR": str(Path("pkg").resolve()),
                 "NJ_WIN": "1920x1080", "SDL_AUDIODRIVER": "dummy"},
        )
        stack.callback(stop_simulator, sim)
        log = runtime / "nativejelly-events.log"

        def lines():
            return log.read_text().splitlines() if log.exists() else []

        def wait_for(description, check):
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                if sim.poll() is not None:
                    raise RuntimeError(f"simulator exited ({sim.returncode}) while waiting for {description}")
                if check():
                    return
                time.sleep(0.1)
            raise RuntimeError(f"timed out waiting for {description}")

        wait_for("the advancing player clock", lambda: any(
            "route=player" in line and (match := POSITION.search(line)) and int(match[1]) > 0
            for line in lines()
        ))
        fifo = os.open(runtime / "nativejelly-remote", os.O_RDWR | os.O_NONBLOCK)
        stack.callback(os.close, fifo)

        def send(token):
            os.write(fifo, (token + " ").encode())

        def edge(token, marker):
            start = len(lines())
            send(token)
            wait_for(marker, lambda: any(marker in line for line in lines()[start:]))
            return start

        def paused_after(start):
            observed = lines()[start:]
            return any(sum(bool(POSITION.search(line)) for line in observed[i + 1:]) >= 2
                       for i, line in enumerate(observed) if PAUSED_FRAME.search(line))

        def capture(count):
            send("shot")
            wait_for(f"HUD capture {count}", lambda: len(list(runtime.glob("shot-*.png"))) == count)

        send("pause")
        edge("pm:1400,910", MARKERS[0])
        capture(1)
        first = edge("ck:1400,910", MARKERS[1])
        wait_for("the first paused seek and playhead samples", lambda: paused_after(first))
        edge("pm:1400,942", MARKERS[2])
        second = edge("ck:1400,942", MARKERS[3])
        wait_for("the second paused seek and playhead samples", lambda: paused_after(second))
        for token, marker in zip(("pd:900,910", "pm:1200,700", "pm:700,700"), MARKERS[4:7]):
            edge(token, marker)
        capture(2)
        release = edge("pu:700,700", MARKERS[7])
        wait_for("the released drag's paused seek and playhead samples", lambda: paused_after(release))
        edge("pu:700,700", MARKERS[8])
        time.sleep(1)
        edge("pm:701,700", MARKERS[9])
        time.sleep(1)
        failures = grade(lines())
        if failures:
            raise RuntimeError("\n".join(failures))
        print("PASS: pointer clicks, held drag, release outside the scrubber, and pause restoration")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sim", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    exercise(args.sim, args.output)
