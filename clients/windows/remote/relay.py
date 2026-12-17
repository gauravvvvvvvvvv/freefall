"""Freefall remote relay prototype.

Rooms keyed by pairing code. One agent (laptop) + consoles (Muse browser,
phone). Relay forwards JSON only, stores nothing. Production version adds
E2E encryption, device identity, scopes and approval; this proves the loop.
"""
import asyncio, json, sys
from websockets.asyncio.server import serve

rooms = {}  # code -> {"agent": ws|None, "consoles": set()}

async def handler(ws):
    code = role = None
    try:
        hello = json.loads(await asyncio.wait_for(ws.recv(), 10))
        code, role = hello["code"], hello["role"]
        assert role in ("agent", "console") and len(code) >= 6
        room = rooms.setdefault(code, {"agent": None, "consoles": set()})
        if role == "agent":
            room["agent"] = ws
        else:
            room["consoles"].add(ws)
        await ws.send(json.dumps({"type": "joined", "role": role,
                                  "agent_online": room["agent"] is not None}))
        async for raw in ws:
            msg = json.loads(raw)
            if role == "console":
                if room["agent"] is None:
                    await ws.send(json.dumps({"type": "error", "error": "agent_offline"}))
                else:
                    await room["agent"].send(raw)
            else:
                for c in list(room["consoles"]):
                    await c.send(raw)
    except Exception as e:
        try:
            await ws.send(json.dumps({"type": "error", "error": str(e)}))
        except Exception:
            pass
    finally:
        if code in rooms:
            room = rooms[code]
            if room["agent"] is ws:
                room["agent"] = None
            room["consoles"].discard(ws)

async def main():
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8790
    async with serve(handler, "127.0.0.1", port):
        print(f"relay on ws://127.0.0.1:{port}", flush=True)
        await asyncio.Future()

if __name__ == "__main__":
    asyncio.run(main())
