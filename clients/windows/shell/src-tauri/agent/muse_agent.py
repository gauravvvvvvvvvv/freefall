"""Freefall Muse-planner agent. Runs on the Windows laptop, stdlib only.

Brain points its planner at this process:
  provider = "openai-compatible:muse", decider = "local"
  [base_urls] openai-compatible = "http://127.0.0.1:8795/v1"

Brain -> POST /v1/chat/completions (screenshot + task). This agent queues
the request; Muse (over the tailnet) polls GET /muse/next, looks at the
frame, and POSTs command lines to /muse/reply. Those lines stream back to
the brain as the planner's reply and go through Freefall's safety gate.

Muse can also start tasks: POST /muse/task {text, mode, private}.
Acting modes need FREEFALL_ALLOWED_MODES to include them (default
observe,dry-run,guide) and the first task asks in this terminal.
Audit log: freefall-audit.jsonl next to this file.
"""
import json, os, queue, subprocess, sys, threading, time, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(os.environ.get("MUSE_AGENT_PORT", "8795"))
ALLOWED = set(os.environ.get("FREEFALL_ALLOWED_MODES",
                             "observe,dry-run,guide").split(","))
BIN = os.environ.get("FREEFALL_WINDOWS_BIN", "freefall-windows")
FAKE_CMD = os.environ.get("MUSE_AGENT_FAKE_CMD", "")
AUDIT = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                     "freefall-audit.jsonl")

requests = queue.Queue()      # planner requests waiting for Muse
replies = {}                  # id -> queue of reply text
state = {"proc": None, "approved": False, "last_log": [], "pending": None}
lock = threading.Lock()

def audit(event, **kw):
    with open(AUDIT, "a") as f:
        f.write(json.dumps({"ts": time.time(), "event": event, **kw}) + "\n")

def extract(payload):
    """Last user text + first image data-url from a chat completions call."""
    text, image = "", ""
    for m in payload.get("messages", []):
        c = m.get("content")
        if isinstance(c, str) and m.get("role") == "user":
            text = c
        elif isinstance(c, list):
            for part in c:
                if part.get("type") == "text":
                    text = part.get("text", text)
                if part.get("type") == "image_url":
                    image = part["image_url"]["url"]
    system = next((m["content"] for m in payload.get("messages", [])
                   if m.get("role") == "system"
                   and isinstance(m.get("content"), str)), "")
    return system, text, image

class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def body(self):
        n = int(self.headers.get("Content-Length", 0))
        return json.loads(self.rfile.read(n) or b"{}")

    def do_OPTIONS(self):
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.end_headers()

    def send_json(self, obj, code=200):
        data = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers(); self.wfile.write(data)

    def do_GET(self):
        if self.path == "/muse/next":
            try:
                req = requests.get(timeout=25)
                self.send_json(req)
            except queue.Empty:
                self.send_json({"type": "none"})
        elif self.path == "/muse/pairing-pending":
            self.send_json({"pending": state["pending"],
                            "approved": state["approved"],
                            "allowed": sorted(ALLOWED)})
        elif self.path == "/muse/status":
            self.send_json({"ok": True, "allowed": sorted(ALLOWED),
                            "task_running": state["proc"] is not None
                            and state["proc"].poll() is None,
                            "log": state["last_log"][-30:]})
        else:
            self.send_json({"error": "not_found"}, 404)

    def do_POST(self):
        if self.path == "/v1/chat/completions":
            return self.planner()
        if self.path == "/muse/reply":
            m = self.body()
            q = replies.get(m.get("id"))
            if not q:
                return self.send_json({"error": "unknown_id"}, 404)
            q.put(m.get("lines", ""))
            audit("planner_reply", id=m.get("id"), lines=m.get("lines"))
            return self.send_json({"ok": True})
        if self.path == "/muse/pairing-decision":
            m = self.body()
            if m.get("approve"):
                state["approved"] = True
                audit("session_approved", allowed=sorted(ALLOWED),
                      scopes=m.get("scopes"))
            else:
                audit("session_denied", pending=state["pending"])
            state["pending"] = None
            return self.send_json({"ok": True, "approved": state["approved"]})
        if self.path == "/muse/task":
            return self.task(self.body())
        if self.path == "/muse/stop":
            if state["proc"] and state["proc"].poll() is None:
                state["proc"].terminate()
            audit("stop")
            return self.send_json({"ok": True})
        self.send_json({"error": "not_found"}, 404)

    def planner(self):
        system, text, image = extract(self.body())
        rid = uuid.uuid4().hex[:12]
        q = queue.Queue(); replies[rid] = q
        requests.put({"type": "planner_request", "id": rid,
                      "system": system, "text": text, "image": image})
        audit("planner_request", id=rid, text=text[:200])
        print(f"[agent] planner request {rid}: {text[:120]}", flush=True)
        try:
            lines = q.get(timeout=600)
        except queue.Empty:
            lines = 'done "planner timed out waiting for Muse"'
        finally:
            replies.pop(rid, None)
        # Stream as OpenAI-style SSE, one chunk per line.
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for line in lines.splitlines():
            chunk = {"choices": [{"delta": {"content": line + "\n"},
                                  "finish_reason": None}]}
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
            self.wfile.flush()
        end = {"choices": [{"delta": {}, "finish_reason": "stop"}],
               "usage": {"prompt_tokens": 0, "completion_tokens": 0}}
        self.wfile.write(f"data: {json.dumps(end)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n"); self.wfile.flush()

    def task(self, m):
        mode = m.get("mode", "dry-run")
        if mode not in ALLOWED:
            audit("scope_denied", mode=mode, text=m.get("text"))
            return self.send_json({"error": "scope_denied", "mode": mode,
                                   "allowed": sorted(ALLOWED)}, 403)
        with lock:
            if state["proc"] and state["proc"].poll() is None:
                return self.send_json({"error": "task_running"}, 409)
            if not state["approved"] and not FAKE_CMD:
                # No terminal prompt: the shell app shows an approval
                # pill; Muse retries the task after approval.
                state["pending"] = {"mode": mode, "text": m.get("text"),
                                    "private": m.get("private"),
                                    "requested_scopes": sorted(ALLOWED)}
                audit("pairing_pending", mode=mode, text=m.get("text"))
                return self.send_json({"error": "pairing_pending",
                                       "pending": state["pending"]}, 202)
            if FAKE_CMD:
                cmd = FAKE_CMD.split()
            else:
                cmd = [BIN, "--mode", mode, "--text", m.get("text", "")]
                if m.get("private"):
                    cmd += ["--private", m["private"]]
                cmd += ["--yes"]  # consent already given at approval above
            state["last_log"] = []
            state["proc"] = subprocess.Popen(
                cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                text=True, errors="replace")
            audit("task_start", mode=mode, text=m.get("text"),
                  private=m.get("private"))
            threading.Thread(target=self.pump, daemon=True).start()
        self.send_json({"ok": True, "mode": mode})

    def pump(self):
        for line in state["proc"].stdout:
            state["last_log"].append(line.rstrip())
            print("[freefall]", line.rstrip(), flush=True)
        audit("task_end", exit=state["proc"].wait())

if __name__ == "__main__":
    print(f"Muse planner agent on :{PORT}, allowed modes: "
          f"{sorted(ALLOWED)}", flush=True)
    print("Brain config: provider openai-compatible:muse, "
          f"base http://127.0.0.1:{PORT}/v1, decider local", flush=True)
    ThreadingHTTPServer(("0.0.0.0", PORT), H).serve_forever()
