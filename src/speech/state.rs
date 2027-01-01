// SPDX-License-Identifier: GPL-3.0-only
//! 语音输入状态机（ADR 0080）：
//! `Disabled → Initializing → Ready → Connecting → Listening → Stopping → Finalizing → Ready`，
//! 初始化失败进入 `Failed`。只负责状态与会话编号，不碰音频、网络和窗口。

/// 语音状态（规格强制八态，移除 WebView2 专属的 Recovering）。
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Disabled,
    Initializing,
    Ready,
    Connecting,
    Listening,
    Stopping,
    Finalizing,
    Failed,
}

/// 一轮识别结束的归属结果。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ended {
    pub session: u64,
    /// 是否由用户再按一次热键触发停止（进入 Stopping/Finalizing）；`false` 表示服务自行结束/异常。
    pub user_stopped: bool,
}

/// 状态机本体。
#[derive(Debug)]
pub struct Machine {
    state: State,
    session: u64,
    next_session: u64,
}

impl Machine {
    /// 新实例：进入 `Initializing`（原生引擎随后立即 Ready）。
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

    pub fn mark_ready(&mut self) -> bool {
        if self.state == State::Initializing {
            self.state = State::Ready;
            self.session = 0;
            true
        } else {
            false
        }
    }

    #[allow(dead_code)]
    pub fn mark_failed(&mut self) -> bool {
        if self.state == State::Initializing {
            self.state = State::Failed;
            self.session = 0;
            true
        } else {
            false
        }
    }

    /// 热键按下：只有 Ready 接受；分配递增会话号并进入 Connecting。
    pub fn hotkey_down(&mut self) -> Option<u64> {
        if self.state != State::Ready {
            return None;
        }
        self.next_session += 1;
        self.session = self.next_session;
        self.state = State::Connecting;
        Some(self.session)
    }

    /// 再次按热键停止：Connecting / Listening → Stopping，返回需停止的会话号。
    /// Stopping / Finalizing 重复停止安全忽略；其它状态忽略。
    pub fn hotkey_up(&mut self) -> Option<u64> {
        match self.state {
            State::Connecting | State::Listening => {
                self.state = State::Stopping;
                Some(self.session)
            }
            _ => None,
        }
    }

    /// 服务端确认 started：Connecting → Listening；已进入 Stopping 时保持 Stopping。
    pub fn started(&mut self) -> bool {
        if self.state == State::Connecting && self.session != 0 {
            self.state = State::Listening;
            true
        } else {
            false
        }
    }

    /// 采集已停止且 `--end--` 已发送：Stopping → Finalizing，等待 `data.is_last`。
    pub fn begin_finalizing(&mut self) -> bool {
        if self.state == State::Stopping && self.session != 0 {
            self.state = State::Finalizing;
            true
        } else {
            false
        }
    }

    /// 工作线程结束当前会话，回到 Ready 并释放会话号。
    /// 只有存在活动会话且仍处于活动状态时接受。
    pub fn end(&mut self) -> Option<Ended> {
        if self.session == 0 {
            return None;
        }
        if !matches!(
            self.state,
            State::Connecting | State::Listening | State::Stopping | State::Finalizing
        ) {
            return None;
        }
        let ended = Ended {
            session: self.session,
            user_stopped: matches!(self.state, State::Stopping | State::Finalizing),
        };
        self.session = 0;
        self.state = State::Ready;
        Some(ended)
    }

    /// 超时 / 休眠唤醒 / 强制取消：回到 Ready（不提交），返回被放弃的会话号。
    pub fn abort_to_ready(&mut self) -> Option<u64> {
        if !self.busy() {
            return None;
        }
        let s = self.session;
        self.session = 0;
        self.state = State::Ready;
        Some(s)
    }

    /// 关闭语音功能 → Disabled。
    pub fn disable(&mut self) {
        self.state = State::Disabled;
        self.session = 0;
    }

    /// 当前是否处于占线状态。
    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            State::Connecting | State::Listening | State::Stopping | State::Finalizing
        )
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
        assert_eq!((m.state(), m.session_id()), (State::Connecting, s1));
        assert!(m.hotkey_down().is_none(), "Connecting 中不重复开始");
        assert!(m.started());
        assert_eq!(m.state(), State::Listening);
        assert_eq!(m.hotkey_up(), Some(s1));
        assert_eq!(m.state(), State::Stopping);
        assert!(m.begin_finalizing());
        assert_eq!(m.state(), State::Finalizing);
        let e = m.end().expect("结束事件应关闭当前会话");
        assert_eq!(
            e,
            Ended {
                session: s1,
                user_stopped: true
            }
        );
        assert_eq!((m.state(), m.session_id()), (State::Ready, 0));
        let s2 = m.hotkey_down().unwrap();
        assert!(s2 > s1);
        assert_eq!(m.hotkey_up(), Some(s2));
        assert_eq!(m.end().unwrap().session, s2);
    }

    #[test]
    fn stop_before_started_stays_stopping_then_finalizes() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        assert_eq!(m.hotkey_up(), Some(s), "Connecting 时再按停止也要进入 Stopping");
        assert_eq!(m.state(), State::Stopping);
        assert!(!m.started(), "已进入 Stopping 时迟到的 started 不改变状态");
        assert!(m.begin_finalizing());
        let e = m.end().unwrap();
        assert_eq!(
            e,
            Ended {
                session: s,
                user_stopped: true
            }
        );
        assert_eq!(m.state(), State::Ready);
    }

    #[test]
    fn stopping_and_finalizing_ignore_repeat_stop_and_new_start() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        assert!(m.started());
        assert_eq!(m.hotkey_up(), Some(s));
        assert!(m.hotkey_up().is_none(), "Stopping 重复停止安全忽略");
        assert!(m.hotkey_down().is_none(), "Stopping 拒绝新任务");
        assert!(m.begin_finalizing());
        assert!(m.hotkey_up().is_none(), "Finalizing 重复停止安全忽略");
        assert!(m.hotkey_down().is_none(), "Finalizing 拒绝新任务");
        assert!(m.end().is_some());
    }

    #[test]
    fn unexpected_server_end_is_not_flagged_user_stopped() {
        let mut m = Machine::new();
        m.mark_ready();
        let s = m.hotkey_down().unwrap();
        m.started();
        let e = m.end().unwrap();
        assert_eq!(
            e,
            Ended {
                session: s,
                user_stopped: false
            }
        );
        assert_eq!(m.state(), State::Ready);
    }

    #[test]
    fn abort_discards_current_round_from_any_busy_state() {
        for state in [State::Connecting, State::Listening, State::Stopping, State::Finalizing] {
            let mut m = Machine::new();
            m.mark_ready();
            let s = m.hotkey_down().unwrap();
            match state {
                State::Connecting => {}
                State::Listening => {
                    m.started();
                }
                State::Stopping => {
                    m.started();
                    m.hotkey_up();
                }
                State::Finalizing => {
                    m.started();
                    m.hotkey_up();
                    m.begin_finalizing();
                }
                _ => unreachable!(),
            }
            assert_eq!(m.state(), state);
            assert_eq!(m.abort_to_ready(), Some(s));
            assert_eq!((m.state(), m.session_id()), (State::Ready, 0));
            assert!(m.end().is_none(), "旧会话的结束事件必须被丢弃");
        }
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
        assert!(!m.mark_ready());
        assert!(m.abort_to_ready().is_none());
    }
}
