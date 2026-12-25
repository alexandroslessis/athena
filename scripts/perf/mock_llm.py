"""A mock OpenAI-compatible model server for performance runs: streams a markdown reply at a fixed
rate, so measurements don't depend on a real model or the GPU.

    python mock_llm.py [--port 47900] [--tps 80] [--tokens 1500]
"""

import argparse
import json
import os
import re
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ARGS = None
LOCK = threading.Lock()
REQUESTS = 0
# The last request of a subagent that goes on after its end (its messages), by its kind.
SENT = {}

PARAGRAPH = (
    "Performance work starts with a measurement, not a guess. The backend streams tokens as they "
    "arrive, the page batches them into frames, and markdown is parsed incrementally. "
)
CODE = (
    "```rust\nfn fib(n: u64) -> u64 {\n    match n {\n        0 | 1 => n,\n"
    "        _ => fib(n - 1) + fib(n - 2),\n    }\n}\n```\n\n"
)


def reply_text(tokens):
    """About `tokens` four-character tokens of mixed markdown."""
    parts, size, section = [], 0, 1
    while size < tokens * 4:
        block = (
            f"## Section {section}\n\n{PARAGRAPH * 3}\n\n"
            f"- first point about item {section}\n- second point, with `inline code`\n"
            f"- third point and a [link](https://example.com/{section})\n\n{CODE}"
            f"| col a | col b |\n|---|---|\n| {section} | {section * 2} |\n\n"
        )
        parts.append(block)
        size += len(block)
        section += 1
    text = "".join(parts)
    return text[: tokens * 4]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def _json(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path.rstrip("/").endswith("/models"):
            return self._json(200, {"object": "list", "data": [
                {"id": "mock", "object": "model", "owned_by": "mock", "context_length": 131072}]})
        self._json(404, {"error": "not found"})

    def do_POST(self):
        global REQUESTS
        length = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(length) or b"{}")
        if os.environ.get("MOCK_LLM_DUMP"):
            with open(os.environ["MOCK_LLM_DUMP"], "a") as dump:
                dump.write(json.dumps([
                    {"role": m.get("role"), "content": str(m.get("content"))[:300]}
                    for m in body.get("messages", []) if m.get("role") != "system"]) + "\n")
        with LOCK:
            REQUESTS += 1
        created = int(time.time())
        if not body.get("stream"):
            return self._json(200, {
                "id": "mock", "object": "chat.completion", "created": created, "model": "mock",
                "choices": [{"index": 0, "finish_reason": "stop",
                             "message": {"role": "assistant", "content": "Mock session title"}}],
                "usage": {"prompt_tokens": 50, "completion_tokens": 4, "total_tokens": 54}})

        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()

        def send(obj):
            data = f"data: {obj if isinstance(obj, str) else json.dumps(obj)}\n\n".encode()
            self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n")
            self.wfile.flush()

        # "please write file NAME": one write_file call (to exercise checkpoints), then a short
        # reply once its result is in.
        messages = body.get("messages") or []
        last = messages[-1] if messages else {}
        asked = last.get("content") if last.get("role") == "user" else None
        asked = asked if isinstance(asked, str) else " ".join(
            p.get("text", "") for p in (asked or []) if isinstance(p, dict))
        if asked and "please write file" in asked:
            name = asked.split("please write file", 1)[1].split()[0] if asked.split("please write file", 1)[1].split() else "note.txt"
            call = {"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                    "choices": [{"index": 0, "finish_reason": None, "delta": {"tool_calls": [{
                        "index": 0, "id": f"call_{REQUESTS}", "type": "function",
                        "function": {"name": "write_file", "arguments": json.dumps(
                            {"path": name, "content": f"written by the mock, request {REQUESTS}\n"})}}]}}]}
            send(call)
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
                  "usage": {"prompt_tokens": 3000, "completion_tokens": 20, "total_tokens": 3020}})
            send("[DONE]")
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
            return
        # "please count terminal" / "please count script": a call that prints a line a second for
        # six seconds (the CP10.3 live check: the card must show the lines before the call ends).
        # `terminal` runs a bash loop (the check needs Git Bash); `script` is a PowerShell
        # `run_script`, which every Windows machine has.
        # The runtime may add context after the prompt, so the words after "please count" decide.
        if asked and "please count" in asked:
            kind = (asked.split("please count", 1)[1].split() or ["terminal"])[0]
            if kind == "script":
                name, arguments = "run_script", {
                    "language": "powershell", "timeout": 60,
                    "code": "1..6 | ForEach-Object { \"tick $_\"; Start-Sleep -Seconds 1 }"}
            else:
                name, arguments = "terminal", {
                    "command": "for i in 1 2 3 4 5 6; do echo tick $i; sleep 1; done", "timeout": 60}
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "finish_reason": None, "delta": {"tool_calls": [{
                      "index": 0, "id": f"call_{REQUESTS}", "type": "function",
                      "function": {"name": name, "arguments": json.dumps(arguments)}}]}}]})
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]})
            send("[DONE]")
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
            return
        # "please run slow": a terminal call that takes ten minutes; "please run big": one that
        # prints two million lines (to exercise Stop and huge outputs).
        if asked and ("please run slow" in asked or "please run big" in asked):
            command = ("Start-Sleep -Seconds 600" if "slow" in asked
                       else "1..2000000 | ForEach-Object { \"line $_ of a long listing\" }")
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "finish_reason": None, "delta": {"tool_calls": [{
                      "index": 0, "id": f"call_{REQUESTS}", "type": "function",
                      "function": {"name": "terminal", "arguments": json.dumps(
                          {"command": command, "timeout": 900})}}]}}]})
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]})
            send("[DONE]")
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
            return
        # "please start background": four commands started in the background at once (the CP11.24
        # live check): a server that prints until stopped, a build that ends with 3, one that
        # floods, one that is left running. Each writes a `.alive` file in its folder while it
        # lives; the word after `#` names it.
        if asked and "please start background" in asked:
            commands = [
                'i=0; while true; do i=$((i+1)); echo "dev line $i"; date +%s%N > dev.alive; '
                'sleep 0.3; done # dev',
                'for i in 1 2 3; do echo "build step $i"; sleep 1; done; exit 3 # build',
                'while true; do yes "a very chatty process line, again and again" | head -n 200000; '
                'date +%s%N > flood.alive; done # flood',
                'while true; do echo "still watching"; date +%s%N > watch.alive; sleep 0.3; '
                'done # watch',
            ]
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "finish_reason": None, "delta": {"tool_calls": [{
                      "index": i, "id": f"call_{REQUESTS}_{i}", "type": "function",
                      "function": {"name": "terminal", "arguments": json.dumps(
                          {"command": command, "background": True})}}
                      for i, command in enumerate(commands)]}}]})
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]})
            send("[DONE]")
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
            return
        # "please ask": a turn that stops for the user twice (the CP5.3 live check): a clarify
        # question with two choices, then a terminal call that is flagged for approval (`chmod 777`
        # is on the dangerous list; on Windows the shell says it does not know it, so allowing it
        # changes nothing), then a reply that quotes both tool results.
        def text_of(m):
            content = m.get("content")
            return content if isinstance(content, str) else " ".join(
                p.get("text", "") for p in (content or []) if isinstance(p, dict))

        def chunk(delta, finish=None):
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})

        def words(text, field="content", seconds=0.0):
            """`text` in four-character pieces, spread over `seconds`."""
            pieces = [text[i:i + 4] for i in range(0, len(text), 4)]
            for piece in pieces:
                chunk({field: piece})
                time.sleep(seconds / len(pieces))

        def script(code):
            chunk({"tool_calls": [{
                "index": 0, "id": f"call_{REQUESTS}", "type": "function",
                "function": {"name": "run_script", "arguments": json.dumps(
                    {"language": "powershell", "timeout": 120, "code": code})}}]})
            chunk({}, "tool_calls")

        def end():
            send("[DONE]")
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()

        # The agent is told that background work ended (the CP11.25 live check): what came since its
        # last words, and how many jobs the whole conversation tells of, each counted every time.
        def is_told(m):
            return m.get("role") == "user" and "[BACKGROUND WORK ENDED" in text_of(m)

        def jobs_of(told_in):
            return re.findall(r"^## (?:Subagent|Process) (\S+): (.+)$",
                              "\n".join(text_of(m) for m in told_in), re.M)

        spoke = max((i for i, m in enumerate(messages) if m.get("role") == "assistant"), default=-1)
        fresh = [m for m in messages[spoke + 1:] if is_told(m)]
        if fresh:
            ends = [end for _, end in jobs_of(fresh)]
            said = " ".join(text_of(m) for m in fresh)
            every = [name for name, _ in jobs_of(m for m in messages if is_told(m))]
            words(f"TOLD completed={ends.count('completed')} failed={ends.count('failed')} "
                  f"closed={ends.count('ended when Athena was closed')} "
                  f"answers={said.count('ANSWER words')} built={'yes' if 'built it' in said else 'no'} "
                  f"all={len(every)} once={'yes' if len(set(every)) == len(every) else 'no'}")
            chunk({}, "stop")
            return end()
        # "please work behind" (CP11.25): two subagents and two commands in the background, all but
        # the last of which end by themselves. The call says nothing of `background`: that is the
        # default (CP12.5). The second subagent ends seconds after the first.
        if asked and "please work behind" in asked:
            calls = [
                ("delegate_task", {"tasks": [
                    {"goal": "mock child words one"}, {"goal": "mock child words two"}]}),
                ("terminal", {"command": "sleep 25; echo built it; exit 3 # build",
                              "background": True, "notify": True}),
                ("terminal", {"command": "while true; do echo still; sleep 1; done # left",
                              "background": True, "notify": True}),
            ]
            chunk({"tool_calls": [{
                "index": i, "id": f"call_{REQUESTS}_{i}", "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)}}
                for i, (name, arguments) in enumerate(calls)]})
            chunk({}, "tool_calls")
            return end()
        # "please delegate": three subagents at once (the CP11.21 live check). Each thinks, writes
        # and runs a script; "words" ends by itself, "told" says whether the user's message reached
        # it, "stopped" would run for a minute. The parent's reply says what it was given of them:
        # their summaries (a stopped one's last words), and nothing of what they thought, ran and
        # wrote on the way.
        told = " ".join(text_of(m) for m in messages if m.get("role") == "user" and not is_told(m))
        child = next((kind for kind in ("words", "told", "stopped", "again")
                      if f"mock child {kind}" in told), None)
        if child:
            if not any(m.get("role") == "tool" for m in messages):
                words(f"The task is {child}. ", "reasoning_content", 0.5)
                words(f"CHILD-WORKING on {child}. " * 12, seconds=2.5)
                ticks = 12 if "mock child words two" in told else 4
                script("Start-Sleep -Seconds 60" if child == "stopped"
                       else f"1..{ticks} | ForEach-Object {{ \"tick $_\"; Start-Sleep -Seconds 1 }}")
                return end()
            # One that goes on after its end (the CP12.3 live check): how many messages made it, and
            # whether all it was sent before comes first, unchanged (the provider's cache holds).
            if child == "again":
                before = SENT.get(child, [])
                SENT[child] = messages
                times = sum(1 for m in messages if m.get("role") == "user" and text_of(m).strip() == "go on")
                words(f"ANSWER again times={times} "
                      f"same={'yes' if messages[:len(before)] == before else 'no'}", seconds=1.0)
                chunk({}, "stop")
                return end()
            heard = "look in src" in " ".join(text_of(m) for m in messages)
            words(f"ANSWER {child} heard={'yes' if heard else 'no'}", seconds=1.0)
            chunk({}, "stop")
            return end()
        # "please delegate two askers" (CP11.22): the two do what "please ask" says below, so each has
        # a question and a flagged command for the user.
        if asked and "please delegate" in asked:
            goals = (["please ask as the first", "please ask as the second"] if "askers" in asked
                     else ["mock child again"] if "please delegate again" in asked
                     else [f"mock child {kind}" for kind in ("words", "told", "stopped")])
            chunk({"tool_calls": [{
                "index": 0, "id": f"call_{REQUESTS}", "type": "function",
                "function": {"name": "delegate_task", "arguments": json.dumps(
                    {"tasks": [{"goal": goal} for goal in goals], "background": False})}}]})
            chunk({}, "tool_calls")
            return end()
        if last.get("role") == "tool" and "please work behind" in told:
            words("STARTED")
            chunk({}, "stop")
            return end()
        if last.get("role") == "tool" and "please delegate" in told:
            given = " ".join(text_of(m) for m in messages if m.get("role") == "tool")
            if "askers" in told:
                words(f"ASKERS answered={given.count('ANSWERS colour=blue command=ran')}")
                chunk({}, "stop")
                return end()
            statuses = [word for word in ("completed", "interrupted", "failed") if f'"{word}"' in given]
            answers = [kind for kind in ("words", "told") if f"ANSWER {kind}" in given]
            inner = ("The task is", "CHILD-WORKING on words", "CHILD-WORKING on told", "tick 4")
            words(f"DELEGATED statuses={'+'.join(statuses)} answers={'+'.join(answers)} "
                  f"leaked={'yes' if any(part in given for part in inner) else 'no'}")
            chunk({}, "stop")
            return end()
        # The prompt may be followed by context the runtime adds as a user message.
        user_ix = max((i for i, m in enumerate(messages)
                       if m.get("role") == "user" and "please ask" in text_of(m)), default=-1)
        turn_text = text_of(messages[user_ix]) if user_ix >= 0 else ""
        if "please ask" in turn_text:
            results = [m.get("content") for m in messages[user_ix + 1:] if m.get("role") == "tool"]
            results = [r if isinstance(r, str) else json.dumps(r) for r in results]

            def tool_call(name, arguments):
                send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                      "choices": [{"index": 0, "finish_reason": None, "delta": {"tool_calls": [{
                          "index": 0, "id": f"call_{REQUESTS}", "type": "function",
                          "function": {"name": name, "arguments": json.dumps(arguments)}}]}}]})
                send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                      "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
                      "usage": {"prompt_tokens": 3000, "completion_tokens": 20, "total_tokens": 3020}})

            if len(results) == 0:
                tool_call("clarify", {"questions": [
                    {"question": "Which colour should the report be?", "choices": ["blue", "green"]}]})
            elif len(results) == 1:
                tool_call("terminal", {"command": "chmod 777 live-check-note.txt",
                                       "description": "Makes the check note world-writable"})
            else:
                try:
                    colour = json.loads(results[0])["responses"][0]["user_response"]
                except Exception:
                    colour = "?"
                verdict = "denied" if "BLOCKED" in results[1] else "ran"
                body = f"ANSWERS colour={colour} command={verdict}"
                send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                      "choices": [{"index": 0, "delta": {"content": body}, "finish_reason": None}]})
                send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                      "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                      "usage": {"prompt_tokens": 3000, "completion_tokens": 40, "total_tokens": 3040}})
            send("[DONE]")
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()
            return
        # "please hang": a few words, then the stream stalls (an unresponsive provider).
        if asked and "please hang" in asked:
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": {"content": "Thinking about"}, "finish_reason": None}]})
            time.sleep(3600)
            return
        text = "Wrote it." if last.get("role") == "tool" else reply_text(ARGS.tokens)
        interval = 1.0 / ARGS.tps
        start = time.perf_counter()
        for i in range(0, len(text), 4):
            send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
                  "choices": [{"index": 0, "delta": {"content": text[i:i + 4]}, "finish_reason": None}]})
            # Keep the average rate exact (sleep to the schedule, not per chunk).
            delay = start + (i // 4 + 1) * interval - time.perf_counter()
            if delay > 0:
                time.sleep(delay)
        send({"id": "mock", "object": "chat.completion.chunk", "created": created, "model": "mock",
              "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
              "usage": {"prompt_tokens": 3000, "completion_tokens": len(text) // 4,
                        "total_tokens": 3000 + len(text) // 4}})
        send("[DONE]")
        self.wfile.write(b"0\r\n\r\n")
        self.wfile.flush()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=47900)
    parser.add_argument("--tps", type=float, default=80)
    parser.add_argument("--tokens", type=int, default=1500)
    ARGS = parser.parse_args()
    print(f"mock model on http://127.0.0.1:{ARGS.port}/v1 at {ARGS.tps} tok/s, {ARGS.tokens} tokens", flush=True)
    ThreadingHTTPServer(("127.0.0.1", ARGS.port), Handler).serve_forever()
