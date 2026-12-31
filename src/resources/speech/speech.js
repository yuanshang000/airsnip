// SPDX-License-Identifier: GPL-3.0-only
// AirSnip 语音识别页面桥（ADR 0072）。
// 约束：只创建一个 SpeechRecognition 并全程复用；不监听全局热键、不操作系统输入、
// 不管理 WebView2 生命周期；仅通过 WebMessage JSON 与 Rust 宿主通信。
(() => {
  "use strict";

  const post = (obj) => {
    try {
      window.chrome.webview.postMessage(obj);
    } catch (_) {
      // 宿主已销毁时静默丢弃
    }
  };

  const Recognition = window.SpeechRecognition || window.webkitSpeechRecognition;
  if (typeof Recognition !== "function") {
    post({ type: "ERROR", session_id: 0, code: "unsupported", message: "Web Speech API unavailable" });
    return;
  }

  // 唯一实例：整页生命周期只创建一次，后续每轮 START/STOP 复用。
  const recognition = new Recognition();
  recognition.lang = "zh-CN";
  recognition.continuous = true;
  recognition.interimResults = true;
  recognition.maxAlternatives = 1;

  let active = false;
  let sessionId = 0;
  let sequence = 0;
  let started = false;
  let stopRequested = false;
  let finalIndexes = new Set();
  let lastInterimText = "";
  let abortTimer = null;

  const clearAbortTimer = () => {
    if (abortTimer !== null) {
      clearTimeout(abortTimer);
      abortTimer = null;
    }
  };

  const mapError = (raw) => {
    const name = String(raw || "unknown");
    switch (name) {
      case "network":
      case "not-allowed":
      case "service-not-allowed":
      case "audio-capture":
      case "no-speech":
      case "aborted":
      case "language-not-supported":
        return name.replace(/-/g, "_");
      case "bad-grammar":
        return "bad_grammar";
      default:
        return "unknown";
    }
  };

  const safeStop = () => {
    try {
      recognition.stop();
    } catch (_) {
      try {
        recognition.abort();
      } catch (_) {
        // 忽略：由宿主超时兜底
      }
    }
    // 一次性兜底：停止后迟迟没有 onend 时再 abort 一次，确保麦克风不残留采集。
    if (abortTimer === null) {
      abortTimer = setTimeout(() => {
        abortTimer = null;
        if (active && sessionId !== 0) {
          try {
            recognition.abort();
          } catch (_) {
            // 忽略
          }
        }
      }, 2500);
    }
  };

  const finishUnexpected = (sid) => {
    if (!active || sessionId !== sid) return;
    active = false;
    started = false;
    stopRequested = false;
    sequence = 0;
    lastInterimText = "";
    clearAbortTimer();
    post({ type: "ERROR", session_id: sid, code: "start_failed", message: "recognition start failed" });
    sessionId = 0;
    post({ type: "END", session_id: sid });
  };

  const onStartCommand = (msg) => {
    const sid = Number(msg.session_id);
    if (!Number.isInteger(sid) || sid <= 0) return;
    // 已有活动会话：拒绝重复 start，不创建新对象
    if (active || sessionId !== 0) return;
    active = true;
    sessionId = sid;
    sequence = 0;
    started = false;
    stopRequested = false;
    finalIndexes = new Set();
    lastInterimText = "";
    try {
      recognition.start();
    } catch (_) {
      // 上一次尚未完全结束：abort 清理，但绝不新建 Recognition
      try {
        recognition.abort();
      } catch (_) {
        // 忽略
      }
      finishUnexpected(sid);
    }
  };

  const onStopCommand = (msg) => {
    const sid = Number(msg.session_id);
    if (!active || sid !== sessionId) return; // 过期/不匹配的 STOP 直接丢弃
    stopRequested = true;
    if (!started) return; // onstart 触发后立即 safeStop
    safeStop();
  };

  recognition.onstart = () => {
    if (!active || sessionId === 0) return;
    started = true;
    post({ type: "STARTED", session_id: sessionId });
    if (stopRequested) safeStop();
  };
  recognition.onaudiostart = () => {};
  recognition.onspeechstart = () => {};
  recognition.onspeechend = () => {};
  recognition.onaudioend = () => {};
  recognition.onresult = (event) => {
    if (!active || sessionId === 0) return;
    if (!event || !event.results) return;
    let interim = "";
    const from = typeof event.resultIndex === "number" ? event.resultIndex : 0;
    for (let i = from; i < event.results.length; i += 1) {
      const result = event.results[i];
      if (!result || !result[0]) continue;
      const text = String(result[0].transcript || "");
      if (result.isFinal) {
        if (finalIndexes.has(i)) continue; // 同一 final 只上报一次
        finalIndexes.add(i);
        const trimmed = text.trim();
        if (trimmed) {
          sequence += 1;
          post({ type: "FINAL", session_id: sessionId, sequence, text: trimmed });
        }
      } else {
        interim += text;
      }
    }
    const preview = interim.trim();
    if (preview && preview !== lastInterimText) {
      lastInterimText = preview;
      sequence += 1;
      post({ type: "INTERIM", session_id: sessionId, sequence, text: preview });
    }
  };
  recognition.onerror = (event) => {
    if (sessionId === 0) return;
    if (active) {
      post({
        type: "ERROR",
        session_id: sessionId,
        code: mapError(event && event.error),
        message: String((event && event.error) || ""),
      });
    }
  };
  recognition.onend = () => {
    clearAbortTimer();
    if (sessionId === 0) {
      active = false;
      started = false;
      stopRequested = false;
      return;
    }
    const sid = sessionId;
    sessionId = 0;
    active = false;
    started = false;
    stopRequested = false;
    sequence = 0;
    lastInterimText = "";
    finalIndexes = new Set();
    post({ type: "END", session_id: sid });
  };

  window.chrome.webview.addEventListener("message", (event) => {
    let msg = event && event.data;
    if (typeof msg === "string") {
      try {
        msg = JSON.parse(msg);
      } catch (_) {
        return;
      }
    }
    if (!msg || typeof msg !== "object") return;
    if (msg.type === "START") onStartCommand(msg);
    else if (msg.type === "STOP") onStopCommand(msg);
  });

  // 能力检测与唯一实例就绪后才通知宿主；宿主收到 READY 才进入 Ready 状态。
  post({ type: "READY", version: 1 });
})();
