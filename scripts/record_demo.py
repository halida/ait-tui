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
  python3 scripts/record_demo.py --screenshot-only [--screenshot-time 28.5]
  python3 scripts/record_demo.py --no-screenshot
  scripts/publish_gh_pages.sh [--push]
"""

from __future__ import annotations

import argparse
import base64
import codecs
import fcntl
import hashlib
import http.server
import json
import math
import os
import pty
import re
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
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
SCREENSHOT_PATH = ROOT / "doc" / "screenshot.png"
LOG_PATH = ROOT / "target" / "demo-record.log"

SCREENSHOT_MAX_WIDTH = 2000
SCREENSHOT_SCALE_FACTOR = 2
ANSI_ESCAPE_RE = re.compile(r"\x1b\[[0-9;?]*[a-zA-Z]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)")

SCREENSHOT_HTML = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <link rel="stylesheet" href="./vendor/xterm.css" />
  <style>
    * { box-sizing: border-box; margin: 0; padding: 0; }
    html, body {
      background: #0d1220;
      overflow: hidden;
    }
    .canvas {
      display: inline-block;
      padding: 32px;
      background:
        radial-gradient(920px 440px at 16% 0%, rgba(122, 162, 247, 0.16), transparent 65%),
        radial-gradient(820px 400px at 86% 100%, rgba(187, 154, 247, 0.13), transparent 65%),
        linear-gradient(145deg, #0d1220 0%, #111726 52%, #0c101b 100%);
    }
    .window {
      border-radius: 12px;
      overflow: hidden;
      background: #1a1b26;
      border: 1px solid rgba(148, 163, 184, 0.22);
      box-shadow:
        0 24px 54px rgba(0, 0, 0, 0.62),
        0 4px 14px rgba(0, 0, 0, 0.45),
        inset 0 1px 0 rgba(255, 255, 255, 0.06);
    }
    .titlebar {
      height: 36px;
      background: #161822;
      border-bottom: 1px solid rgba(148, 163, 184, 0.12);
      display: flex;
      align-items: center;
      justify-content: center;
      position: relative;
      padding: 0 14px;
    }
    .dots {
      position: absolute;
      left: 14px;
      display: flex;
      gap: 8px;
      align-items: center;
    }
    .dot { width: 12px; height: 12px; border-radius: 50%; }
    .dot.r { background: #ff5f57; }
    .dot.y { background: #febc2e; }
    .dot.g { background: #28c840; }
    .title {
      font-family: "JetBrainsMono Nerd Font", "JetBrains Mono", "Noto Sans Mono CJK SC", "Sarasa Mono SC", monospace;
      font-size: 12.5px;
      color: #8b95b5;
      letter-spacing: 0.01em;
    }
    .stage {
      padding: 12px 16px;
      background: #1a1b26;
    }
    .xterm-viewport {
      overflow: hidden !important;
      background: #1a1b26 !important;
    }
    #capture-size {
      display: none;
    }
  </style>
</head>
<body>
  <div class="canvas" id="capture">
    <div class="window">
      <div class="titlebar">
        <div class="dots" aria-hidden="true">
          <span class="dot r"></span>
          <span class="dot y"></span>
          <span class="dot g"></span>
        </div>
        <div class="title">ait-tui — Terminal Client for Ait</div>
      </div>
      <div class="stage">
        <div id="terminal"></div>
      </div>
    </div>
  </div>
  <div id="capture-size"></div>
  <script src="./vendor/xterm.js"></script>
  <script src="./vendor/addon-canvas.js"></script>
  <script src="./vendor/addon-unicode11.js"></script>
  <script>
    (async () => {
      const params = new URLSearchParams(window.location.search);
      const targetT = Number(params.get("t") || "0");
      const castText = await fetch("./demo.cast").then((r) => r.text());
      const lines = castText.trim().split("\\n");
      const header = JSON.parse(lines[0]);
      const cols = header.width || 140;
      const rows = header.height || 38;
      const term = new Terminal({
        cols,
        rows,
        allowProposedApi: true,
        disableStdin: true,
        cursorBlink: false,
        cursorStyle: "bar",
        cursorInactiveStyle: "none",
        scrollback: 0,
        customGlyphs: true,
        fontFamily: '"JetBrainsMono Nerd Font", "JetBrains Mono", "Noto Sans Mono CJK SC", "Sarasa Mono SC", monospace',
        fontSize: 14,
        fontWeight: "400",
        fontWeightBold: "600",
        lineHeight: 1.0,
        theme: {
          background: "#1a1b26",
          foreground: "#c0caf5",
          cursor: "#1a1b26",
          selectionBackground: "rgba(122, 162, 247, 0.30)",
          black: "#15161e",
          red: "#f7768e",
          green: "#9ece6a",
          yellow: "#e0af68",
          blue: "#7aa2f7",
          magenta: "#bb9af7",
          cyan: "#56b6c2",
          white: "#c0caf5",
          brightBlack: "#565f89",
          brightRed: "#ff7a93",
          brightGreen: "#b9f27c",
          brightYellow: "#ff9e64",
          brightBlue: "#7da6ff",
          brightMagenta: "#c0a3e8",
          brightCyan: "#7dcfff",
          brightWhite: "#e0e7ff",
        },
      });
      if (window.Unicode11Addon && window.Unicode11Addon.Unicode11Addon) {
        const u11 = new window.Unicode11Addon.Unicode11Addon();
        term.loadAddon(u11);
        term.unicode.activeVersion = "11";
      }
      term.open(document.getElementById("terminal"));
      if (window.CanvasAddon && window.CanvasAddon.CanvasAddon) {
        term.loadAddon(new window.CanvasAddon.CanvasAddon());
      }
      let batch = "";
      for (let i = 1; i < lines.length; i++) {
        if (!lines[i]) continue;
        const ev = JSON.parse(lines[i]);
        if (ev[1] === "o" && ev[0] <= targetT) batch += ev[2];
      }
      await document.fonts.ready;
      await new Promise((r) => term.write(batch, r));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      const rect = document.getElementById("capture").getBoundingClientRect();
      document.getElementById("capture-size").textContent =
        Math.ceil(rect.width) + "x" + Math.ceil(rect.height);
    })();
  </script>
</body>
</html>
"""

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
                        "title": "Run cargo test",
                        "description": "运行 billing-api 限流测试套件",
                        "detail": {
                            "type": "shell",
                            "command": "cargo test -p billing-api rate_limit",
                            "cwd": "/workspace/billing-api",
                        },
                        "actions": [
                            {
                                "id": "allow",
                                "label": "允许执行",
                                "behavior": "allow",
                                "variant": "primary",
                                "intent": "allow",
                            },
                            {
                                "id": "deny",
                                "label": "拒绝",
                                "behavior": "deny",
                                "variant": "danger",
                                "intent": "deny",
                            },
                        ],
                        "ownerAgentId": "ag-rate",
                    }
                ],
                "updatedAt": "2026-12-19T11:12:00Z",
                "lastUsage": {
                    "inputTokens": 48000,
                    "cachedInputTokens": 30000,
                    "outputTokens": 4200,
                    "totalCostUsd": 0.18,
                    "contextWindowMaxTokens": 200000,
                    "contextWindowUsedTokens": 84000,
                },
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
                "runtimeInfo": {
                    "extra": {
                        "promptSuggestion": "生成索引变更 SQL 与回滚脚本"
                    }
                },
                "lastUsage": {
                    "inputTokens": 26000,
                    "cachedInputTokens": 14000,
                    "outputTokens": 1800,
                    "totalCostUsd": 0.08,
                    "contextWindowMaxTokens": 200000,
                    "contextWindowUsedTokens": 61000,
                },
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
                "lastUsage": {
                    "inputTokens": 21000,
                    "cachedInputTokens": 9000,
                    "outputTokens": 1400,
                    "totalCostUsd": 0.05,
                    "contextWindowMaxTokens": 200000,
                    "contextWindowUsedTokens": 48000,
                },
            },
            # Subagents stay hidden from tabs by default (parentAgentId) and
            # are opened explicitly through the Subagents picker (`c`).
            "ag-rate-docs": {
                "id": "ag-rate-docs",
                "provider": "codex",
                "cwd": "/workspace/billing-api",
                "workspaceId": "ws-billing",
                "parentAgentId": "ag-rate",
                "model": "gpt-5.3-codex",
                "effectiveThinkingOptionId": "medium",
                "thinkingOptionId": "medium",
                "currentModeId": "code",
                "availableModes": self.default_modes,
                "status": "idle",
                "title": "补写限流文档",
                "requiresAttention": False,
                "pendingPermissions": [],
                "updatedAt": "2026-12-19T11:10:00Z",
                "lastUsage": {
                    "inputTokens": 12000,
                    "cachedInputTokens": 6000,
                    "outputTokens": 900,
                    "totalCostUsd": 0.03,
                    "contextWindowMaxTokens": 200000,
                    "contextWindowUsedTokens": 22000,
                },
            },
            "ag-rate-bench": {
                "id": "ag-rate-bench",
                "provider": "claude",
                "cwd": "/workspace/billing-api",
                "workspaceId": "ws-billing",
                "parentAgentId": "ag-rate",
                "model": "claude-sonnet-4-5",
                "effectiveThinkingOptionId": "low",
                "thinkingOptionId": "low",
                "currentModeId": "code",
                "availableModes": self.default_modes,
                "status": "running",
                "title": "复核基准结果",
                "requiresAttention": False,
                "pendingPermissions": [],
                "updatedAt": "2026-12-19T11:11:30Z",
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
            "ag-rate-docs": [
                self._entry(
                    "codex",
                    1,
                    "t0",
                    {
                        "type": "user_message",
                        "text": "把滑动窗口的配置项和调参建议写进限流文档。",
                    },
                ),
                self._entry(
                    "codex",
                    2,
                    "t0",
                    {
                        "type": "assistant_message",
                        "text": "已补充 **窗口大小**、**突发容量** 与配置示例，并添加迁移注意事项。",
                    },
                ),
            ],
            "ag-rate-bench": [
                self._entry(
                    "claude",
                    1,
                    "t0",
                    {
                        "type": "user_message",
                        "text": "复核基准数据并检查是否存在异常抖动。",
                    },
                ),
                self._entry(
                    "claude",
                    2,
                    "t0",
                    {
                        "type": "assistant_message",
                        "text": "已复核 32 并发样本：`p99` 稳定，无异常抖动，建议保留当前默认参数。",
                    },
                ),
            ],
        }
        self.seq_counter: dict[str, int] = {k: len(v) for k, v in self.timelines.items()}
        self.queued_messages: dict[str, list[str]] = {}
        self.new_agent_idx = 0
        self.bot_active = True
        self.bot_turns: list[dict[str, Any]] = self._initial_bot_turns()
        self.thread = threading.Thread(target=self._serve, daemon=True)

    def _initial_bot_turns(self) -> list[dict[str, Any]]:
        created = now_iso()
        return [
            {
                "id": "bot-t0",
                "conversationId": "bot-conv-1",
                "messageId": "bot-m0",
                "sequence": 0,
                "generation": 1,
                "text": "生成本次发布摘要",
                "status": "completed",
                "delivery": "delivered",
                "createdAt": created,
            },
            {
                "id": "bot-t1",
                "conversationId": "bot-conv-1",
                "messageId": "bot-m1",
                "sequence": 1,
                "generation": 1,
                "text": "汇总昨晚 CI 与主要变更",
                "status": "completed",
                "delivery": "delivered",
                "createdAt": created,
                "messages": [
                    {
                        "id": "bot-a1",
                        "text": "已完成 **发布摘要**：\n\n- CI 全绿（`312 passed`）\n- 合并 4 个 PR，重点为限流滑动窗口与文件预览\n- 建议补充 `retry_after` 文档说明",
                        "status": "completed",
                    },
                    {
                        "id": "bot-a2",
                        "text": "详细变更已整理到 `docs/release-notes.md`，可随时 review。",
                        "status": "completed",
                    },
                ],
            },
            {
                "id": "bot-t2",
                "conversationId": "bot-conv-1",
                "messageId": "bot-m2",
                "sequence": 2,
                "generation": 1,
                "status": "completed",
                "delivery": "delivered",
                "createdAt": created,
                "silent": True,
                "wake": {
                    "notifications": [
                        {
                            "id": "bot-n2",
                            "kind": "workspace_changed",
                            "title": "工作区事件：billing-api 有新提交",
                            "summary": "docs/release-notes.md 已更新",
                        }
                    ]
                },
                "messages": [
                    {
                        "id": "bot-a3",
                        "text": "NO_REPLY",
                        "status": "completed",
                    }
                ],
            },
        ]

    def _bot_view(self) -> dict[str, Any]:
        return {
            "workspaceId": "ws-billing",
            "execution": {
                "provider": "codex",
                "model": "gpt-5.4",
                "modeId": "code",
                "thinking": "high",
            },
            "builtinChannelId": "chan-1",
            "state": {
                "kind": "active" if self.bot_active else "paused",
                "reason": "user",
            },
            "permissions": {
                "groups": [
                    "observe",
                    "create_agents",
                    "manage_agents",
                    "stop",
                    "schedules",
                ],
                "modes": {},
                "manageScope": "bot",
                "agentConfigs": [
                    {
                        "provider": "codex",
                        "model": "gpt-5.4",
                        "modeId": "code",
                        "thinkingOptionId": "high",
                    }
                ],
            },
            "wakeScope": "own",
            "createdAt": now_iso(),
        }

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
                    "info": {"version": "0.3.25", "host": "demo-host"},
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

        if method == "directory.suggestions.request":
            entries = [
                {"path": "docs/webhooks/signature.md", "kind": "file"},
                {"path": "src/middleware/rate_limit.rs", "kind": "file"},
                {"path": "tests/rate_limit.rs", "kind": "file"},
            ]
            reply({"entries": entries, "error": None})
            return

        if method == "agent.commands.list.request":
            reply(
                {
                    "commands": [
                        {
                            "name": "review",
                            "description": "Review current changes",
                            "source": "builtin",
                        },
                        {
                            "name": "compact",
                            "description": "Compact conversation context",
                            "source": "builtin",
                        },
                    ]
                }
            )
            return

        if method == "fs.explorer.request":
            cwd = params.get("cwd", "/workspace/billing-api")
            path = params.get("path", "docs/webhooks/signature.md")
            content = self._demo_file_content(path)
            reply(
                {
                    "cwd": cwd,
                    "path": path,
                    "file": {
                        "path": path,
                        "kind": "text",
                        "encoding": "utf-8",
                        "content": content,
                        "mimeType": "text/markdown"
                        if path.endswith(".md")
                        else "text/x-rust",
                        "size": len(content.encode("utf-8")),
                        "modifiedAt": now_iso(),
                        "revision": "rev-file-1",
                    },
                    "error": None,
                }
            )
            return

        if method == "fs.file.subscribe.request":
            cwd = params.get("cwd", "/workspace/billing-api")
            path = params.get("path", "docs/webhooks/signature.md")
            content = self._demo_file_content(path)
            reply(
                {
                    "subscriptionId": "sub-file-1",
                    "initial": {
                        "status": "ready",
                        "cwd": cwd,
                        "path": path,
                        "size": len(content.encode("utf-8")),
                        "modifiedAt": now_iso(),
                        "revision": "rev-file-1",
                    },
                }
            )
            return

        if method == "fs.file.unsubscribe.request":
            reply({"ok": True})
            return

        if method == "agent.get.request":
            agent_id = params.get("agentId", "")
            if agent_id == "bot-session-1":
                reply(
                    {
                        "agent": {
                            "id": "bot-session-1",
                            "provider": "codex",
                            "cwd": "/workspace/billing-api",
                            "workspaceId": "ws-billing",
                            "status": "idle",
                            "title": "Bot: billing-api",
                            "pendingPermissions": [],
                            "lastUsage": {
                                "inputTokens": 31000,
                                "cachedInputTokens": 18000,
                                "outputTokens": 2600,
                                "totalCostUsd": 0.11,
                                "contextWindowMaxTokens": 200000,
                                "contextWindowUsedTokens": 76000,
                            },
                        }
                    }
                )
                return
            with self.lock:
                agent = self.agents.get(agent_id)
                if agent:
                    reply({"agent": dict(agent)})
                else:
                    reply({"error": "agent not found"})
            return

        if method == "bot.get.request":
            reply({"workspaceId": params.get("workspaceId", "ws-billing"), "bot": self._bot_view()})
            return

        if method == "bot.conversation.open.request":
            reply(
                {
                    "conversation": {
                        "id": "bot-conv-1",
                        "channelId": "chan-1",
                        "peer": "local",
                        "generation": 1,
                        "nextSequence": 3,
                        "sessionAgentId": "bot-session-1",
                    }
                }
            )
            return

        if method == "bot.conversation.list.request":
            reply(
                {
                    "conversations": [
                        {
                            "id": "bot-conv-1",
                            "channelId": "chan-1",
                            "peer": "local",
                            "generation": 1,
                            "nextSequence": 3,
                            "sessionAgentId": "bot-session-1",
                        }
                    ]
                }
            )
            return

        if method == "bot.history.get.request":
            after = params.get("afterSequence", 0)
            turns = [
                dict(turn)
                for turn in self.bot_turns
                if turn.get("sequence", 0) > after
            ]
            reply({"turns": turns})
            return

        if method == "bot.turn.get.request":
            turn_id = params.get("turnId", "")
            turn = next((t for t in self.bot_turns if t.get("id") == turn_id), None)
            reply({"turn": turn})
            return

        if method == "bot.memory.get.request":
            reply(
                {
                    "text": "记住在发布前检查 CI、变更摘要与回滚脚本；优先用中文汇报。",
                    "revision": "mem-rev-1",
                }
            )
            return

        if method == "bot.channel.list.request":
            reply(
                {
                    "channels": [
                        {
                            "id": "chan-1",
                            "config": {"kind": "builtin"},
                            "enabled": True,
                            "access": "same",
                        },
                        {
                            "id": "chan-2",
                            "config": {"kind": "webhook"},
                            "enabled": False,
                            "access": "observe",
                        },
                    ]
                }
            )
            return

        if method == "bot.ticket.list.request":
            reply(
                {
                    "tickets": [
                        {
                            "id": "ticket-1",
                            "title": "补充发布说明",
                            "status": "open",
                            "waiting": {
                                "reason": "blocked",
                                "agentId": "ag-rate-docs",
                                "since": "2026-12-24T06:40:00Z",
                                "question": "是否需要同时更新中文与英文文档？",
                            },
                            "createdAt": "2026-12-24T06:35:00Z",
                            "updatedAt": "2026-12-24T06:40:00Z",
                        }
                    ]
                }
            )
            return

        if method == "bot.pause.request":
            self.bot_active = False
            reply({"bot": self._bot_view()})
            return

        if method == "bot.resume.request":
            self.bot_active = True
            reply({"bot": self._bot_view()})
            return

        if method == "bot.update.request":
            reply({"bot": self._bot_view()})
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
                    "lastUsage": {
                        "inputTokens": 18000,
                        "cachedInputTokens": 9000,
                        "outputTokens": 1200,
                        "totalCostUsd": 0.04,
                        "contextWindowMaxTokens": 200000,
                        "contextWindowUsedTokens": 36000,
                    },
                }
                self.agents[agent_id] = agent
                self.timelines[agent_id] = []
                self.seq_counter[agent_id] = 0

            def create_flow() -> None:
                # Delay the response so the placeholder "启动中" Tab is visible.
                time.sleep(1.4)
                reply({"agentId": agent_id, "agent": agent})
                self._push_agent_update(agent_id)
                threading.Thread(
                    target=self._run_new_agent_turn, args=(agent_id, prompt), daemon=True
                ).start()

            threading.Thread(target=create_flow, daemon=True).start()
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

    @staticmethod
    def _demo_file_content(path: str) -> str:
        if path.endswith(".md"):
            return (
                "# Webhook 签名校验\n\n"
                "所有回调使用 **HMAC-SHA256** 校验请求来源与完整性。\n\n"
                "## 校验步骤\n\n"
                "1. 读取 `X-Ait-Signature` 与 `X-Ait-Timestamp`\n"
                "2. 使用共享密钥计算摘要并恒定时间比较\n"
                "3. 拒绝时间戳偏差超过 5 分钟的请求\n\n"
                "```rust\n"
                "let expected = hmac_sha256(secret, format!(\"{timestamp}.{body}\"));\n"
                "verify_constant_time(&expected, signature)?;\n"
                "```\n"
            )
        return (
            "pub struct SlidingWindow {\n"
            "    limit: u64,\n"
            "    window_secs: u64,\n"
            "}\n\n"
            "impl SlidingWindow {\n"
            "    pub fn allow(&mut self, tenant: &str, now: u64) -> bool {\n"
            "        self.prune(now);\n"
            "        let hits = self.hits_for(tenant);\n"
            "        if hits >= self.limit { return false; }\n"
            "        self.record(tenant, now);\n"
            "        true\n"
            "    }\n"
            "}\n"
        )

    # -- Scripted async flows ------------------------------------------------

    def _run_after_permission(self, agent_id: str) -> None:
        time.sleep(0.6)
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
        time.sleep(0.7)
        self._append_and_push(
            agent_id,
            "t0",
            {
                "type": "assistant_message",
                "text": (
                    "6 项限流单测全部通过。\n\n"
                    "### 变更摘要\n\n"
                    "- **滑动窗口**：`60s` 窗口内按租户限流\n"
                    "- **并发验证**：32 并发无数据竞争与窗口漂移\n"
                    "- **后续建议**：补充基准对比并更新限流文档\n\n"
                    "```rust\n"
                    "let limiter = SlidingWindow::new(60, 120);\n"
                    "```"
                ),
            },
        )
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
        time.sleep(0.55)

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
        time.sleep(0.6)

        self._append_and_push(
            agent_id,
            "t1",
            {
                "type": "assistant_message",
                "text": (
                    "### 基准结果\n\n"
                    "较令牌桶 **P50 下降 16.5%**（1.21 µs vs 1.45 µs），"
                    "32 并发下无异常抖动。\n\n"
                    "| 实现 | P50 | 变化 |\n"
                    "| --- | --- | --- |\n"
                    "| 令牌桶 | 1.45 µs | 基线 |\n"
                    "| 滑动窗口 | 1.21 µs | **-16.5%** |\n\n"
                    "后续将等待排队消息并继续处理。"
                ),
            },
        )

        # Stay running long enough for the queue/model chapters.
        time.sleep(12.5)

        with self.lock:
            queued = self.queued_messages.pop(agent_id, [])

        self._push_event(
            "agent_stream",
            {"agentId": agent_id, "event": {"type": "turn_completed"}},
        )

        if queued:
            qtext = queued[0]
            time.sleep(0.4)
            self._push_event(
                "agent_stream",
                {"agentId": agent_id, "event": {"type": "turn_started"}},
            )
            self._append_and_push(agent_id, "t2", {"type": "user_message", "text": qtext})
            time.sleep(0.6)
            self._append_and_push(
                agent_id,
                "t2",
                {
                    "type": "assistant_message",
                    "text": (
                        "已从环境变量 `BILLING_RATE_LIMIT_RPS` / `BILLING_RATE_LIMIT_BURST` "
                        "读取限流阈值并更新默认配置。\n\n"
                        "| 参数 | 默认值 | 环境变量 |\n"
                        "| --- | --- | --- |\n"
                        "| RPS | `120` | `BILLING_RATE_LIMIT_RPS` |\n"
                        "| Burst | `240` | `BILLING_RATE_LIMIT_BURST` |"
                    ),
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
        time.sleep(0.5)
        self._append_and_push(
            agent_id,
            "t0",
            {
                "type": "assistant_message",
                "text": (
                    "已比对 OpenAPI 3.1 文档：\n\n"
                    "- 发现 1 处差异：`RATE_LIMITED` 缺少 `retry_after` 字段说明\n"
                    "- 已准备修复补丁，可在文件预览 Tab 中查看 `docs/webhooks/signature.md`"
                ),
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


def find_browser() -> str:
    for candidate in ("chromium", "google-chrome-stable", "google-chrome", "chromium-browser"):
        found = shutil.which(candidate)
        if found:
            return found
    raise SystemExit("Headless browser not found (tried chromium, google-chrome-stable).")


def choose_screenshot_time(cast_path: Path, chapters_path: Path) -> float:
    """Select a rich, unobscured hero frame timestamp from demo.cast."""
    chapters: list[dict[str, Any]] = []
    duration = 0.0
    if chapters_path.exists():
        data = json.loads(chapters_path.read_text(encoding="utf-8"))
        chapters = data.get("chapters") or []
        duration = float(data.get("duration") or 0.0)

    win_start = 0.0
    win_end = duration or 40.0
    for idx, ch in enumerate(chapters):
        if ch.get("id") == "streaming":
            win_start = float(ch.get("time", 0.0))
            if idx + 1 < len(chapters):
                win_end = float(chapters[idx + 1].get("time", win_end))
            else:
                win_end = duration or (win_start + 10.0)
            break

    lines = cast_path.read_text(encoding="utf-8").strip().splitlines()
    events: list[tuple[float, str]] = []
    for line in lines[1:]:
        if not line:
            continue
        ev = json.loads(line)
        if ev[1] == "o":
            events.append((float(ev[0]), ev[2]))

    if not events:
        raise SystemExit(f"No output events found in {cast_path}")

    # Prefer the moment in the streaming chapter right after copying the completed
    # Markdown reply (Timeline focused with thick frame, rich content, no modal).
    preferred_markers = (
        ("回复内容已复制到剪贴板", 0.25),
        ("Agent ID 已复制到剪贴板", 0.25),
        ("基准结果", 3.5),
    )
    for marker, offset in preferred_markers:
        for ts, data in events:
            if win_start <= ts < win_end:
                plain = ANSI_ESCAPE_RE.sub("", data)
                if marker in plain:
                    return round(min(ts + offset, max(win_start, win_end - 0.5)), 3)

    return round(max(win_start, win_end - 1.5), 3)


def generate_screenshot(
    cast_path: Path = CAST_PATH,
    chapters_path: Path = CHAPTERS_PATH,
    output_path: Path = SCREENSHOT_PATH,
    screenshot_time: float | None = None,
) -> None:
    """Render a high-DPI framed hero screenshot from demo.cast using headless Chromium."""
    if not cast_path.exists():
        raise SystemExit(f"Cast file not found: {cast_path} (run without --screenshot-only first)")
    vendor_dir = SITE_DIR / "vendor"
    for fname in VENDOR_FILES:
        if not (vendor_dir / fname).exists():
            raise SystemExit(f"Missing vendor asset: {vendor_dir / fname}")

    browser = find_browser()
    target_time = (
        float(screenshot_time)
        if screenshot_time is not None
        else choose_screenshot_time(cast_path, chapters_path)
    )

    with tempfile.TemporaryDirectory(prefix="ait-tui-screenshot-") as tmp_dir_str:
        tmp_dir = Path(tmp_dir_str)
        (tmp_dir / "screenshot.html").write_text(SCREENSHOT_HTML, encoding="utf-8")
        (tmp_dir / "vendor").symlink_to(vendor_dir)
        (tmp_dir / "demo.cast").symlink_to(cast_path)

        class QuietHandler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *args: Any, **kwargs: Any) -> None:
                super().__init__(*args, directory=str(tmp_dir), **kwargs)

            def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
                pass

        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), QuietHandler)
        port = srv.server_address[1]
        thread = threading.Thread(target=srv.serve_forever, daemon=True)
        thread.start()

        try:
            url = f"http://127.0.0.1:{port}/screenshot.html?t={target_time:.3f}"
            common_flags = [
                browser,
                "--headless=new",
                "--disable-gpu-sandbox",
                "--no-sandbox",
                "--hide-scrollbars",
                "--disable-dev-shm-usage",
                "--virtual-time-budget=5000",
            ]

            # Step 1: measure the exact rendered bounding box of #capture so all
            # four outer margins stay pixel-symmetrical with zero clipping.
            probe = subprocess.run(
                [*common_flags, "--window-size=1800,1200", "--dump-dom", url],
                capture_output=True,
                text=True,
                check=True,
            )
            match = re.search(r'<div id="capture-size">(\d+)x(\d+)</div>', probe.stdout)
            if not match:
                raise SystemExit("Failed to measure screenshot capture dimensions from headless browser.")
            win_w, win_h = int(match.group(1)), int(match.group(2))

            # Step 2: render at 2x DPI into exact window dimensions.
            raw_png = tmp_dir / "raw.png"
            subprocess.run(
                [
                    *common_flags,
                    f"--force-device-scale-factor={SCREENSHOT_SCALE_FACTOR}",
                    f"--window-size={win_w},{win_h}",
                    f"--screenshot={raw_png}",
                    url,
                ],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=True,
            )

            output_path.parent.mkdir(parents=True, exist_ok=True)
            magick = shutil.which("magick") or shutil.which("convert")
            if magick:
                scaled_w = math.ceil(win_w * SCREENSHOT_SCALE_FACTOR)
                cmd = [magick, str(raw_png), "-strip"]
                if scaled_w > SCREENSHOT_MAX_WIDTH:
                    cmd += ["-filter", "Lanczos", "-resize", f"{SCREENSHOT_MAX_WIDTH}x"]
                cmd += [str(output_path)]
                subprocess.run(cmd, check=True)
            else:
                shutil.copy2(raw_png, output_path)
        finally:
            srv.shutdown()
            srv.server_close()

    size_bytes = output_path.stat().st_size
    print(f"Saved {output_path} ({size_bytes} bytes, t={target_time:.3f}s, css={win_w}x{win_h})")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Record ait-tui asciicast demo and render doc/screenshot.png."
    )
    group = parser.add_mutually_exclusive_group()
    group.add_argument(
        "--no-screenshot",
        action="store_true",
        help="Skip generating doc/screenshot.png after recording.",
    )
    group.add_argument(
        "--screenshot-only",
        action="store_true",
        help="Render doc/screenshot.png from existing target/demo-site/demo.cast without re-recording.",
    )
    parser.add_argument(
        "--screenshot-time",
        type=float,
        default=None,
        help="Override timestamp (in seconds) used for doc/screenshot.png.",
    )
    return parser.parse_args()


def record_demo() -> None:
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
    # Isolate preferences/runtime files so the recording is deterministic and
    # never touches the developer's real ~/.config/ait-tui settings. An empty
    # runtime dir with no DISPLAY/TMUX also makes clipboard delivery fall back
    # to a successful OSC 52 write instead of depending on local tools.
    config_dir = ROOT / "target" / "demo-config"
    runtime_dir = ROOT / "target" / "demo-runtime"
    for directory in (config_dir, runtime_dir):
        if directory.exists():
            shutil.rmtree(directory)
        directory.mkdir(parents=True, exist_ok=True)
    runtime_dir.chmod(0o700)
    env["XDG_CONFIG_HOME"] = str(config_dir)
    env["XDG_RUNTIME_DIR"] = str(runtime_dir)
    for key in ("TMUX", "DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR"):
        env.pop(key, None)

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

    def mouse_move(col: int, row: int) -> None:
        send_keys(master_fd, f"\x1b[<35;{col};{row}M")

    def mouse_click(col: int, row: int) -> None:
        send_keys(master_fd, f"\x1b[<0;{col};{row}M")
        time.sleep(0.08)
        send_keys(master_fd, f"\x1b[<0;{col};{row}m")

    try:
        # Wait for initial handshake & agent list
        mock.client_ready.wait(timeout=8.0)
        time.sleep(1.2)

        # ---- Chapter 1: overview and new visuals ----
        recorder.mark_chapter(
            "overview",
            "1. 全局总览与新版界面",
            "一次浏览多 Workspace 与 Agent Tab：粗框标记当前焦点，顶栏汇总真实进程与工作中数量，鼠标悬停可点击项显示高亮与快捷键徽标。",
            ["Tab 切焦点", "s 切换分组", "l / h 切 Tab", "悬停显示 [S] / [K]"],
        )
        time.sleep(1.2)
        send_keys(master_fd, "\t")  # Focus Sidebar: thick frame moves
        time.sleep(1.1)
        send_keys(master_fd, "\t")  # Focus Timeline again
        time.sleep(0.5)
        send_keys(master_fd, "s")  # Status -> Project grouping
        time.sleep(1.4)
        send_keys(master_fd, "s")  # Project -> Host grouping
        time.sleep(1.4)
        mouse_move(21, 3)  # hover 计划 menu -> [S]
        time.sleep(1.4)
        mouse_move(9, 3)  # hover 任务 menu -> [K]
        time.sleep(1.2)
        mouse_move(100, 10)  # move away clears hover/badge
        time.sleep(0.4)
        send_keys(master_fd, "l")  # switch to idle ag-sql (prompt suggestion + usage)
        time.sleep(1.7)
        send_keys(master_fd, "h")  # back to ag-rate with pending permission
        time.sleep(1.1)

        # ---- Chapter 2: permission detail and approval ----
        recorder.mark_chapter(
            "permission",
            "2. 权限审批与命令详情",
            "按 p 跳到待审批 Agent；按 P 展开只读命令与 cwd 详情，Esc 返回后按 y 放行，工具执行结果实时回流。",
            ["p 跳到待审批", "P 权限详情", "y 允许执行"],
        )
        send_keys(master_fd, "p")
        time.sleep(1.4)
        send_keys(master_fd, "P")
        time.sleep(2.0)
        send_keys(master_fd, "\x1b")
        time.sleep(0.5)
        send_keys(master_fd, "y")
        time.sleep(3.4)

        # ---- Chapter 3: Markdown streaming and reply copy ----
        recorder.mark_chapter(
            "streaming",
            "3. Markdown 流式对话与复制回复",
            "按 i 输入任务，实时显示工作动画与工具结果；Timeline 原生渲染 Markdown 标题、列表与代码块，Normal 下按 Y 或点击 [复制] 复制原始回复，Ctrl+Y 复制 Agent ID。",
            ["i 输入 · Enter 发送", "Enter 展开工具调用", "Y / [复制] 复制回复", "Ctrl+Y 复制 Agent ID"],
        )
        send_keys(master_fd, "i")
        time.sleep(0.3)
        type_text(master_fd, "在滑动窗口基础上补充基准对比，并记录 P50 提升", delay=0.055)
        time.sleep(0.3)
        send_keys(master_fd, "\r")
        time.sleep(2.9)
        send_keys(master_fd, "\x1b")
        time.sleep(0.4)
        send_keys(master_fd, "\t")
        time.sleep(0.3)
        send_keys(master_fd, "\r")  # expand tool call
        time.sleep(1.5)
        send_keys(master_fd, "\r")  # collapse
        time.sleep(0.5)
        send_keys(master_fd, "]")  # select final assistant reply
        time.sleep(0.5)
        send_keys(master_fd, "Y")  # copy raw reply Markdown
        time.sleep(1.0)
        send_keys(master_fd, "\x19")  # Ctrl+Y copies full Agent ID
        time.sleep(1.0)

        # ---- Chapter 4: queue and live model switching ----
        recorder.mark_chapter(
            "queue-model",
            "4. 运行中排队与热切模型",
            "Agent 运行时按 Ctrl+J 暂存下一轮消息，Q 查看排队详情；按 m / t 实时搜索并切换模型与 Thinking 档位，完成回合后自动继续处理排队消息。",
            ["Ctrl+J 暂存排队", "Q 排队详情", "m 搜索模型", "t 切换 Thinking"],
        )
        send_keys(master_fd, "i")
        time.sleep(0.25)
        type_text(master_fd, "顺便把限流阈值抽成环境变量", delay=0.06)
        time.sleep(0.3)
        send_keys(master_fd, "\x0a")  # Ctrl+J queue
        time.sleep(0.8)
        send_keys(master_fd, "\x1b")
        time.sleep(0.4)
        send_keys(master_fd, "Q")
        time.sleep(1.4)
        send_keys(master_fd, "\x1b")
        time.sleep(0.5)
        send_keys(master_fd, "m")
        time.sleep(0.8)
        type_text(master_fd, "5.4", delay=0.12)
        time.sleep(0.8)
        send_keys(master_fd, "\r")
        time.sleep(1.0)
        send_keys(master_fd, "t")
        time.sleep(0.8)
        send_keys(master_fd, "\x1b[B")
        time.sleep(0.5)
        send_keys(master_fd, "\r")
        time.sleep(2.2)

        # ---- Chapter 5: subagents picker j/k and view-only close ----
        recorder.mark_chapter(
            "subagents",
            "5. Subagents 列表与视图",
            "子 Agent 默认不自动占用 Tab：按 c 打开 Subagents 列表，用 j/k 选择并回车显式打开；↳ Tab 关闭仅退出视图回到父 Agent。",
            ["c 打开 Subagents", "j/k 选择", "Enter 打开", "Ctrl+W 关闭视图"],
        )
        send_keys(master_fd, "c")
        time.sleep(1.4)
        send_keys(master_fd, "j")
        time.sleep(0.7)
        send_keys(master_fd, "k")
        time.sleep(0.5)
        send_keys(master_fd, "\r")
        time.sleep(2.3)
        send_keys(master_fd, "\x17")  # Ctrl+W close subagent view
        time.sleep(1.2)

        # ---- Chapter 6: new agent placeholder and tab management ----
        recorder.mark_chapter(
            "new-agent",
            "6. 新建 Agent 占位 Tab 与 Tab 管理",
            "按 n 打开新建 Agent，默认聚焦全局模型搜索；Tab 到 Prompt 输入任务后 Ctrl+S 立即进入启动中占位 Tab，绑定完成后可 R 重命名、Ctrl+B 折叠侧栏专注阅读。",
            ["n 新建", "Tab 切到 Prompt", "Ctrl+S 立即占位", "R 重命名 · Ctrl+B 折叠侧栏"],
        )
        send_keys(master_fd, "n")
        time.sleep(1.1)
        send_keys(master_fd, "\t")  # Search -> Prompt
        time.sleep(0.3)
        type_text(master_fd, "检查错误码是否与 OpenAPI 一致", delay=0.06)
        time.sleep(0.3)
        send_keys(master_fd, "\x13")  # Ctrl+S submit
        time.sleep(1.0)  # placeholder tab visible before delayed response binds
        time.sleep(2.7)
        send_keys(master_fd, "R")
        time.sleep(0.8)
        send_keys(master_fd, "\x15")  # Ctrl+U clear title
        time.sleep(0.2)
        type_text(master_fd, "核对错误码", delay=0.08)
        time.sleep(0.3)
        send_keys(master_fd, "\r")
        time.sleep(1.0)
        send_keys(master_fd, "\x02")  # Ctrl+B hide sidebar
        time.sleep(1.5)
        send_keys(master_fd, "\x02")  # restore
        time.sleep(0.9)

        # ---- Chapter 7: task board ----
        recorder.mark_chapter(
            "task-board",
            "7. 任务看板 Task Board",
            "按 K 在左栏打开任务看板：按 Needs action / Running / Review / Done 四泳道聚合 Workspace 与 Agent，j/k 选择任务，Enter 直达对应 Agent Tab，W 回到工作区。",
            ["K 打开/切换任务看板", "j/k 选择任务", "Enter 跳转 Agent", "W 返回工作区"],
        )
        send_keys(master_fd, "K")
        time.sleep(2.0)
        send_keys(master_fd, "j")
        time.sleep(0.7)
        send_keys(master_fd, "k")
        time.sleep(0.5)
        send_keys(master_fd, "W")
        time.sleep(1.1)

        # ---- Chapter 8: command center and file preview tab ----
        recorder.mark_chapter(
            "command-center-file",
            "8. 命令面板与文件预览 Tab",
            "Normal 按 / 打开全局搜索与命令面板，防抖搜索当前工作区文件；进入 [文件] 范围回车即可打开只读文件预览 Tab，v 在 Markdown 渲染/源码间切换。",
            ["/ 打开命令面板", "Tab 切换 [文件]", "Enter 打开文件 Tab", "v 切换渲染/源码"],
        )
        send_keys(master_fd, "/")
        time.sleep(0.9)
        type_text(master_fd, "webhooks", delay=0.075)
        time.sleep(1.4)
        send_keys(master_fd, "\t")
        time.sleep(0.8)
        send_keys(master_fd, "\r")
        time.sleep(1.8)
        send_keys(master_fd, "v")
        time.sleep(1.3)
        send_keys(master_fd, "v")
        time.sleep(1.0)
        send_keys(master_fd, "\x17")
        time.sleep(1.0)

        # ---- Chapter 9: settings modal and theme preview ----
        recorder.mark_chapter(
            "settings",
            "9. 设置弹窗与主题预览",
            "按 , 打开居中设置弹窗，应用分组与本地偏好持久化；在外观中预览 Light 主题立即重绘全界面，Esc 可还原后关闭。",
            [", 打开设置", "j / Enter 进入外观", "↑/↓ 预览配色主题", "Esc 取消并关闭"],
        )
        send_keys(master_fd, ",")
        time.sleep(1.5)
        send_keys(master_fd, "j")
        time.sleep(0.8)
        send_keys(master_fd, "\r")
        time.sleep(0.9)
        send_keys(master_fd, "\r")
        time.sleep(0.8)
        send_keys(master_fd, "\x1b[B")  # preview Light theme
        time.sleep(2.1)
        send_keys(master_fd, "\x1b")  # cancel preview (restores Default)
        time.sleep(0.8)
        send_keys(master_fd, "\x1b")  # close settings
        time.sleep(0.8)

        # ---- Chapter 10: Bot tab, reply copy and enable switch ----
        recorder.mark_chapter(
            "bot",
            "10. Bot Tab、复制回复与开启开关",
            "按 b 打开当前 Workspace 的 Bot Tab：回复支持 Markdown、[复制] 与本地时间；v 折叠工作区唤醒事件；s 进入设置，Space 切换 [✓] 开启 Bot（暂停/恢复）。",
            ["b 打开 Bot Tab", "v 折叠唤醒", "[/] 选择 · Y 复制回复", "s 设置 · Space 开启/关闭"],
        )
        send_keys(master_fd, "b")
        time.sleep(2.1)
        send_keys(master_fd, "v")
        time.sleep(1.2)
        send_keys(master_fd, "v")
        time.sleep(0.8)
        send_keys(master_fd, "[")  # select Bot reply turn
        time.sleep(0.6)
        send_keys(master_fd, "Y")  # copy Bot reply raw Markdown
        time.sleep(1.2)
        send_keys(master_fd, "s")
        time.sleep(1.9)
        send_keys(master_fd, " ")  # pause Bot
        time.sleep(1.4)
        send_keys(master_fd, " ")  # resume Bot
        time.sleep(1.6)
        send_keys(master_fd, "\x17")  # close Bot Tab view only
        time.sleep(1.0)

        # ---- Chapter 11: help and color legend ----
        recorder.mark_chapter(
            "help",
            "11. 帮助面板与颜色图例",
            "按 ? 打开按界面区域分组的完整快捷键表，PgUp/PgDn 翻页到颜色图例；Esc 关闭。",
            ["? 打开帮助", "PgUp/PgDn 翻页", "Esc 关闭"],
        )
        send_keys(master_fd, "?")
        time.sleep(1.5)
        send_keys(master_fd, "\x1b[6~")
        time.sleep(1.3)
        send_keys(master_fd, "\x1b[6~")
        time.sleep(1.3)
        send_keys(master_fd, "\x1b")
        time.sleep(0.8)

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


def main() -> None:
    args = parse_args()
    if args.screenshot_only:
        generate_screenshot(screenshot_time=args.screenshot_time)
        return
    record_demo()
    if not args.no_screenshot:
        generate_screenshot(screenshot_time=args.screenshot_time)


if __name__ == "__main__":
    main()
