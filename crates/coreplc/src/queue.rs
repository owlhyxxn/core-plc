use crate::driver::PlcDriver;
use crate::error::{Error, Result};
use crate::logging;
use std::any::Any;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tracing::{error, info, warn};

const QUEUE_SIZE: usize = 100;
const CHECK_INTERVAL: Duration = Duration::from_secs(3);

pub type Responder<T> = oneshot::Sender<Result<T>>;

#[derive(Debug)]
pub struct PlcRequest {
    pub device: String,
    pub operation: Operation,
}

#[derive(Debug)]
pub enum Operation {
    ReadWords(usize, Responder<Vec<u16>>),
    WriteWords(Vec<u16>, Responder<()>),
    ReadBits(usize, Responder<Vec<bool>>),
    WriteBits(Vec<bool>, Responder<()>),
    ReadDwords(usize, Responder<Vec<u32>>),
    WriteDwords(Vec<u32>, Responder<()>),
    ReadString(usize, Responder<String>),
    ReadClock(Vec<(String, usize)>, Responder<Vec<u16>>),
    Custom(Box<dyn Any + Send>, Responder<Box<dyn Any + Send>>),
}

impl Operation {
    fn is_abandoned(&self) -> bool {
        match self {
            Operation::ReadWords(_, tx) => tx.is_closed(),
            Operation::WriteWords(_, tx) => tx.is_closed(),
            Operation::ReadBits(_, tx) => tx.is_closed(),
            Operation::WriteBits(_, tx) => tx.is_closed(),
            Operation::ReadDwords(_, tx) => tx.is_closed(),
            Operation::WriteDwords(_, tx) => tx.is_closed(),
            Operation::ReadString(_, tx) => tx.is_closed(),
            Operation::ReadClock(_, tx) => tx.is_closed(),
            Operation::Custom(_, tx) => tx.is_closed(),
        }
    }
}

#[derive(Clone)]
pub struct PlcQueue {
    tx: mpsc::Sender<PlcRequest>,
    stop: mpsc::Sender<oneshot::Sender<()>>,
    connected: Arc<AtomicBool>,
}

impl PlcQueue {
    pub fn start(driver: Box<dyn PlcDriver>, name: Option<Arc<str>>) -> Self {
        let (tx, rx) = mpsc::channel(QUEUE_SIZE);
        let (stop, stop_rx) = mpsc::channel(1);
        let connected = Arc::new(AtomicBool::new(false));
        let worker = Worker { driver, connected: connected.clone() };
        let work = worker.run(rx, stop_rx);
        match name {
            Some(name) => tokio::spawn(logging::for_plc(name, work)),
            None => tokio::spawn(work),
        };
        Self { tx, stop, connected }
    }

    pub async fn shutdown(&self) {
        let (done, wait) = oneshot::channel();
        if self.stop.send(done).await.is_ok() {
            let _ = wait.await;
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn pending(&self) -> usize {
        self.tx.max_capacity() - self.tx.capacity()
    }

    pub fn try_send(&self, request: PlcRequest) -> Result<()> {
        self.tx.try_send(request).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => Error::QueueFull,
            mpsc::error::TrySendError::Closed(_) => Error::Internal("Queue is closed".to_string()),
        })
    }
}

async fn guard<T>(call: impl Future<Output = Result<T>>) -> Result<T> {
    let mut call = std::pin::pin!(call);
    std::future::poll_fn(|cx| {
        catch_unwind(AssertUnwindSafe(|| call.as_mut().poll(cx))).unwrap_or_else(|panic| {
            let reason = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown");
            Poll::Ready(Err(Error::Internal(format!("PLC driver crashed: {}", reason))))
        })
    })
    .await
}

struct Worker {
    driver: Box<dyn PlcDriver>,
    connected: Arc<AtomicBool>,
}

impl Worker {
    async fn run(
        mut self,
        mut rx: mpsc::Receiver<PlcRequest>,
        mut stop: mpsc::Receiver<oneshot::Sender<()>>,
    ) {
        let mut next_check = Instant::now();
        let done = loop {
            let connected = self.is_connected();
            tokio::select! {
                done = stop.recv() => break done,
                _ = tokio::time::sleep_until(next_check) => {
                    if connected {
                        self.check().await;
                    } else {
                        tokio::select! {
                            done = stop.recv() => break done,
                            _ = self.connect() => {}
                        }
                    }
                    next_check = Instant::now() + CHECK_INTERVAL;
                }
                request = rx.recv() => {
                    let Some(request) = request else { break None };
                    self.process(request).await;
                    if connected && !self.is_connected() {
                        next_check = Instant::now() + CHECK_INTERVAL;
                    }
                }
            }
        };

        self.disconnect().await;
        if let Some(done) = done {
            let _ = done.send(());
        }
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    async fn connect(&mut self) {
        info!("Attempting to connect to PLC");
        match guard(self.driver.connect()).await {
            Ok(()) => {
                info!("PLC connection established");
                self.connected.store(true, Ordering::Relaxed);
            }
            Err(e) => {
                error!("PLC connection failed: {} (will retry in 3 seconds)", e);
                self.disconnect().await;
            }
        }
    }

    async fn disconnect(&mut self) {
        self.connected.store(false, Ordering::Relaxed);
        let disconnect = async {
            self.driver.disconnect().await;
            Ok(())
        };
        if let Err(e) = guard(disconnect).await {
            error!("PLC disconnect failed: {}", e);
        }
    }

    async fn check(&mut self) {
        if let Err(e) = guard(self.driver.keep_alive()).await {
            warn!("PLC connection lost: {}", e);
            self.disconnect().await;
        }
    }

    async fn process(&mut self, PlcRequest { device, operation }: PlcRequest) {
        if operation.is_abandoned() {
            warn!("Skipping abandoned request: device={}", device);
            return;
        }

        let d = &device;
        match operation {
            Operation::ReadWords(count, tx) => {
                let result = guard(self.driver.read_words(d, count)).await;
                self.finish("read", d, result, tx).await
            }
            Operation::WriteWords(values, tx) => {
                let result = guard(self.driver.write_words(d, &values)).await;
                self.finish("write", d, result, tx).await
            }
            Operation::ReadBits(count, tx) => {
                let result = guard(self.driver.read_bits(d, count)).await;
                self.finish("read_bits", d, result, tx).await
            }
            Operation::WriteBits(values, tx) => {
                let result = guard(self.driver.write_bits(d, &values)).await;
                self.finish("write_bits", d, result, tx).await
            }
            Operation::ReadDwords(count, tx) => {
                let result = guard(self.driver.read_dwords(d, count)).await;
                self.finish("read_dword", d, result, tx).await
            }
            Operation::WriteDwords(values, tx) => {
                let result = guard(self.driver.write_dwords(d, &values)).await;
                self.finish("write_dword", d, result, tx).await
            }
            Operation::ReadString(count, tx) => {
                let result = guard(self.driver.read_string(d, count)).await;
                self.finish("read_string", d, result, tx).await
            }
            Operation::ReadClock(fields, tx) => {
                let result = guard(self.driver.read_clock(&fields)).await;
                self.finish("read_clock", d, result, tx).await
            }
            Operation::Custom(request, tx) => {
                let result = guard(self.driver.custom(request)).await;
                self.finish("custom", d, result, tx).await
            }
        }
    }

    async fn finish<T>(&mut self, op: &str, device: &str, result: Result<T>, tx: Responder<T>) {
        if let Err(ref e) = result {
            error!("PLC {} error: device={}, error={}", op, device, e);
            if matches!(
                e,
                Error::Connection(_)
                    | Error::PlcCommunication(_)
                    | Error::Timeout(_)
                    | Error::Internal(_)
            ) {
                warn!("Connection error during {}, marking PLC as disconnected", op);
                self.disconnect().await;
            }
        }
        let _ = tx.send(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<&'static str>>>;

    struct Fake {
        log: Log,
        alive: Arc<AtomicBool>,
        hang_on_connect: bool,
        crash_on_disconnect: bool,
    }

    #[async_trait]
    impl PlcDriver for Fake {
        async fn connect(&mut self) -> Result<()> {
            if self.hang_on_connect {
                std::future::pending::<()>().await;
            }
            self.log.lock().unwrap().push("connect");
            Ok(())
        }
        async fn disconnect(&mut self) {
            self.log.lock().unwrap().push("disconnect");
            if self.crash_on_disconnect {
                panic!("bug in disconnect");
            }
        }
        async fn keep_alive(&mut self) -> Result<()> {
            match self.alive.load(Ordering::Relaxed) {
                true => Ok(()),
                false => Err(Error::Timeout("no response".to_string())),
            }
        }
        async fn read_words(&mut self, device: &str, _: usize) -> Result<Vec<u16>> {
            match device {
                "timeout" => Err(Error::Timeout("no response".to_string())),
                "rejected" => Err(Error::PlcResponse("bad address".to_string())),
                "bug" => panic!("bug in {}", device),
                _ => Ok(vec![device.len() as u16, 99]),
            }
        }
        async fn write_words(&mut self, _: &str, _: &[u16]) -> Result<()> {
            Ok(())
        }
        async fn read_bits(&mut self, _: &str, _: usize) -> Result<Vec<bool>> {
            Ok(vec![])
        }
        async fn write_bits(&mut self, _: &str, _: &[bool]) -> Result<()> {
            Ok(())
        }
        async fn read_string(&mut self, _: &str, _: usize) -> Result<String> {
            Ok(String::new())
        }
    }

    fn start(hang_on_connect: bool) -> (PlcQueue, Log, Arc<AtomicBool>) {
        start_with(hang_on_connect, false)
    }

    fn start_with(hang_on_connect: bool, crash_on_disconnect: bool) -> (PlcQueue, Log, Arc<AtomicBool>) {
        let (log, alive) = (Log::default(), Arc::new(AtomicBool::new(true)));
        let driver = Fake { log: log.clone(), alive: alive.clone(), hang_on_connect, crash_on_disconnect };
        (PlcQueue::start(Box::new(driver), None), log, alive)
    }

    async fn request<T>(queue: &PlcQueue, device: &str, op: impl FnOnce(Responder<T>) -> Operation) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        queue.try_send(PlcRequest { device: device.to_string(), operation: op(tx) })?;
        rx.await.unwrap()
    }

    async fn wait(queue: &PlcQueue, connected: bool) {
        while queue.is_connected() != connected {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reconnects_after_timeout_but_not_after_rejection() {
        let (queue, log, alive) = start(false);
        wait(&queue, true).await;
        assert!(request(&queue, "rejected", |tx| Operation::ReadWords(1, tx)).await.is_err());
        assert!(queue.is_connected());
        assert!(request(&queue, "timeout", |tx| Operation::ReadWords(1, tx)).await.is_err());
        assert!(!queue.is_connected());
        wait(&queue, true).await;

        alive.store(false, Ordering::Relaxed);
        wait(&queue, false).await;
        assert_eq!(*log.lock().unwrap(), ["connect", "disconnect", "connect", "disconnect"]);
    }

    #[tokio::test(start_paused = true)]
    async fn reconnects_after_driver_crash() {
        for crash_on_disconnect in [false, true] {
            let (queue, log, _) = start_with(false, crash_on_disconnect);
            wait(&queue, true).await;
            for _ in 0..2 {
                let error = request(&queue, "bug", |tx| Operation::ReadWords(1, tx)).await.unwrap_err();
                assert!(matches!(&error, Error::Internal(reason) if reason.contains("bug in bug")), "{error}");
                assert!(!queue.is_connected());
                wait(&queue, true).await;
                assert_eq!(request(&queue, "ok", |tx| Operation::ReadWords(1, tx)).await.unwrap(), [2, 99]);
            }
            assert_eq!(*log.lock().unwrap(), ["connect", "disconnect", "connect", "disconnect", "connect"]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_disconnects_and_rejects_new_requests() {
        let (queue, log, _) = start(false);
        wait(&queue, true).await;
        queue.shutdown().await;
        assert_eq!(*log.lock().unwrap(), ["connect", "disconnect"]);
        assert!(!queue.is_connected());
        let (tx, _rx) = oneshot::channel();
        let operation = Operation::ReadWords(1, tx);
        assert!(queue.try_send(PlcRequest { device: String::new(), operation }).is_err());
        queue.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_does_not_wait_for_a_hanging_connect() {
        let (queue, log, _) = start(true);
        tokio::time::sleep(Duration::from_millis(100)).await;
        queue.shutdown().await;
        assert_eq!(*log.lock().unwrap(), ["disconnect"]);
    }

    #[tokio::test]
    async fn default_clock_and_custom() {
        let (queue, ..) = start(false);
        let fields = vec![("a".to_string(), 1), ("bbb".to_string(), 2)];
        let clock = request(&queue, "", |tx| Operation::ReadClock(fields, tx)).await.unwrap();
        assert_eq!(clock, [1, 3]);
        let custom = request(&queue, "", |tx| Operation::Custom(Box::new(1), tx)).await;
        assert!(matches!(custom, Err(Error::InvalidRequest(_))));
    }
}
