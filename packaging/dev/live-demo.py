#!/usr/bin/env python3
"""Drives a TeXCraft window over its control channel (docs/control-protocol.md).

    live-demo.py PORT TOKEN COMMAND [JSON-PARAMS]     an engine or interface command
    live-demo.py PORT TOKEN --screenshot PATH         the window's next frame as a PNG
    live-demo.py PORT TOKEN --wait                    waits until the window answers
"""
import json
import socket
import sys
import time


def call(port, token, method, params):
    with socket.create_connection(("127.0.0.1", port), timeout=30) as s:
        f = s.makefile("rw")
        f.write(json.dumps({"token": token}) + "\n")
        f.flush()
        hello = json.loads(f.readline())
        if not hello.get("ok"):
            sys.exit(f"refused: {hello}")
        f.write(json.dumps({"id": 1, "method": method, "params": params}) + "\n")
        f.flush()
        return json.loads(f.readline())


def main():
    port, token, what = int(sys.argv[1]), sys.argv[2], sys.argv[3]
    if what == "--wait":
        for _ in range(240):
            try:
                call(port, token, "document.revision", {})
                return
            except OSError:
                time.sleep(0.5)
        sys.exit(f"the window on port {port} did not answer")
    if what == "--screenshot":
        reply = call(port, token, "ui.screenshot", {"path": sys.argv[4]})
    else:
        params = json.loads(sys.argv[4]) if len(sys.argv) > 4 else {}
        reply = call(port, token, "engine.execute", {"command": what, "params": params})
    print(json.dumps(reply.get("result") if reply.get("ok") else reply, indent=1))
    if not reply.get("ok"):
        sys.exit(1)


main()
