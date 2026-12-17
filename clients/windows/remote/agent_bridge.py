"""Laptop agent bridge: relay console <-> freefall-windows client.

Runs on the Windows laptop. Connects OUT to the relay (no inbound ports),
receives task/stop/observe from an approved console session, spawns the
real freefall-windows client per task, streams its output and screen
frames back. On non-Windows (or --fake) it uses a stub frame and a
configurable command, which is how the loop is tested in the VM.

Usage:
  python agent_bridge.py wss://relay.example PAIRING_CODE
  python agent_bridge.py ws://127.0.0.1:8791 testcode123 --fake-cmd "echo done"
Env:
  FREEFALL_WINDOWS_BIN  path to freefall-windows (default: freefall-windows)
"""
import asyncio, base64, io, json, os, shlex, subprocess, sys
from websockets.asyncio.client import connect

BIN = os.environ.get("FREEFALL_WINDOWS_BIN", "freefall-windows")
# Scopes Gaurav approved for this agent session, comma separated.
# Default is read/plan only; acting modes must be opted in explicitly.
ALLOWED = set(os.environ.get("FREEFALL_ALLOWED_MODES", "observe,dry-run,guide").split(","))
AUDIT = os.environ.get("FREEFALL_AUDIT_LOG", "freefall-audit.jsonl")

def audit(event, **kw):
    import time
    with open(AUDIT, "a") as f:
        f.write(json.dumps({"ts": time.time(), "event": event, **kw}) + "\n")

def grab_frame_b64():
    try:
        from PIL import ImageGrab
        img = ImageGrab.grab()
        img.thumbnail((1600, 1600))
        buf = io.BytesIO(); img.save(buf, "JPEG", quality=72)
        return base64.b64encode(buf.getvalue()).decode()
    except Exception:
        from agent_stub import fake_frame
        return fake_frame("screen (stub frame: no capture here)")

class Bridge:
    def __init__(self, ws, fake_cmd=None):
        self.ws, self.fake_cmd, self.proc = ws, fake_cmd, None

    async def send(self, obj):
        await self.ws.send(json.dumps(obj))

    async def frame(self):
        await self.send({"type": "screen", "jpeg_b64": grab_frame_b64()})

    async def run_task(self, m):
        mode = m.get("mode", "dry-run")
        if mode not in ("dry-run", "background", "guide", "drive"):
            return await self.send({"type": "error", "error": "bad_mode"})
        if mode not in ALLOWED:
            audit("scope_denied", mode=mode, text=m.get("text"))
            return await self.send({"type": "error", "error": "scope_denied",
                                    "mode": mode, "allowed": sorted(ALLOWED)})
        audit("task_start", mode=mode, text=m.get("text"),
              private=m.get("private"))
        if self.fake_cmd:
            cmd = shlex.split(self.fake_cmd)
        else:
            cmd = [BIN, "--mode", mode, "--text", m.get("text", "")]
            if m.get("private"):
                cmd += ["--private", m["private"]]
            if m.get("yes"):
                cmd += ["--yes"]
        await self.frame()
        self.proc = await asyncio.create_subprocess_exec(
            *cmd, stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT)
        async def pump():
            async for line in self.proc.stdout:
                await self.send({"type": "log",
                                 "line": line.decode(errors="replace").rstrip()})
        async def frames():
            while self.proc.returncode is None:
                await asyncio.sleep(1.0)
                if self.proc.returncode is None:
                    await self.frame()
        await asyncio.gather(pump(), frames(), self.proc.wait())
        await self.frame()
        audit("task_end", mode=mode, exit=self.proc.returncode)
        await self.send({"type": "result", "ok": self.proc.returncode == 0,
                         "exit": self.proc.returncode, "mode": mode,
                         "text": m.get("text")})
        self.proc = None

    async def handle(self, m):
        t = m.get("type")
        if t == "task":
            if self.proc:
                await self.send({"type": "error", "error": "task_running"})
            else:
                asyncio.create_task(self.run_task(m))
        elif t == "observe":
            if "observe" not in ALLOWED:
                audit("scope_denied", mode="observe")
                await self.send({"type": "error", "error": "scope_denied",
                                 "mode": "observe"})
            else:
                audit("observe")
                await self.frame()
        elif t == "stop":
            audit("stop")
            if self.proc:
                self.proc.terminate()
            await self.send({"type": "result", "ok": True, "summary": "stopped"})

async def main():
    url, code = sys.argv[1], sys.argv[2]
    fake = None
    if "--fake-cmd" in sys.argv:
        fake = sys.argv[sys.argv.index("--fake-cmd") + 1]
    async with connect(url) as ws:
        await ws.send(json.dumps({"code": code, "role": "agent"}))
        print("bridge joined", await ws.recv(), flush=True)
        bridge = Bridge(ws, fake)
        async for raw in ws:
            await bridge.handle(json.loads(raw))

if __name__ == "__main__":
    asyncio.run(main())
