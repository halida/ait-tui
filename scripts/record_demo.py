#!/usr/bin/env python3
"""
Record an automated asciicast v2 demo of ait-tui using a built-in zero-dependency
mock aitd WebSocket JSON-RPC server.

Outputs (under git-ignored target/demo-site/):
  - target/demo-site/demo.cast      (standard asciicast v2 recording)
  - target/demo-site/chapters.json  (exact chapter timestamps & subtitles)
  - target/demo-site/index.html     (copied from scripts/demo_template.html)
  - target/demo-site/vendor/*       (xterm.js + addons, downloaded once if missing)

Usage:
  python3 scripts/record_demo.py
  scripts/publish_gh_pages.sh [--push]
"""

from __future__ import annotations

import base64
import codecs
import fcntl
import hashlib
import json
import os
import pty
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import termios
import threading
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
SITE_DIR = ROOT / "target" / "demo-site"
TEMPLATE_PATH = ROOT / "scripts" / "demo_template.html"
CAST_PATH = SITE_DIR / "demo.cast"
CHAPTERS_PATH = SITE_DIR / "chapters.json"
LOG_PATH = ROOT / "target" / "demo-record.log"

VENDOR_FILES = {
    "xterm.js": "https://cdn.jsdelivr.net/npm/@xterm/xterm@5.5.0/lib/xterm.js",
    "xterm.css": "https://cdn.jsdelivr.net/npm/@xterm/xterm@5.5.0/css/xterm.css",
    "addon-canvas.js": "https://cdn.jsdelivr.net/npm/@xterm/addon-canvas@0.7.0/lib/addon-canvas.js",
    "addon-unicode11.js": "https://cdn.jsdelivr.net/npm/@xterm/addon-unicode11@0.8.0/lib/addon-unicode11.js",
}

COLS = 140
ROWS = 38

WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


# ---------------------------------------------------------------------------
# Minimal RFC 6455 WebSocket server (stdlib only)
# ---------------------------------------------------------------------------


class WebSocketConn:
    def __init__(self, sock: socket.socket) -> None:
        self.sock = sock
        self._send_lock = threading.Lock()
        self.closed = False

    def send_text(self, text: str) -> None:
        payload = text.encode("utf-8")
        header = bytearray([0x81])  # FIN + text frame
        length = len(payload)
        if length < 126:
            header.append(length)
        elif length < 65536:
            header.append(126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(127)
            header.extend(struct.pack("!Q", length))
        with self._send_lock:
            if self.closed:
                return
            try:
                self.sock.sendall(bytes(header) + payload)
            except OSError:
                self.closed = True

    def send_json(self, obj: dict[str, Any]) -> None:
        self.send_text(json.dumps(obj, ensure_ascii=False))

    def send_pong(self, payload: bytes) -> None:
        header = bytearray([0x8A, len(payload)])
        with self._send_lock:
            if self.closed:
                return
            try:
                self.sock.sendall(bytes(header) + payload)
            except OSError:
                self.closed = True

    def _recv_exact(self, n: int) -> bytes | None:
        buf = bytearray()
        while len(buf) < n:
            try:
                chunk = self.sock.recv(n - len(buf))
            except OSError:
                return None
            if not chunk:
                return None
            buf.extend(chunk)
        return bytes(buf)

    def recv_text(self) -> str | None:
        while True:
            head = self._recv_exact(2)
            if not head:
                return None
            b1, b2 = head[0], head[1]
            opcode = b1 & 0x0F
            masked = (b2 & 0x80) != 0
            length = b2 & 0x7F
            if length == 126:
                ext = self._recv_exact(2)
                if not ext:
                    return None
                length = struct.unpack("!H", ext)[0]
            elif length == 127:
                ext = self._recv_exact(8)
                if not ext:
                    return None
                length = struct.unpack("!Q", ext)[0]
            mask = self._recv_exact(4) if masked else b""
            if masked and not mask:
                return None
            payload = self._recv_exact(length) if length > 0 else b""
            if payload is None:
                return None
            if masked:
                payload = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
            if opcode == 0x8:  # close
                self.closed = True
                return None
            if opcode == 0x9:  # ping
                self.send_pong(payload)
                continue
            if opcode == 0xA:  # pong
                continue
            if opcode == 0x1:  # text
                return payload.decode("utf-8", errors="replace")


def ws_handshake(sock: socket.socket) -> bool:
    data = b""
    while b"\r\n\r\n" not in data:
        chunk = sock.recv(4096)
        if not chunk:
            return False
        data += chunk
    headers_text = data.split(b"\r\n\r\n", 1)[0].decode("latin1", errors="ignore")
    ws_key = None
    for line in headers_text.split("\r\n")[1:]:
        if ":" in line:
            k, v = line.split(":", 1)
            if k.strip().lower() == "sec-websocket-key":
                ws_key = v.strip()
                break
    if not ws_key:
        return False
    accept = base64.b64encode(
        hashlib.sha1((ws_key + WS_GUID).encode("ascii")).digest()
    ).decode("ascii")
    resp = (
        "HTTP/1.1 101 Switching Protocols\r\n"
        "Upgrade: websocket\r\n"
        "Connection: Upgrade\r\n"
        f"Sec-WebSocket-Accept: {accept}\r\n"
        "\r\n"
    )
    sock.sendall(resp.encode("ascii"))
    return True


# ---------------------------------------------------------------------------
# Mock aitd server with scripted realistic demo data
# ---------------------------------------------------------------------------


class MockAitd:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.conn: WebSocketConn | None = None
        self.stop_event = threading.Event()
        self.client_ready = threading.Event()
        self.server_sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.server_sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.server_sock.bind(("127.0.0.1", 0))
        self.port = self.server_sock.getsockname()[1]
        self.server_sock.listen(4)
        self.server_sock.settimeout(0.5)

        self.providers = [
            {"provider": "codex", "available": True, "error": None},
            {"provider": "claude", "available": True, "error": None},
        ]
        self.models_by_provider: dict[str, list[dict[str, Any]]] = {
            "codex": [
                {
                    "id": "gpt-5.3-codex",
                    "label": "GPT-5.3 Codex",
                    "thinkingOptions": [
                        {"id": "low", "label": "Low"},
                        {"id": "medium", "label": "Medium"},
                        {"id": "high", "label": "High"},
                    ],
                },
                {
                    "id": "gpt-5.4",
                    "label": "GPT-5.4",
                    "thinkingOptions": [
                        {"id": "low", "label": "Low"},
                        {"id": "medium", "label": "Medium"},
                        {"id": "high", "label": "High"},
                    ],
                },
                {
                    "id": "o3-mini",
                    "label": "o3-mini",
                    "thinkingOptions": [
                        {"id": "medium", "label": "Medium"},
                        {"id": "high", "label": "High"},
                    ],
                },
            ],
            "claude": [
                {
                    "id": "claude-sonnet-4-5",
                    "label": "Claude Sonnet 4.5",
                    "thinkingOptions": [
                        {"id": "off", "label": "Off"},
                        {"id": "low", "label": "Low"},
                        {"id": "medium", "label": "Medium"},
                        {"id": "high", "label": "High"},
                    ],
                },
                {
                    "id": "claude-opus-4-5",
                    "label": "Claude Opus 4.5",
                    "thinkingOptions": [
                        {"id": "medium", "label": "Medium"},
                        {"id": "high", "label": "High"},
                    ],
                },
            ],
        }
        self.default_modes = [
            {"id": "code", "label": "Code"},
            {"id": "plan", "label": "Plan"},
            {"id": "review", "label": "Review"},
        ]

        self.workspaces: dict[str, dict[str, Any]] = {
            "ws-billing": {
                "id": "ws-billing",
                "projectId": "proj-core",
                "name": "billing-api",
                "title": "billing-api",
                "projectDisplayName": "Core Platform",
                "workspaceDirectory": "/workspace/billing-api",
                "status": "needs_input",
                "statusEnteredAt": "2026-12-19T11:10:00Z",
                "activityAt": "2026-12-19T11:12:00Z",
                "labels": ["pending"],
            },
            "ws-web": {
                "id": "ws-web",
                "projectId": "proj-frontend",
                "name": "web-console",
                "title": "web-console",
                "projectDisplayName": "Web Console",
                "workspaceDirectory": "/workspace/web-console",
                "status": "running",
                "statusEnteredAt": "2026-12-19T11:08:00Z",
                "activityAt": "2026-12-19T11:11:00Z",
                "labels": [],
            },
            "ws-docs": {
                "id": "ws-docs",
                "projectId": "proj-core",
                "name": "docs-site",
                "title": "docs-site",
                "projectDisplayName": "Core Platform",
                "workspaceDirectory": "/workspace/docs-site",
                "status": "attention",
                "statusEnteredAt": "2026-12-19T11:05:00Z",
                "activityAt": "2026-12-19T11:09:00Z",
                "labels": [],
            },
        }

        self.agents: dict[str, dict[str, Any]] = {
            "ag-rate": {
                "id": "ag-rate",
                "provider": "codex",
                "cwd": "/workspace/billing-api",
                "workspaceId": "ws-billing",
                "model": "gpt-5.3-codex",
                "effectiveThinkingOptionId": "medium",
                "thinkingOptionId": "medium",
                "currentModeId": "code",
                "availableModes": self.default_modes,
                "status": "running",
                "title": "重构计费限流",
                "requiresAttention": True,
                "attentionReason": "permission",
                "pendingPermissions": [
                    {
                        "id": "perm-cargo-test",
                        "provider": "codex",
                        "name": "shell",
                        "kind": "tool",
                        "detail": {
                            "type": "shell",
                            "command": "cargo test -p billing-api rate_limit",
                        },
                        "ownerAgentId": "ag-rate",
                    }
                ],
                "updatedAt": "2026-12-19T11:12:00Z",
            },
            "ag-sql": {
                "id": "ag-sql",
                "provider": "claude",
                "cwd": "/workspace/billing-api",
                "workspaceId": "ws-billing",
                "model": "claude-sonnet-4-5",
                "effectiveThinkingOptionId": "low",
                "thinkingOptionId": "low",
                "currentModeId": "code",
                "availableModes": self.default_modes,
                "status": "idle",
                "title": "排查慢查询",
                "requiresAttention": False,
                "pendingPermissions": [],
                "updatedAt": "2026-12-19T11:06:00Z",
            },
            "ag-chart": {
                "id": "ag-chart",
                "provider": "codex",
                "cwd": "/workspace/web-console",
                "workspaceId": "ws-web",
                "model": "gpt-5.3-codex",
                "effectiveThinkingOptionId": "high",
                "thinkingOptionId": "high",
                "currentModeId": "code",
                "availableModes": self.default_modes,
                "status": "running",
                "title": "升级图表组件",
                "requiresAttention": False,
                "pendingPermissions": [],
                "updatedAt": "2026-12-19T11:11:00Z",
            },
            "ag-docs": {
                "id": "ag-docs",
                "provider": "claude",
                "cwd": "/workspace/docs-site",
                "workspaceId": "ws-docs",
                "model": "claude-sonnet-4-5",
                "effectiveThinkingOptionId": "medium",
                "thinkingOptionId": "medium",
                "currentModeId": "code",
                "availableModes": self.default_modes,
                "status": "idle",
                "title": "补全 API 文档",
                "requiresAttention": False,
                "pendingPermissions": [],
                "updatedAt": "2026-12-19T11:09:00Z",
            },
        }

        self.timelines: dict[str, list[dict[str, Any]]] = {
            "ag-rate": [
                self._entry(
                    "codex",
                    1,
                    "t0",
                    {
                        "type": "user_message",
                        "text": "把 billing-api 的令牌桶限流改成滑动窗口，并补齐并发单测。",
                    },
                ),
                self._entry(
                    "codex",
                    2,
                    "t0",
                    {
                        "type": "reasoning",
                        "text": "先检查 src/middleware/rate_limit.rs 现有接口，保持对外 middleware 签名兼容。",
                    },
                ),
                self._entry(
                    "codex",
                    3,
                    "t0",
                    {
                        "type": "tool_call",
                        "callId": "call-edit-rl",
                        "name": "edit",
                        "status": "completed",
                        "detail": {
                            "type": "edit",
                            "filePath": "src/middleware/rate_limit.rs",
                        },
                    },
                ),
                self._entry(
                    "codex",
                    4,
                    "t0",
                    {
                        "type": "assistant_message",
                        "text": "已完成滑动窗口实现与并发测试用例，正在请求执行 cargo test 验证边界条件。",
                    },
                ),
            ],
            "ag-sql": [
                self._entry(
                    "claude",
                    1,
                    "t0",
                    {
                        "type": "user_message",
                        "text": "分析账单导出接口的慢查询日志，给出索引优化方案。",
                    },
                ),
                self._entry(
                    "claude",
                    2,
                    "t0",
                    {
                        "type": "assistant_message",
                        "text": "已定位瓶颈：invoices 表按 (tenant_id, created_at) 排序扫描了 140 万行。建议补充复合索引 idx_invoices_tenant_created，预计 P99 从 1.8s 降到 24ms。",
                    },
                ),
            ],
            "ag-chart": [
                self._entry(
                    "codex",
                    1,
                    "t0",
                    {
                        "type": "user_message",
                        "text": "把用量趋势图迁移到新组件并支持暗色主题自适应。",
                    },
                ),
                self._entry(
                    "codex",
                    2,
                    "t0",
                    {
                        "type": "tool_call",
                        "callId": "call-read-chart",
                        "name": "read",
                        "status": "completed",
                        "detail": {
                            "type": "read",
                            "filePath": "src/components/UsageChart.tsx",
                        },
                    },
                ),
                self._entry(
                    "codex",
                    3,
                    "t0",
                    {
                        "type": "assistant_message",
                        "text": "正在替换图表主题 token 并运行视觉回归检查…",
                    },
                ),
            ],
            "ag-docs": [
                self._entry(
                    "claude",
                    1,
                    "t0",
                    {
                        "type": "user_message",
                        "text": "根据最新 OpenAPI schema 补全 Webhook 签名校验章节。",
                    },
                ),
                self._entry(
                    "claude",
                    2,
                    "t0",
                    {
                        "type": "assistant_message",
                        "text": "已更新 docs/webhooks/signature.md，包含 HMAC-SHA256 校验步骤与 Go/Rust 示例代码，可随时 review。",
                    },
                ),
            ],
        }
        self.seq_counter: dict[str, int] = {k: len(v) for k, v in self.timelines.items()}
        self.queued_messages: dict[str, list[str]] = {}
        self.new_agent_idx = 0
        self.thread = threading.Thread(target=self._serve, daemon=True)

    @staticmethod
    def _entry(provider: str, seq: int, turn_id: str, item: dict[str, Any]) -> dict[str, Any]:
        return {
            "provider": provider,
            "timestamp": now_iso(),
            "turnId": turn_id,
            "seqStart": seq,
            "seqEnd": seq,
            "item": item,
        }

    def start(self) -> None:
        self.thread.start()

    def stop(self) -> None:
        self.stop_event.set()
        try:
            self.server_sock.close()
        except OSError:
            pass

    def _serve(self) -> None:
        while not self.stop_event.is_set():
            try:
                client_sock, _ = self.server_sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            threading.Thread(target=self._handle_client, args=(client_sock,), daemon=True).start()

    def _handle_client(self, sock: socket.socket) -> None:
        if not ws_handshake(sock):
            sock.close()
            return
        conn = WebSocketConn(sock)
        with self.lock:
            self.conn = conn
        try:
            while not self.stop_event.is_set():
                text = conn.recv_text()
                if text is None:
                    break
                msg = json.loads(text)
                self._dispatch(conn, msg)
        finally:
            conn.closed = True
            sock.close()

    def _push_event(self, method: str, params: dict[str, Any]) -> None:
        with self.lock:
            conn = self.conn
        if conn and not conn.closed:
            conn.send_json({"type": "event", "method": method, "params": params})

    def _append_and_push(self, agent_id: str, turn_id: str, item: dict[str, Any]) -> int:
        with self.lock:
            seq = self.seq_counter.get(agent_id, 0) + 1
            self.seq_counter[agent_id] = seq
            provider = self.agents[agent_id]["provider"]
            entry = self._entry(provider, seq, turn_id, item)
            self.timelines.setdefault(agent_id, []).append(entry)
        self._push_event(
            "agent_stream",
            {
                "agentId": agent_id,
                "epoch": "e1",
                "seq": seq,
                "timestamp": now_iso(),
                "event": {
                    "type": "timeline",
                    "provider": provider,
                    "turnId": turn_id,
                    "item": item,
                },
            },
        )
        return seq

    def _push_agent_update(self, agent_id: str) -> None:
        with self.lock:
            agent = dict(self.agents[agent_id])
        self._push_event("agent.update", {"kind": "upsert", "agent": agent})

    def _push_workspace_update(self, ws_id: str) -> None:
        with self.lock:
            ws = dict(self.workspaces[ws_id])
        self._push_event("workspace.update", {"kind": "upsert", "workspace": ws})

    def _dispatch(self, conn: WebSocketConn, msg: dict[str, Any]) -> None:
        mtype = msg.get("type")
        if mtype == "hello":
            conn.send_json(
                {
                    "type": "server_info",
                    "connection_id": "demo-conn-1",
                    "info": {"version": "0.9.0-demo", "host": "demo-host"},
                    "negotiated_capabilities": msg.get("capabilities", []),
                }
            )
            return

        if mtype != "request":
            return

        req_id = msg.get("request_id", "")
        method = msg.get("method", "")
        params = msg.get("params") or {}

        def reply(result: dict[str, Any]) -> None:
            conn.send_json({"type": "response", "request_id": req_id, "result": result})

        if method == "workspace.list.request":
            with self.lock:
                entries = list(self.workspaces.values())
            reply({"entries": entries, "subscriptionId": "sub-ws"})
            return

        if method == "agent.list.request":
            with self.lock:
                entries = [{"agent": a} for a in self.agents.values()]
            reply({"entries": entries, "subscriptionId": "sub-ag", "pageInfo": {"hasMore": False}})
            self.client_ready.set()
            return

        if method == "agent.timeline.get.request":
            agent_id = params.get("agentId", "")
            with self.lock:
                agent = self.agents.get(agent_id)
                entries = list(self.timelines.get(agent_id, []))
            reply(
                {
                    "agentId": agent_id,
                    "agent": agent,
                    "epoch": "e1",
                    "reset": False,
                    "hasOlder": False,
                    "hasNewer": False,
                    "entries": entries,
                }
            )
            return

        if method in ("agent.timeline.set_subscription.request", "subscription.release.request"):
            reply({"ok": True})
            return

        if method == "provider.available.list.request":
            reply({"providers": self.providers})
            return

        if method == "provider.models.list.request":
            provider = params.get("provider", "codex")
            reply({"provider": provider, "models": self.models_by_provider.get(provider, [])})
            return

        if method == "agent.permission.resolve.request":
            agent_id = params.get("agentId", "")
            request_id = params.get("requestId", "")
            with self.lock:
                agent = self.agents.get(agent_id)
                if agent:
                    agent["pendingPermissions"] = [
                        p for p in agent.get("pendingPermissions", []) if p.get("id") != request_id
                    ]
                    agent["requiresAttention"] = False
                    agent["attentionReason"] = None
                    if agent.get("workspaceId") == "ws-billing":
                        self.workspaces["ws-billing"]["status"] = "running"
                        self.workspaces["ws-billing"]["labels"] = []
            reply({"accepted": True, "agentId": agent_id, "requestId": request_id})
            self._push_workspace_update("ws-billing")
            self._push_agent_update(agent_id)
            threading.Thread(target=self._run_after_permission, args=(agent_id,), daemon=True).start()
            return

        if method == "agent.message.send.request":
            agent_id = params.get("agentId", "")
            text = params.get("text", "")
            behavior = params.get("activeTurnBehavior")
            reply({"accepted": True})
            if behavior == "queue":
                with self.lock:
                    self.queued_messages.setdefault(agent_id, []).append(text)
                self._append_and_push(
                    agent_id,
                    "t-queue",
                    {
                        "type": "notification",
                        "level": "info",
                        "message": f"已排队到下一轮：{text}",
                    },
                )
            else:
                threading.Thread(
                    target=self._run_benchmark_turn, args=(agent_id, text), daemon=True
                ).start()
            return

        if method == "agent.model.set.request":
            agent_id = params.get("agentId", "")
            model_id = params.get("modelId", "")
            with self.lock:
                agent = self.agents.get(agent_id)
                if agent:
                    agent["model"] = model_id
                    snap = dict(agent)
                else:
                    snap = None
            reply({"agent": snap})
            if snap:
                self._push_agent_update(agent_id)
            return

        if method == "agent.thinking.set.request":
            agent_id = params.get("agentId", "")
            thinking_id = params.get("thinkingOptionId", "")
            with self.lock:
                agent = self.agents.get(agent_id)
                if agent:
                    agent["effectiveThinkingOptionId"] = thinking_id
                    agent["thinkingOptionId"] = thinking_id
                    snap = dict(agent)
                else:
                    snap = None
            reply({"agent": snap})
            if snap:
                self._push_agent_update(agent_id)
            return

        if method == "agent.mode.set.request":
            agent_id = params.get("agentId", "")
            mode_id = params.get("modeId", "")
            with self.lock:
                agent = self.agents.get(agent_id)
                if agent:
                    agent["currentModeId"] = mode_id
                    snap = dict(agent)
                else:
                    snap = None
            reply({"agent": snap})
            if snap:
                self._push_agent_update(agent_id)
            return

        if method == "agent.create.request":
            config = params.get("config") or {}
            provider = config.get("provider", "codex")
            model = config.get("model", "gpt-5.4")
            ws_id = params.get("workspaceId", "ws-billing")
            prompt = params.get("initialPrompt", "")
            with self.lock:
                self.new_agent_idx += 1
                agent_id = f"ag-new-{self.new_agent_idx}"
                agent = {
                    "id": agent_id,
                    "provider": provider,
                    "cwd": self.workspaces.get(ws_id, {}).get("workspaceDirectory", "/workspace/billing-api"),
                    "workspaceId": ws_id,
                    "model": model,
                    "effectiveThinkingOptionId": "medium",
                    "thinkingOptionId": "medium",
                    "currentModeId": "code",
                    "availableModes": self.default_modes,
                    "status": "running",
                    "title": "新任务",
                    "requiresAttention": False,
                    "pendingPermissions": [],
                    "updatedAt": now_iso(),
                }
                self.agents[agent_id] = agent
                self.timelines[agent_id] = []
                self.seq_counter[agent_id] = 0
            reply({"agentId": agent_id, "agent": agent})
            self._push_agent_update(agent_id)
            threading.Thread(
                target=self._run_new_agent_turn, args=(agent_id, prompt), daemon=True
            ).start()
            return

        if method == "agent.update.request":
            agent_id = params.get("agentId", "")
            title = params.get("name") or params.get("title")
            with self.lock:
                agent = self.agents.get(agent_id)
                if agent and title:
                    agent["title"] = title
            reply({"accepted": True})
            if agent_id in self.agents:
                self._push_agent_update(agent_id)
            return

        reply({"ok": True})

    # -- Scripted async flows ------------------------------------------------

    def _run_after_permission(self, agent_id: str) -> None:
        time.sleep(0.5)
        self._append_and_push(
            agent_id,
            "t0",
            {
                "type": "tool_call",
                "callId": "call-cargo-test",
                "name": "shell",
                "status": "completed",
                "detail": {
                    "type": "shell",
                    "command": "cargo test -p billing-api rate_limit",
                    "cwd": "/workspace/billing-api",
                    "output": (
                        "running 6 tests\n"
                        "test rate_limit::sliding_window_basic ... ok\n"
                        "test rate_limit::burst_recovery ... ok\n"
                        "test rate_limit::concurrent_tenants ... ok\n"
                        "test result: ok. 6 passed; 0 failed"
                    ),
                    "exitCode": 0,
                },
            },
        )
        time.sleep(0.5)
        for chunk in [
            "6 项限流单测全部通过，",
            "无数据竞争与窗口漂移。",
            "如需压测对比我可以继续补充 benchmark。",
        ]:
            self._append_and_push(
                agent_id,
                "t0",
                {"type": "assistant_message", "text": chunk},
            )
            time.sleep(0.35)
        with self.lock:
            self.agents[agent_id]["status"] = "idle"
            self.workspaces["ws-billing"]["status"] = "attention"
        self._push_event(
            "agent_stream",
            {"agentId": agent_id, "event": {"type": "turn_completed"}},
        )
        self._push_workspace_update("ws-billing")
        self._push_agent_update(agent_id)

    def _run_benchmark_turn(self, agent_id: str, text: str) -> None:
        with self.lock:
            self.agents[agent_id]["status"] = "running"
            self.workspaces["ws-billing"]["status"] = "running"
        self._push_workspace_update("ws-billing")
        self._push_agent_update(agent_id)
        self._push_event(
            "agent_stream",
            {"agentId": agent_id, "event": {"type": "turn_started"}},
        )
        self._append_and_push(agent_id, "t1", {"type": "user_message", "text": text})
        time.sleep(0.45)

        for chunk in [
            "正在为滑动窗口与令牌桶编写 Criterion 基准测试，",
            "并模拟 32 并发租户请求分布…",
        ]:
            self._append_and_push(agent_id, "t1", {"type": "reasoning", "text": chunk})
            time.sleep(0.45)

        self._append_and_push(
            agent_id,
            "t1",
            {
                "type": "tool_call",
                "callId": "call-cargo-bench",
                "name": "shell",
                "status": "completed",
                "detail": {
                    "type": "shell",
                    "command": "cargo bench -p billing-api --bench rate_limit",
                    "cwd": "/workspace/billing-api",
                    "output": (
                        "token_bucket/32_threads   time: [1.42 µs 1.45 µs 1.49 µs]\n"
                        "sliding_window/32_threads time: [1.18 µs 1.21 µs 1.24 µs]\n"
                        "change: -16.5% (p < 0.01) — Performance improved!"
                    ),
                    "exitCode": 0,
                },
            },
        )
        time.sleep(0.5)

        for chunk in [
            "基准对比已完成：32 并发下滑动窗口 P50 为 1.21 µs，",
            "较令牌桶下降 16.5%。",
            "正在生成完整火焰图报告并检查剩余边界用例…",
        ]:
            self._append_and_push(agent_id, "t1", {"type": "assistant_message", "text": chunk})
            time.sleep(0.4)

        # Stay running long enough so chapter 4 can demonstrate Ctrl+Enter queueing
        time.sleep(8.5)

        with self.lock:
            queued = self.queued_messages.pop(agent_id, [])

        self._push_event(
            "agent_stream",
            {"agentId": agent_id, "event": {"type": "turn_completed"}},
        )

        if queued:
            qtext = queued[0]
            time.sleep(0.3)
            self._push_event(
                "agent_stream",
                {"agentId": agent_id, "event": {"type": "turn_started"}},
            )
            self._append_and_push(agent_id, "t2", {"type": "user_message", "text": qtext})
            time.sleep(0.5)
            self._append_and_push(
                agent_id,
                "t2",
                {
                    "type": "assistant_message",
                    "text": "已从环境变量 BILLING_RATE_LIMIT_RPS / BURST 读取限流阈值并更新默认配置。",
                },
            )
            self._push_event(
                "agent_stream",
                {"agentId": agent_id, "event": {"type": "turn_completed"}},
            )

        with self.lock:
            self.agents[agent_id]["status"] = "idle"
            self.workspaces["ws-billing"]["status"] = "attention"
        self._push_workspace_update("ws-billing")
        self._push_agent_update(agent_id)

    def _run_new_agent_turn(self, agent_id: str, prompt: str) -> None:
        time.sleep(0.35)
        self._push_event(
            "agent_stream",
            {"agentId": agent_id, "event": {"type": "turn_started"}},
        )
        if prompt:
            self._append_and_push(agent_id, "t0", {"type": "user_message", "text": prompt})
        time.sleep(0.55)
        self._append_and_push(
            agent_id,
            "t0",
            {
                "type": "tool_call",
                "callId": "call-search-err",
                "name": "search",
                "status": "completed",
                "detail": {
                    "type": "search",
                    "query": "BillingErrorCode",
                    "path": "src/errors.rs",
                },
            },
        )
        time.sleep(0.45)
        self._append_and_push(
            agent_id,
            "t0",
            {
                "type": "assistant_message",
                "text": "已比对 OpenAPI 3.1 文档：发现 1 处差异（RATE_LIMITED 缺少 retry_after 字段说明），已准备修复补丁。",
            },
        )
        with self.lock:
            self.agents[agent_id]["status"] = "idle"
        self._push_event(
            "agent_stream",
            {"agentId": agent_id, "event": {"type": "turn_completed"}},
        )
        self._push_agent_update(agent_id)


# ---------------------------------------------------------------------------
# PTY driver & asciicast v2 recorder
# ---------------------------------------------------------------------------


class CastRecorder:
    def __init__(self, cols: int, rows: int) -> None:
        self.cols = cols
        self.rows = rows
        self.start_ts = time.monotonic()
        self.events: list[list[Any]] = []
        self.lock = threading.Lock()
        self.chapters: list[dict[str, Any]] = []
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")

    def elapsed(self) -> float:
        return round(time.monotonic() - self.start_ts, 3)

    def record_output(self, data: bytes) -> None:
        text = self.decoder.decode(data, final=False)
        if not text:
            return
        with self.lock:
            self.events.append([self.elapsed(), "o", text])

    def mark_chapter(self, cid: str, title: str, desc: str, keys: list[str]) -> None:
        self.chapters.append(
            {
                "id": cid,
                "time": self.elapsed(),
                "title": title,
                "desc": desc,
                "keys": keys,
            }
        )

    def save(self, cast_path: Path, chapters_path: Path) -> None:
        cast_path.parent.mkdir(parents=True, exist_ok=True)
        header = {
            "version": 2,
            "width": self.cols,
            "height": self.rows,
            "timestamp": int(time.time()),
            "title": "ait-tui 终端客户端功能演示",
            "env": {"TERM": "xterm-256color", "SHELL": "/bin/bash"},
        }
        with cast_path.open("w", encoding="utf-8") as f:
            f.write(json.dumps(header, ensure_ascii=False) + "\n")
            for ev in self.events:
                f.write(json.dumps(ev, ensure_ascii=False) + "\n")
        chapters_path.write_text(
            json.dumps(
                {
                    "duration": self.elapsed(),
                    "cols": self.cols,
                    "rows": self.rows,
                    "chapters": self.chapters,
                },
                ensure_ascii=False,
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )


def set_pty_size(fd: int, cols: int, rows: int) -> None:
    winsize = struct.pack("HHHH", rows, cols, 0, 0)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, winsize)


def send_keys(master_fd: int, data: str | bytes) -> None:
    raw = data.encode("utf-8") if isinstance(data, str) else data
    os.write(master_fd, raw)


def type_text(master_fd: int, text: str, delay: float = 0.085) -> None:
    for ch in text:
        send_keys(master_fd, ch)
        time.sleep(delay)


def find_binary() -> Path:
    for candidate in (ROOT / "target" / "release" / "ait-tui", ROOT / "target" / "debug" / "ait-tui"):
        if candidate.exists():
            return candidate
    raise SystemExit("ait-tui binary not found; run `cargo build` first.")


def main() -> None:
    binary = find_binary()
    mock = MockAitd()
    mock.start()

    master_fd, slave_fd = pty.openpty()
    set_pty_size(master_fd, COLS, ROWS)
    set_pty_size(slave_fd, COLS, ROWS)

    env = os.environ.copy()
    env["TERM"] = "xterm-256color"
    env["COLORTERM"] = "truecolor"
    env["LC_ALL"] = "C.UTF-8"
    env["LANG"] = "C.UTF-8"

    if LOG_PATH.exists():
        LOG_PATH.unlink()

    cmd = [
        str(binary),
        "--url",
        f"ws://127.0.0.1:{mock.port}/v1/ws",
        "--token",
        "demo-token",
        "--log-file",
        str(LOG_PATH),
    ]
    proc = subprocess.Popen(
        cmd,
        stdin=slave_fd,
        stdout=slave_fd,
        stderr=slave_fd,
        env=env,
        preexec_fn=os.setsid,
        close_fds=True,
    )
    os.close(slave_fd)

    recorder = CastRecorder(COLS, ROWS)
    stop_reader = threading.Event()

    def reader_loop() -> None:
        while not stop_reader.is_set():
            try:
                r, _, _ = select.select([master_fd], [], [], 0.05)
            except OSError:
                break
            if r:
                try:
                    chunk = os.read(master_fd, 65536)
                except OSError:
                    break
                if not chunk:
                    break
                recorder.record_output(chunk)

    reader = threading.Thread(target=reader_loop, daemon=True)
    reader.start()

    try:
        # Wait for initial handshake & agent list
        mock.client_ready.wait(timeout=8.0)
        time.sleep(1.0)

        # ---- Chapter 1: 全局总览与多任务导航 ----
        recorder.mark_chapter(
            "overview",
            "1. 全局总览与多任务导航",
            "按 Status / Project 分组浏览多个 Workspace，快速切换 Agent Tab 并一眼识别待审批与运行状态。",
            ["s 切换分组", "j / k 移动侧栏", "l / h 切换 Tab"],
        )
        time.sleep(1.8)
        send_keys(master_fd, "s")  # Status -> Project
        time.sleep(2.2)
        send_keys(master_fd, "s")  # Project -> Status
        time.sleep(1.4)
        send_keys(master_fd, "l")  # Switch to 2nd Agent tab in billing-api
        time.sleep(1.8)
        send_keys(master_fd, "j")  # Move sidebar to web-console
        time.sleep(2.0)

        # ---- Chapter 2: 权限审批闭环 ----
        recorder.mark_chapter(
            "permission",
            "2. 权限审批闭环",
            "在任意 Workspace 按 p 一键跳到待审批 Agent，核对命令后按 y 放行，实时看到测试结果回流。",
            ["p 跳到待审批", "y 允许执行"],
        )
        send_keys(master_fd, "p")  # Jump straight to pending permission in billing-api
        time.sleep(2.8)
        send_keys(master_fd, "y")  # Allow cargo test
        time.sleep(3.8)  # Wait for tool_call + streaming reply + turn_completed

        # ---- Chapter 3: 发任务与实时流式对话 ----
        recorder.mark_chapter(
            "streaming",
            "3. 发任务与实时流式对话",
            "按 i 进入 Composer 输入中文任务，实时呈现盲文工作动画、Thinking 摘要，并按 Enter 展开工具调用详情。",
            ["i 输入", "Enter 发送", "Tab 切焦点", "Enter 展开工具"],
        )
        send_keys(master_fd, "i")
        time.sleep(0.5)
        type_text(master_fd, "加上滑动窗口基准测试并输出对比结果", delay=0.09)
        time.sleep(0.6)
        send_keys(master_fd, "\r")  # Send
        time.sleep(3.5)  # Watch spinner + reasoning + tool_call + streaming reply
        send_keys(master_fd, "\x1b")  # Esc -> Normal
        time.sleep(0.4)
        send_keys(master_fd, "\t")  # Focus Timeline
        time.sleep(0.4)
        send_keys(master_fd, "\r")  # Expand latest tool_call (cargo bench)
        time.sleep(2.6)
        send_keys(master_fd, "\r")  # Collapse back
        time.sleep(0.9)

        # ---- Chapter 4: 运行中排队与热切模型 ----
        recorder.mark_chapter(
            "queue-model",
            "4. 运行中排队与热切模型",
            "Agent 运行中按 Ctrl+Enter 排队下一轮消息而不打断当前工作；按 m / t 实时过滤切换模型与 Thinking 档位。",
            ["Ctrl+Enter 运行中排队", "m 切换模型", "t 切换 Thinking"],
        )
        send_keys(master_fd, "i")
        time.sleep(0.4)
        type_text(master_fd, "顺便把限流阈值抽成环境变量", delay=0.09)
        time.sleep(0.6)
        send_keys(master_fd, "\x1b[13;5u")  # Ctrl+Enter -> queue
        time.sleep(1.5)
        send_keys(master_fd, "\x1b")  # Esc -> Normal
        time.sleep(0.5)
        send_keys(master_fd, "m")  # Open Model picker
        time.sleep(0.8)
        type_text(master_fd, "5.4", delay=0.14)  # Filter to GPT-5.4
        time.sleep(1.1)
        send_keys(master_fd, "\r")  # Confirm model
        time.sleep(1.2)
        send_keys(master_fd, "t")  # Open Thinking picker
        time.sleep(0.8)
        send_keys(master_fd, "\x1b[B")  # Down arrow -> High
        time.sleep(0.9)
        send_keys(master_fd, "\r")  # Confirm thinking
        time.sleep(1.6)

        # ---- Chapter 5: 新建 Agent 与 Tab 管理 ----
        recorder.mark_chapter(
            "tabs",
            "5. 新建 Agent 与 Tab 管理",
            "按 n 秒开并行 Agent，按 R 重命名 Tab，按 Ctrl+B 折叠侧边栏进入全宽专注阅读模式。",
            ["n 新建 Agent", "Ctrl+S 提交", "R 重命名 Tab", "Ctrl+B 折叠侧栏"],
        )
        send_keys(master_fd, "n")  # Open NewAgent modal (focused on Prompt)
        time.sleep(0.9)
        type_text(master_fd, "检查错误码是否与 OpenAPI 一致", delay=0.085)
        time.sleep(0.8)
        send_keys(master_fd, "\x13")  # Ctrl+S submit
        time.sleep(2.4)
        send_keys(master_fd, "R")  # Rename Tab modal
        time.sleep(0.7)
        send_keys(master_fd, "\x15")  # Ctrl+U clear default title
        time.sleep(0.3)
        type_text(master_fd, "核对错误码", delay=0.1)
        time.sleep(0.6)
        send_keys(master_fd, "\r")  # Confirm rename
        time.sleep(1.3)
        send_keys(master_fd, "\x02")  # Ctrl+B hide sidebar
        time.sleep(2.4)
        send_keys(master_fd, "\x02")  # Ctrl+B restore sidebar
        time.sleep(1.0)

        # ---- Chapter 6: 帮助图例与收尾 ----
        recorder.mark_chapter(
            "help",
            "6. 帮助图例与收尾",
            "随时按 ? 查看按界面区域分组的完整快捷键表与状态颜色图例，零门槛上手。",
            ["? 打开帮助面板", "Esc 关闭"],
        )
        send_keys(master_fd, "?")
        time.sleep(4.5)
        send_keys(master_fd, "\x1b")  # Close help
        time.sleep(1.5)

        # Quit cleanly
        send_keys(master_fd, "\x11")  # Ctrl+Q
        proc.wait(timeout=5.0)
    finally:
        stop_reader.set()
        if proc.poll() is None:
            try:
                os.killpg(os.getpgid(proc.pid), signal.SIGTERM)
            except OSError:
                pass
        reader.join(timeout=2.0)
        try:
            os.close(master_fd)
        except OSError:
            pass
        mock.stop()

    recorder.save(CAST_PATH, CHAPTERS_PATH)
    if TEMPLATE_PATH.exists():
        shutil.copy2(TEMPLATE_PATH, SITE_DIR / "index.html")
    (SITE_DIR / ".nojekyll").touch()
    vendor_dir = SITE_DIR / "vendor"
    vendor_dir.mkdir(parents=True, exist_ok=True)
    for fname, url in VENDOR_FILES.items():
        dest = vendor_dir / fname
        if not dest.exists():
            print(f"Downloading {fname}...")
            urllib.request.urlretrieve(url, dest)
    print(f"Saved {CAST_PATH} ({CAST_PATH.stat().st_size} bytes), duration={recorder.elapsed():.1f}s")
    print(f"Saved {CHAPTERS_PATH} ({len(recorder.chapters)} chapters)")
    print(f"Preview: python3 -m http.server 8765 -d {SITE_DIR.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
