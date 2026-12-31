// SPDX-License-Identifier: GPL-3.0-only
//! 语音输入状态机（ADR 0072）：`Disabled → Initializing → Ready → Starting → Listening → Stopping`，
//! 异常 `Recovering → Ready / Failed`。只负责状态与会话编号，不碰 WebView2 / 窗口。

/// 语音状态（规格强制八态）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Disabled,
    Initializing,
    Ready,
    Starting,
    Listening,
    Stopping,
    Recovering,
    Failed,
}

/// 一轮 `onend` 的归属结果。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ended {
    pub session: u64,
    /// 是否由用户松开热键（STOP）正常结束；`false` 表示服务自行结束/异常。
    pub stopped: bool,
}

/// 状态机本体。
#[derive(Debug)]
pub struct Machine {
    state: State,
    session: u64,
    next_session: u64,
}

impl Machine {
    /// 新实例：进入 `Initializing`（随后等待页面 READY）。
    pub fn new() -> Self {
        Self {
            state: State::Initializing,
            session: 0,
            next_session: 1000,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// 当前活动会话编号；无活动会话为 0。
    pub fn session_id(&self) -> u64 {
        self.session
    }

    /// 页面 READY（首次初始化或恢复完成）或恢复成功 → Ready。
    pub fn mark_ready(&mut self) -> bool {
        if matches!(self.state, State::Initializing | State::Recovering) {
            self.state = State::Ready;
            self.session = 0;
            true
        } else {
            false
        }
    }

    /// 初始化 / 恢复失败 → Failed。
    pub fn mark_failed(&mut self) -> bool {
        if matches!(self.state, State::Initializing | State::Recovering) {
            self.state = State::Failed;
            self.session = 0;
            true
        } else {
            false
        }
    }

    /// 热键按下：只有 Ready 接受；分配递增会话号并进入 Starting。
    /// 其它状态（含 Starting/Listening/Stopping/Recovering/Failed）一律忽略，不重复开始。
    pub fn hotkey_down(&mut self) -> Option<u64> {
        if self.state != State::Ready {
            return None;
        }
        self.next_session += 1;
        self.session = self.next_session;
        self.state = State::Starting;
        Some(self.session)
    }

    /// 热键松开：Starting / Listening → Stopping，返回需停止的会话号。
    /// Stopping 保持等待当前轮结束，不重复发送；其它状态忽略。
    pub fn hotkey_up(&mut self) -> Option<u64> {
        match self.state {
            State::Starting | State::Listening => {
                self.state = State::Stopping;
                Some(self.session)
            }
            _ => None,
        }
    }

    /// 页面 `onstart`：Starting → Listening；Stopping 保持 Stopping（用户已再按停止）。
    pub fn js_started(&mut self) -> bool {
        if self.state == State::Starting && self.session != 0 {
            self.state = State::Listening;
            true
        } else {
            false
        }
    }

    /// 页面 `onend`：当前会话结束，回到 Ready 并释放会话号。
    /// 只有 Starting / Listening / Stopping 且存在活动会话时接受。
    pub fn js_end(&mut self) -> Option<Ended> {
        if self.session == 0 {
            return None;
        }
        if !matches!(self.state, State::Starting | State::Listening | State::Stopping) {
            return None;
        }
        let ended = Ended {
            session: self.session,
            stopped: self.state == State::Stopping,
        };
        self.session = 0;
        self.state = State::Ready;
        Some(ended)
    }

    /// 超时 / 电源恢复等主动放弃当前轮：回到 Ready（不提交），返回被放弃的会话号。
    pub fn abort_to_ready(&mut self) -> Option<u64> {
        if self.session == 0 || !matches!(self.state, State::Starting | State::Listening | State::Stopping) {
            return None;
        }
        let s = self.session;
        self.session = 0;
        self.state = State::Ready;
        Some(s)
    }

    /// WebView2 崩溃 / ProcessFailed：进入 Recovering 并清空当前会话；
    /// 返回 true 表示当时有活动会话（其最终文本必须丢弃）。
    pub fn begin_recovery(&mut self) -> bool {
        if matches!(self.state, State::Disabled | State::Failed | State::Recovering) {
            return false;
        }
        let had_session = self.session != 0;
        self.session = 0;
        self.state = State::Recovering;
        had_session
    }

    /// 关闭语音功能 → Disabled。
    pub fn disable(&mut self) {
        self.state = State::Disabled;
        self.session = 0;
    }

    /// 超时判断用：当前是否处于占线状态。
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Starting | State::Listening | State::Stopping)
    }
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_happy_path_with_unique_sessions() {
        let mut m = Machine::new();
        assert_eq!(m.state(), State::Initializing);
        assert!(m.hotkey_down().is_none(), "初始化完成前不得开始");
        assert!(m.mark_ready());
        let s1 = m.hotkey_down().expect("Ready 应接受开始");
        assert_eq!((m.state(), m.session_id()), (State::Starting, s1));
        assert!(m.hotkey_down().is_none(), "Starting 中不重复开始");
        assert!(m.js_started());
        assert_eq!(m.state(), State::Listening);
        assert_eq!(m.hotkey_up(), Some(s1));
        assert_eq!(m.state(), State::Stopping);
        let e = m.js_end().expect("onend 应结束当前会话");
        assert_eq!(
            e,
            Ended {
                session: s1,
                stopped: true
            }
        );
        assert_eq!((m.state(), m.session_id()), (State::Ready, 0));
        // 第二轮复用同一实例，会话号递增
        let s2 = m.hotkey_down().unwrap();
        assert!(s2 > s1);
        assert_eq!(m.hotkey_up(), Some(s2));
        assert_eq!(m.js_end().unwrap().session, s2);
    }

    #[test]
    fn release_before_onstart_still_stops_when_end_arrives() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        assert_eq!(m.hotkey_up(), Some(s), "Starting 时再按停止也要进入 Stopping");
        assert_eq!(m.state(), State::Stopping);
        assert!(!m.js_started(), "已进入 Stopping 时迟到的 onstart 不改变状态");
        let e = m.js_end().unwrap();
        assert_eq!(
            e,
            Ended {
                session: s,
                stopped: true
            }
        );
        assert_eq!(m.state(), State::Ready);
    }

    #[test]
    fn stopping_ignores_second_release_and_starts() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        assert!(m.js_started());
        assert_eq!(m.hotkey_up(), Some(s));
        assert!(m.hotkey_up().is_none(), "Stopping 重复停止不重复发送 STOP");
        assert!(m.hotkey_down().is_none(), "Stopping 拒绝新任务");
        assert!(m.js_end().is_some());
    }

    #[test]
    fn unexpected_end_from_listening_is_not_flagged_stopped() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        m.js_started();
        let e = m.js_end().unwrap();
        assert_eq!(
            e,
            Ended {
                session: s,
                stopped: false
            }
        );
        assert_eq!(m.state(), State::Ready);
    }

    #[test]
    fn crash_during_active_session_enters_recovering_and_drops_session() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        m.js_started();
        assert!(m.begin_recovery(), "崩溃时有活动会话");
        assert_eq!((m.state(), m.session_id()), (State::Recovering, 0));
        assert!(m.hotkey_down().is_none(), "Recovering 拒绝新任务");
        assert!(m.js_end().is_none(), "旧会话的 END 被丢弃");
        assert!(m.mark_ready(), "恢复成功");
        assert_eq!(m.state(), State::Ready);
        assert!(m.hotkey_down().unwrap() > s);
    }

    #[test]
    fn failed_states_need_restart_or_explicit_retry() {
        let mut m = Machine::new();
        assert!(m.mark_failed());
        assert_eq!(m.state(), State::Failed);
        assert!(!m.mark_ready(), "Failed 不能被迟到的 READY 拉回 Ready");
        assert!(m.hotkey_down().is_none());
        m.disable();
        assert_eq!(m.state(), State::Disabled);
        assert!(!m.begin_recovery(), "Disabled 不进入恢复");
    }

    #[test]
    fn abort_discards_current_round() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        m.js_started();
        assert_eq!(m.abort_to_ready(), Some(s));
        assert_eq!((m.state(), m.session_id()), (State::Ready, 0));
        assert!(m.js_end().is_none());
    }
}
