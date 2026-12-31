// SPDX-License-Identifier: GPL-3.0-only
//! 进程内共享 OCR 服务（ADR 0069）：惰性 FIFO worker 与空闲回收。

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{OcrConfig, OcrError, OcrLine, RgbImage};

/// 引擎空闲后自动释放的等待时间（60 秒）。
pub const OCR_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// 可注入的 OCR 引擎后端。
pub trait OcrBackend: Send {
    fn recognize(&self, image: &RgbImage) -> Result<Vec<OcrLine>, OcrError>;
}

struct EngineBackend(super::OcrEngine);
unsafe impl Send for EngineBackend {}
impl OcrBackend for EngineBackend {
    fn recognize(&self, image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
        self.0.recognize(image)
    }
}

/// 引擎懒加载器；测试可注入假引擎。
pub type OcrLoader = Arc<dyn Fn(&OcrConfig) -> Result<Box<dyn OcrBackend>, OcrError> + Send + Sync>;

struct Job {
    config: OcrConfig,
    image: RgbImage,
    reply: Sender<Result<Vec<OcrLine>, OcrError>>,
}

enum Message {
    Job(Job),
    Shutdown,
}

struct WorkerState {
    sender: Option<Sender<Message>>,
    join: Option<JoinHandle<()>>,
    worker_id: u64,
}

/// 进程内共享的 OCR worker；启动时不建线程、不加载 DLL。
pub struct OcrService {
    loader: OcrLoader,
    idle_timeout: Duration,
    state: Arc<Mutex<WorkerState>>,
    next_id: AtomicU64,
    started: Arc<AtomicBool>,
    pending: Arc<AtomicUsize>,
    busy: Arc<AtomicBool>,
}

impl OcrService {
    pub fn new() -> Self {
        Self::with_loader(
            Arc::new(|config| Ok(Box::new(EngineBackend(super::OcrEngine::load(config)?)) as Box<dyn OcrBackend>)),
            OCR_IDLE_TIMEOUT,
        )
    }

    pub fn global() -> &'static Self {
        static SERVICE: std::sync::OnceLock<OcrService> = std::sync::OnceLock::new();
        SERVICE.get_or_init(Self::new)
    }

    pub fn with_loader(loader: OcrLoader, idle_timeout: Duration) -> Self {
        Self {
            loader,
            idle_timeout,
            state: Arc::new(Mutex::new(WorkerState {
                sender: None,
                join: None,
                worker_id: 0,
            })),
            next_id: AtomicU64::new(0),
            started: Arc::new(AtomicBool::new(false)),
            pending: Arc::new(AtomicUsize::new(0)),
            busy: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 任务按提交顺序串行处理；调用线程只复制载荷并入队。
    pub fn submit(
        &self,
        config: OcrConfig,
        image: RgbImage,
    ) -> Result<Receiver<Result<Vec<OcrLine>, OcrError>>, OcrError> {
        let (reply, result) = mpsc::channel();
        let mut job = Job { config, image, reply };
        let mut state = self.state.lock().map_err(|_| OcrError::WorkerClosed)?;
        self.pending.fetch_add(1, Ordering::AcqRel);
        self.busy.store(true, Ordering::Release);
        if let Some(tx) = state.sender.as_ref() {
            match tx.send(Message::Job(job)) {
                Ok(()) => {
                    self.started.store(true, Ordering::Release);
                    return Ok(result);
                }
                Err(mpsc::SendError(Message::Job(returned))) => {
                    // 旧 worker 已退出：丢弃其句柄，下面重建 worker（旧线程已结束或即将结束）。
                    job = returned;
                    state.sender = None;
                    state.worker_id = 0;
                    state.join = None;
                }
                Err(_) => {
                    self.release_pending();
                    return Err(OcrError::WorkerClosed);
                }
            }
        }
        let (tx, rx) = mpsc::channel();
        let worker_id = self.next_id.fetch_add(1, Ordering::AcqRel) + 1;
        let loader = Arc::clone(&self.loader);
        let started = Arc::clone(&self.started);
        let timeout = self.idle_timeout;
        let pending = Arc::clone(&self.pending);
        let busy = Arc::clone(&self.busy);
        let state_bg = Arc::clone(&self.state);
        let spawned = std::thread::Builder::new()
            .name("airsnip-ocr".into())
            .spawn(move || run(rx, loader, timeout, started, pending, busy, state_bg, worker_id));
        match spawned {
            Ok(join) => {
                if tx.send(Message::Job(job)).is_err() {
                    drop(join);
                    self.release_pending();
                    self.started.store(false, Ordering::Release);
                    return Err(OcrError::WorkerClosed);
                }
                self.started.store(true, Ordering::Release);
                state.sender = Some(tx);
                state.join = Some(join);
                state.worker_id = worker_id;
                Ok(result)
            }
            Err(_) => {
                self.release_pending();
                self.started.store(false, Ordering::Release);
                Err(OcrError::WorkerClosed)
            }
        }
    }

    fn release_pending(&self) {
        if self.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.busy.store(false, Ordering::Release);
        }
    }

    /// 主动释放空闲引擎（组件切换/回滚/卸载前调用）；有任务排队或执行时不做任何事。
    pub fn release_idle(&self) -> bool {
        if self.pending.load(Ordering::Acquire) > 0 {
            return false;
        }
        let (sender, join) = {
            let Ok(mut state) = self.state.lock() else {
                return false;
            };
            let Some(sender) = state.sender.take() else {
                return false;
            };
            state.worker_id = 0;
            self.started.store(false, Ordering::Release);
            (sender, state.join.take())
        };
        let _ = sender.send(Message::Shutdown);
        drop(sender);
        if let Some(join) = join {
            let _ = join.join();
        }
        true
    }

    pub fn is_started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }

    /// OCR 任务排队/执行期间的忙标志，与组件管理器共享以阻止安装/回滚/卸载。
    pub fn busy_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.busy)
    }

    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    rx: Receiver<Message>,
    loader: OcrLoader,
    timeout: Duration,
    started: Arc<AtomicBool>,
    pending: Arc<AtomicUsize>,
    busy: Arc<AtomicBool>,
    state: Arc<Mutex<WorkerState>>,
    worker_id: u64,
) {
    let mut engine: Option<(OcrConfig, Box<dyn OcrBackend>)> = None;
    loop {
        let job = match rx.recv_timeout(timeout) {
            Ok(Message::Job(job)) => job,
            Ok(Message::Shutdown) => break,
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if engine
            .as_ref()
            .is_none_or(|(config, _)| !same_config(config, &job.config))
        {
            engine = None;
            match loader(&job.config) {
                Ok(loaded) => engine = Some((job.config.clone(), loaded)),
                Err(error) => {
                    finish_job(&pending, &busy, job.reply, Err(error));
                    continue;
                }
            }
        }
        let result = engine.as_ref().expect("loaded OCR engine").1.recognize(&job.image);
        finish_job(&pending, &busy, job.reply, result);
    }
    // 空闲超时退出与 submit 并发：先在状态锁内摘掉自己的 sender（存在即拒绝后续提交），
    // 再排空通道里已排入的任务并回收 pending/busy，避免任务被丢弃后永久卡忙。
    if let Ok(mut st) = state.lock()
        && st.worker_id == worker_id
    {
        st.sender = None;
        st.worker_id = 0;
        started.store(false, Ordering::Release);
    }
    while let Ok(message) = rx.try_recv() {
        if let Message::Job(job) = message {
            finish_job(&pending, &busy, job.reply, Err(OcrError::WorkerClosed));
        }
    }
    drop(engine);
}

/// 先归还 pending / busy，再把结果交给调用方：调用方收到结果时忙态必须已经清除。
fn finish_job(
    pending: &AtomicUsize,
    busy: &AtomicBool,
    reply: Sender<Result<Vec<OcrLine>, OcrError>>,
    result: Result<Vec<OcrLine>, OcrError>,
) {
    if pending.fetch_sub(1, Ordering::AcqRel) == 1 {
        busy.store(false, Ordering::Release);
    }
    let _ = reply.send(result);
}

fn same_config(left: &OcrConfig, right: &OcrConfig) -> bool {
    left.dll_path == right.dll_path
        && left.det_model == right.det_model
        && left.rec_model == right.rec_model
        && left.dictionary == right.dictionary
}

impl Default for OcrService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    struct FakeBackend(Arc<AtomicUsize>);
    impl OcrBackend for FakeBackend {
        fn recognize(&self, _image: &RgbImage) -> Result<Vec<OcrLine>, OcrError> {
            self.0.fetch_add(1, Ordering::AcqRel);
            Ok(vec![])
        }
    }

    fn config(tag: &str) -> OcrConfig {
        OcrConfig {
            dll_path: PathBuf::from(tag),
            det_model: PathBuf::from(tag),
            rec_model: PathBuf::from(tag),
            dictionary: PathBuf::from(tag),
        }
    }

    #[test]
    fn idle_service_releases_engine_and_reloads_lazily() {
        let loads = Arc::new(AtomicUsize::new(0));
        let loader_loads = loads.clone();
        let loader: OcrLoader = Arc::new(move |_| {
            loader_loads.fetch_add(1, Ordering::AcqRel);
            Ok(Box::new(FakeBackend(Arc::new(AtomicUsize::new(0)))) as Box<dyn OcrBackend>)
        });
        let service = OcrService::with_loader(loader, Duration::from_secs(60));
        let config = config("a");
        assert!(!service.is_started());
        assert!(!service.is_busy_for_test());
        let image = RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
        service
            .submit(config.clone(), image.clone())
            .unwrap()
            .recv()
            .unwrap()
            .unwrap();
        assert_eq!(loads.load(Ordering::Acquire), 1);
        assert!(service.release_idle());
        assert!(!service.is_started());
        assert!(!service.release_idle());
        service.submit(config, image).unwrap().recv().unwrap().unwrap();
        assert_eq!(loads.load(Ordering::Acquire), 2);
        service.release_idle();
    }

    #[test]
    fn busy_flag_tracks_queued_and_running_jobs() {
        let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let gate_worker = gate.clone();
        let loader: OcrLoader = Arc::new(move |_| {
            let (lock, cond) = &*gate_worker;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cond.wait(open).unwrap();
            }
            Ok(Box::new(FakeBackend(Arc::new(AtomicUsize::new(0)))) as Box<dyn OcrBackend>)
        });
        let service = OcrService::with_loader(loader, Duration::from_secs(60));
        let busy = service.busy_flag();
        let image = RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
        let first = service.submit(config("a"), image.clone()).unwrap();
        assert!(busy.load(Ordering::Acquire));
        assert!(service.is_started(), "提交任务后服务应标记为已启动");
        assert!(!service.release_idle(), "任务未完成时不得释放");
        let (lock, cond) = &*gate;
        *lock.lock().unwrap() = true;
        cond.notify_all();
        first.recv().unwrap().unwrap();
        assert!(!busy.load(Ordering::Acquire), "调用方收到结果时忙态必须已清除");
        assert!(service.is_started());
        assert!(service.release_idle());
        assert!(!service.is_started(), "主动释放后应复位启动状态");
    }

    #[test]
    fn submit_sets_started_even_when_loader_fails() {
        let loader: OcrLoader = Arc::new(|_| Err(OcrError::Dll("fail".into())));
        let service = OcrService::with_loader(loader, Duration::from_secs(60));
        let image = RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
        let result = service.submit(config("a"), image.clone()).unwrap();
        assert!(service.is_started());
        assert!(matches!(result.recv().unwrap(), Err(OcrError::Dll(_))));
        assert!(!service.is_busy_for_test());
        assert!(service.release_idle());
        assert!(!service.is_started());
    }

    #[test]
    fn idle_timeout_exit_reclaims_queued_job_and_busy() {
        let loader: OcrLoader =
            Arc::new(|_| Ok(Box::new(FakeBackend(Arc::new(AtomicUsize::new(0)))) as Box<dyn OcrBackend>));
        let service = OcrService::with_loader(loader, Duration::from_millis(1));
        let image = RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
        // 首次提交后等待 worker 因空闲超时退出，再提交：不能卡在忙态。
        let first = service.submit(config("a"), image.clone()).unwrap();
        assert!(first.recv().unwrap().is_ok());
        std::thread::sleep(Duration::from_millis(30));
        let second = service.submit(config("a"), image.clone()).unwrap();
        let result = second.recv().unwrap();
        assert!(result.is_ok(), "新提交应自动重启 worker：{result:?}");
        assert!(!service.is_busy_for_test());
        assert!(service.is_started());
        service.release_idle();
    }

    #[test]
    fn timeout_submit_race_never_leaks_busy() {
        let loader: OcrLoader =
            Arc::new(|_| Ok(Box::new(FakeBackend(Arc::new(AtomicUsize::new(0)))) as Box<dyn OcrBackend>));
        let service = OcrService::with_loader(loader, Duration::from_millis(1));
        let image = RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(1));
            let result = service.submit(config("a"), image.clone()).unwrap();
            let outcome = result.recv().unwrap_or(Err(OcrError::WorkerClosed));
            assert!(
                outcome.is_ok() || matches!(outcome, Err(OcrError::WorkerClosed)),
                "worker 并发退出时只能成功或报关闭：{outcome:?}"
            );
            assert!(!service.is_busy_for_test(), "任何结果后 busy 都必须清除");
        }
        service.release_idle();
    }

    impl OcrService {
        fn is_busy_for_test(&self) -> bool {
            self.busy.load(Ordering::Acquire)
        }
    }
}
