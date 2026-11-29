use crate::frame::{DecodeError, EncodeError, Frame, FrameCodec, RawFrame};
use crate::plan::ResponseMatcher;
use enya_ble_api::chunk::{ChunkError, chunk_frame};
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, DeviceId, WriteMode, WriteOutcome,
};
#[cfg(any(test, debug_assertions))]
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
#[cfg(any(test, debug_assertions))]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{Notify, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct LinkConfig {
    pub chunk_size: usize,
    pub write_mode: WriteMode,
    pub write_timeout: Duration,
    pub stale_window: Duration,
}

pub const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            chunk_size: 20,
            write_mode: WriteMode::WithResponse,
            write_timeout: DEFAULT_WRITE_TIMEOUT,
            stale_window: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEvent {
    Frame(RawFrame),
    ProtocolError(DecodeError),
    Disconnected,
    NeedsResync,
    Reconnected,
}

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("link is busy")]
    Busy,
    #[error("link is quarantined until {until:?}")]
    Quarantined { until: Instant },
    #[error("reconnect required after a partial write")]
    NeedsReconnect,
    #[error("notification lost; frame may have been sent")]
    Gap,
    #[error("partial write; frame may have been sent")]
    PartialWrite,
    #[error("response timed out")]
    ResponseTimeout,
    #[error("disconnected")]
    Disconnected,
    #[error("encode failed: {0}")]
    Encode(#[from] EncodeError),
    #[error("chunking failed: {0}")]
    Chunk(#[from] ChunkError),
    #[error("transport failed: {0}")]
    Transport(#[from] BleError),
    #[error("link task is gone")]
    Shutdown,
}

#[derive(Clone)]
pub struct LinkHandle {
    tx: mpsc::Sender<LinkCommand>,
    shutdown: Arc<AtomicBool>,
    shutdown_notify: Arc<Notify>,
    #[cfg(any(test, debug_assertions))]
    events_tx: Arc<broadcast::Sender<LinkEvent>>,
    #[cfg(any(test, debug_assertions))]
    test_failures: Arc<Mutex<TestFailures>>,
}

impl LinkHandle {
    pub async fn write(
        &self,
        frame: Frame,
        matcher: ResponseMatcher,
        timeout: Duration,
    ) -> Result<RawFrame, LinkError> {
        if self.shutdown.load(Ordering::SeqCst) {
            return Err(LinkError::Shutdown);
        }
        let (reply, response) = oneshot::channel();
        self.tx
            .send(LinkCommand::Write {
                frame,
                matcher,
                timeout,
                reply,
            })
            .await
            .map_err(|_| LinkError::Shutdown)?;
        response.await.map_err(|_| LinkError::Shutdown)?
    }

    pub async fn write_only(
        &self,
        frame: Frame,
        timeout: Duration,
    ) -> Result<WriteOutcome, LinkError> {
        if self.shutdown.load(Ordering::SeqCst) {
            return Err(LinkError::Shutdown);
        }
        let (reply, response) = oneshot::channel();
        self.tx
            .send(LinkCommand::WriteOnly {
                frame,
                timeout,
                reply,
            })
            .await
            .map_err(|_| LinkError::Shutdown)?;
        response.await.map_err(|_| LinkError::Shutdown)?
    }

    pub async fn reconnect(&self) -> Result<(), LinkError> {
        if self.shutdown.load(Ordering::SeqCst) {
            return Err(LinkError::Shutdown);
        }
        let (reply, response) = oneshot::channel();
        self.tx
            .send(LinkCommand::Reconnect { reply })
            .await
            .map_err(|_| LinkError::Shutdown)?;
        response.await.map_err(|_| LinkError::Shutdown)?
    }

    pub async fn shutdown(&self) -> Result<(), LinkError> {
        self.shutdown.store(true, Ordering::SeqCst);
        self.shutdown_notify.notify_one();
        let (reply, response) = oneshot::channel();
        self.tx
            .send(LinkCommand::Shutdown { reply })
            .await
            .map_err(|_| LinkError::Shutdown)?;
        response.await.map_err(|_| LinkError::Shutdown)
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_emit(&self, event: LinkEvent) {
        let _ = self.events_tx.send(event);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_fail_next(&self, error: LinkError) {
        self.test_failures.lock().unwrap().next = Some(error);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_fail_on_call(&self, n: usize, error: LinkError) {
        let mut failures = self.test_failures.lock().unwrap();
        failures.writes = 0;
        failures.on_call = Some((n, error));
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_fail_on_opcode(&self, opcode: u16, error: LinkError) {
        self.test_failures
            .lock()
            .unwrap()
            .on_opcode
            .entry(opcode)
            .or_default()
            .push_back(error);
    }

    #[cfg(any(test, debug_assertions))]
    pub async fn test_stop_worker(&self) {
        let (reply, response) = oneshot::channel();
        let _ = self.tx.send(LinkCommand::TestStopWorker { reply }).await;
        let _ = response.await;
    }

    #[cfg(any(test, debug_assertions))]
    pub async fn test_worker_error(&self) {
        let (reply, response) = oneshot::channel();
        let _ = self.tx.send(LinkCommand::TestWorkerError { reply }).await;
        let _ = response.await;
    }
}

#[cfg(any(test, debug_assertions))]
#[derive(Default)]
struct TestFailures {
    next: Option<LinkError>,
    on_call: Option<(usize, LinkError)>,
    on_opcode: HashMap<u16, VecDeque<LinkError>>,
    writes: usize,
}

enum LinkCommand {
    Write {
        frame: Frame,
        matcher: ResponseMatcher,
        timeout: Duration,
        reply: oneshot::Sender<Result<RawFrame, LinkError>>,
    },
    WriteOnly {
        frame: Frame,
        timeout: Duration,
        reply: oneshot::Sender<Result<WriteOutcome, LinkError>>,
    },
    Reconnect {
        reply: oneshot::Sender<Result<(), LinkError>>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
    #[cfg(any(test, debug_assertions))]
    TestStopWorker {
        reply: oneshot::Sender<()>,
    },
    #[cfg(any(test, debug_assertions))]
    TestWorkerError {
        reply: oneshot::Sender<()>,
    },
}

enum WorkerCommand {
    Write {
        generation: u64,
        bytes: Vec<u8>,
        mode: WriteMode,
    },
}

enum WorkerEvent {
    Written {
        generation: u64,
        result: Result<WriteOutcome, BleError>,
    },
}

enum PendingReply {
    Response(oneshot::Sender<Result<RawFrame, LinkError>>),
    WriteOnly(oneshot::Sender<Result<WriteOutcome, LinkError>>),
}

impl PendingReply {
    fn fail(self, error: LinkError) {
        match self {
            Self::Response(reply) => {
                let _ = reply.send(Err(error));
            }
            Self::WriteOnly(reply) => {
                let _ = reply.send(Err(error));
            }
        }
    }

    fn respond(self, frame: RawFrame) {
        if let Self::Response(reply) = self {
            let _ = reply.send(Ok(frame));
        }
    }

    fn complete_write_only(self) {
        if let Self::WriteOnly(reply) = self {
            let _ = reply.send(Ok(WriteOutcome::Complete));
        }
    }

    fn is_closed(&self) -> bool {
        match self {
            Self::Response(reply) => reply.is_closed(),
            Self::WriteOnly(reply) => reply.is_closed(),
        }
    }
}

struct Pending {
    generation: u64,
    matcher: Option<ResponseMatcher>,
    reply: PendingReply,
    deadline: Option<Instant>,
    chunks: VecDeque<Vec<u8>>,
}

pub struct LinkTask {
    transport: Arc<dyn BleTransport>,
    device: DeviceId,
    write_characteristic: CharacteristicId,
    notify_characteristic: CharacteristicId,
    codec: Box<dyn FrameCodec>,
    map: Arc<dyn crate::command_map::CommandMap>,
    config: LinkConfig,
    transport_events: broadcast::Receiver<BleEvent>,
    transport_gone: bool,
    worker_tx: mpsc::Sender<WorkerCommand>,
    worker_events: mpsc::Receiver<WorkerEvent>,
    worker_handle: JoinHandle<()>,
    worker_gone: bool,
    events_tx: Arc<broadcast::Sender<LinkEvent>>,
    pending: Option<Pending>,
    dirty: bool,
    quarantine_until: Option<Instant>,
    generation: u64,
    worker_busy: bool,
    shutdown: Arc<AtomicBool>,
    shutdown_notify: Arc<Notify>,
    #[cfg(any(test, debug_assertions))]
    test_failures: Arc<Mutex<TestFailures>>,
}

impl LinkTask {
    pub fn spawn(
        transport: Arc<dyn BleTransport>,
        device: DeviceId,
        write_characteristic: CharacteristicId,
        notify_characteristic: CharacteristicId,
        codec: Box<dyn FrameCodec>,
        map: Arc<dyn crate::command_map::CommandMap>,
        config: LinkConfig,
    ) -> (LinkHandle, broadcast::Receiver<LinkEvent>) {
        let (tx, rx) = mpsc::channel(8);
        let (events_tx, events_rx) = broadcast::channel(64);
        let events_tx = Arc::new(events_tx);
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_notify = Arc::new(Notify::new());
        #[cfg(any(test, debug_assertions))]
        let test_failures = Arc::new(Mutex::new(TestFailures::default()));
        let transport_events = transport.events();
        let (worker_tx, worker_events, worker_handle) = spawn_worker(
            transport.clone(),
            device.clone(),
            write_characteristic,
            config.write_timeout,
        );
        let task = Self {
            transport,
            device,
            write_characteristic,
            notify_characteristic,
            codec,
            map,
            config,
            transport_events,
            transport_gone: false,
            worker_tx,
            worker_events,
            worker_handle,
            worker_gone: false,
            events_tx: events_tx.clone(),
            pending: None,
            dirty: false,
            quarantine_until: None,
            generation: 0,
            worker_busy: false,
            shutdown: shutdown.clone(),
            shutdown_notify: shutdown_notify.clone(),
            #[cfg(any(test, debug_assertions))]
            test_failures: test_failures.clone(),
        };
        tokio::spawn(task.run(rx));
        (
            LinkHandle {
                tx,
                shutdown,
                shutdown_notify,
                #[cfg(any(test, debug_assertions))]
                events_tx,
                #[cfg(any(test, debug_assertions))]
                test_failures,
            },
            events_rx,
        )
    }

    async fn run(mut self, mut rx: mpsc::Receiver<LinkCommand>) {
        loop {
            let deadline = self.pending.as_ref().and_then(|pending| pending.deadline);
            let timeout = async {
                match deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                command = rx.recv() => match command {
                    Some(command) => if self.on_command(command).await { break; },
                    None => {
                        self.shutdown.store(true, Ordering::SeqCst);
                        self.shutdown_notify.notify_one();
                        self.worker_handle.abort();
                        let _ = tokio::time::timeout(
                            Duration::from_secs(2),
                            self.transport.disconnect(&self.device),
                        )
                        .await;
                        break;
                    }
                },
                event = self.transport_events.recv(), if !self.transport_gone => match event {
                    Ok(event) => self.on_ble_event(event),
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        self.codec.reset();
                        self.fail_pending(LinkError::Gap);
                        self.mark_dirty();
                        self.drain_transport_events();
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        self.transport_gone = true;
                        self.fail_pending(LinkError::Disconnected);
                        self.mark_dirty();
                    }
                },
                event = self.worker_events.recv(), if !self.worker_gone => match event {
                    Some(event) => self.on_worker_event(event),
                    None => {
                        self.worker_gone = true;
                        self.worker_busy = false;
                        self.fail_pending(LinkError::Transport(BleError::Transport(
                            "write worker stopped".into(),
                        )));
                        // A worker that dies during cleanup must not resurrect
                        // a resync for a link that is already shutting down.
                        if !self.shutdown.load(Ordering::SeqCst) {
                            self.mark_dirty();
                        }
                    }
                },
                _ = timeout => self.on_timeout(),
            }
        }
    }

    async fn on_command(&mut self, command: LinkCommand) -> bool {
        match command {
            LinkCommand::Write {
                frame,
                matcher,
                timeout,
                reply,
            } => {
                self.begin_write(
                    frame,
                    Some(matcher),
                    Some(Instant::now() + timeout),
                    PendingReply::Response(reply),
                );
                false
            }
            LinkCommand::WriteOnly {
                frame,
                timeout: _timeout,
                reply,
            } => {
                // No response deadline: the worker's write timeout is the only
                // bound, and the caller-supplied timeout is not used.
                self.begin_write(frame, None, None, PendingReply::WriteOnly(reply));
                false
            }
            LinkCommand::Reconnect { reply } => {
                if self.shutdown.load(Ordering::SeqCst) {
                    self.fail_pending(LinkError::Shutdown);
                    let _ = reply.send(Err(LinkError::Shutdown));
                    return false;
                }
                self.fail_pending(LinkError::Disconnected);
                self.worker_handle.abort();
                let result = self.reconnect().await;
                if result.is_ok() {
                    // The flag can be set between the final subscribe and this
                    // check; never hand back a live link after shutdown.
                    if self.shutdown.load(Ordering::SeqCst) {
                        let _ = tokio::time::timeout(
                            Duration::from_secs(2),
                            self.transport.disconnect(&self.device),
                        )
                        .await;
                        let _ = reply.send(Err(LinkError::Shutdown));
                        return false;
                    }
                    let (worker_tx, worker_events, worker_handle) = spawn_worker(
                        self.transport.clone(),
                        self.device.clone(),
                        self.write_characteristic,
                        self.config.write_timeout,
                    );
                    self.worker_tx = worker_tx;
                    self.worker_events = worker_events;
                    self.worker_handle = worker_handle;
                    self.worker_gone = false;
                    self.worker_busy = false;
                    self.dirty = false;
                    self.quarantine_until = None;
                    self.codec.reset();
                    let _ = self.events_tx.send(LinkEvent::Reconnected);
                }
                let _ = reply.send(result);
                false
            }
            LinkCommand::Shutdown { reply } => {
                self.shutdown.store(true, Ordering::SeqCst);
                self.shutdown_notify.notify_one();
                self.fail_pending(LinkError::Shutdown);
                self.worker_handle.abort();
                let _ = reply.send(());
                true
            }
            #[cfg(any(test, debug_assertions))]
            LinkCommand::TestStopWorker { reply } => {
                self.worker_handle.abort();
                let _ = reply.send(());
                false
            }
            #[cfg(any(test, debug_assertions))]
            LinkCommand::TestWorkerError { reply } => {
                self.on_worker_event(WorkerEvent::Written {
                    generation: 0,
                    result: Err(BleError::Transport("test".into())),
                });
                let _ = reply.send(());
                false
            }
        }
    }

    fn begin_write(
        &mut self,
        frame: Frame,
        matcher: Option<ResponseMatcher>,
        deadline: Option<Instant>,
        reply: PendingReply,
    ) {
        if self.shutdown.load(Ordering::SeqCst) {
            reply.fail(LinkError::Shutdown);
            return;
        }
        if self.dirty {
            reply.fail(LinkError::NeedsReconnect);
            return;
        }
        // A canceled caller left this pending behind. Keep it while a chunk is
        // queued or in flight: dropping it now would let the late response match
        // the next request or leak as an unsolicited frame.
        let stale = self.pending.as_ref().is_some_and(|pending| {
            pending.reply.is_closed() && pending.chunks.is_empty() && !self.worker_busy
        });
        if stale {
            self.pending = None;
            self.codec.reset();
        }
        if self.pending.is_some() || self.worker_busy || self.worker_gone {
            reply.fail(LinkError::Busy);
            return;
        }
        if let Some(until) = self.quarantine_until
            && Instant::now() < until
        {
            reply.fail(LinkError::Quarantined { until });
            return;
        }
        #[cfg(any(test, debug_assertions))]
        {
            if let Some(error) = self.take_test_failure(frame.opcode) {
                reply.fail(error);
                return;
            }
        }
        let bytes = match self.codec.encode(&frame) {
            Ok(bytes) => bytes,
            Err(error) => {
                reply.fail(LinkError::Encode(error));
                return;
            }
        };
        let chunks = match chunk_frame(&bytes, self.config.chunk_size) {
            Ok(chunks) => chunks.into_iter().map(Vec::from).collect(),
            Err(error) => {
                reply.fail(LinkError::Chunk(error));
                return;
            }
        };
        self.generation += 1;
        self.pending = Some(Pending {
            generation: self.generation,
            matcher,
            reply,
            deadline,
            chunks,
        });
        self.send_next_chunk();
    }

    fn send_next_chunk(&mut self) {
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        let Some(chunk) = pending.chunks.pop_front() else {
            return;
        };
        let generation = pending.generation;
        self.worker_busy = true;
        let sent = self
            .worker_tx
            .try_send(WorkerCommand::Write {
                generation,
                bytes: chunk,
                mode: self.config.write_mode,
            })
            .is_ok();
        if !sent {
            self.fail_pending(LinkError::Shutdown);
        }
    }

    fn on_worker_event(&mut self, event: WorkerEvent) {
        self.worker_busy = false;
        let WorkerEvent::Written { generation, result } = event;
        let Some(pending) = self.pending.as_ref() else {
            if !matches!(&result, Ok(WriteOutcome::Complete)) {
                self.mark_dirty();
            }
            return;
        };
        if generation != pending.generation {
            if !matches!(&result, Ok(WriteOutcome::Complete)) {
                self.mark_dirty();
            }
            return;
        }
        match result {
            Ok(WriteOutcome::Complete) => {
                let has_more = !pending.chunks.is_empty();
                let write_only = pending.matcher.is_none();
                if has_more {
                    self.send_next_chunk();
                } else if write_only {
                    let pending = self.pending.take().expect("checked above");
                    pending.reply.complete_write_only();
                }
            }
            Ok(WriteOutcome::Partial { .. }) => {
                self.fail_dirty(LinkError::PartialWrite);
            }
            Err(error) => {
                self.fail_dirty(LinkError::Transport(error));
            }
        }
    }

    fn on_ble_event(&mut self, event: BleEvent) {
        match event {
            BleEvent::Notification {
                characteristic,
                bytes,
                ..
            } => {
                if characteristic != self.notify_characteristic {
                    return;
                }
                match self.codec.decode(&bytes) {
                    Ok(frames) => {
                        for frame in frames {
                            let matched = self.pending.as_ref().is_some_and(|pending| {
                                pending.matcher.as_ref().is_some_and(|matcher| {
                                    self.map.correlate(matcher, &frame)
                                        == crate::command_map::Correlation::Match
                                })
                            });
                            if matched {
                                let pending = self.pending.take().expect("checked above");
                                pending.reply.respond(frame);
                            } else {
                                let _ = self.events_tx.send(LinkEvent::Frame(frame));
                            }
                        }
                    }
                    Err(error) => {
                        let _ = self.events_tx.send(LinkEvent::ProtocolError(error));
                    }
                }
            }
            BleEvent::Disconnected { .. } => {
                self.fail_pending(LinkError::Disconnected);
                let _ = self.events_tx.send(LinkEvent::Disconnected);
                self.mark_dirty();
                self.drain_transport_events();
            }
            BleEvent::Scan(_) => {}
        }
    }

    fn on_timeout(&mut self) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        if pending.deadline.is_none() {
            return;
        }
        let pending = self.pending.take().expect("checked above");
        self.codec.reset();
        self.quarantine_until = Some(Instant::now() + self.config.stale_window);
        pending.reply.fail(LinkError::ResponseTimeout);
    }

    fn fail_pending(&mut self, error: LinkError) {
        if let Some(pending) = self.pending.take() {
            pending.reply.fail(error);
        }
    }

    fn fail_dirty(&mut self, error: LinkError) {
        if let Some(pending) = self.pending.take() {
            self.codec.reset();
            self.mark_dirty();
            pending.reply.fail(error);
        }
    }

    fn mark_dirty(&mut self) {
        if !self.dirty {
            self.dirty = true;
            let _ = self.events_tx.send(LinkEvent::NeedsResync);
        }
    }

    fn drain_transport_events(&mut self) {
        for _ in 0..256 {
            match self.transport_events.try_recv() {
                Ok(_) => {}
                Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Closed) => {
                    self.transport_gone = true;
                    self.mark_dirty();
                    break;
                }
            }
        }
    }

    #[cfg(any(test, debug_assertions))]
    fn take_test_failure(&self, opcode: u16) -> Option<LinkError> {
        let mut failures = self.test_failures.lock().unwrap();
        failures.writes += 1;
        if let Some(error) = failures.next.take() {
            return Some(error);
        }
        if failures
            .on_call
            .as_ref()
            .is_some_and(|(call, _)| *call == failures.writes)
        {
            return failures.on_call.take().map(|(_, error)| error);
        }
        failures
            .on_opcode
            .get_mut(&opcode)
            .and_then(VecDeque::pop_front)
    }

    async fn reconnect(&mut self) -> Result<(), LinkError> {
        if self.shutdown.load(Ordering::SeqCst) {
            return Err(LinkError::Shutdown);
        }
        let notify = self.shutdown_notify.clone();
        let result = tokio::select! {
            _ = notify.notified() => Err(LinkError::Shutdown),
            result = self.reconnect_steps() => result,
        };
        if matches!(&result, Err(LinkError::Shutdown)) {
            self.shutdown_cleanup().await;
        }
        result
    }

    async fn reconnect_steps(&mut self) -> Result<(), LinkError> {
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            self.transport.disconnect(&self.device),
        )
        .await;

        self.drain_transport_events();
        self.transport_events = self.transport.events();
        self.transport_gone = false;
        self.codec.reset();

        self.transport
            .connect(&self.device)
            .await
            .map_err(LinkError::Transport)?;

        let mut characteristics = self
            .transport
            .discover(&self.device)
            .await
            .map_err(LinkError::Transport)?;
        if characteristics.is_empty() {
            tokio::time::sleep(Duration::from_millis(200)).await;
            characteristics = self
                .transport
                .discover(&self.device)
                .await
                .map_err(LinkError::Transport)?;
            if characteristics.is_empty() {
                return Err(LinkError::Transport(BleError::Transport(
                    "discovery returned no characteristics after reconnect".into(),
                )));
            }
        }

        for characteristic in [self.write_characteristic, self.notify_characteristic] {
            if !characteristics.iter().any(|info| info.id == characteristic) {
                return Err(LinkError::Transport(BleError::Transport(format!(
                    "GATT characteristic {} missing after reconnect; remove the device in the system Bluetooth settings, disconnect, scan and reconnect",
                    characteristic.0
                ))));
            }
        }

        self.transport
            .subscribe(&self.device, self.notify_characteristic)
            .await
            .map_err(LinkError::Transport)?;

        if self.shutdown.load(Ordering::SeqCst) {
            return Err(LinkError::Shutdown);
        }

        self.drain_transport_events();

        if self.shutdown.load(Ordering::SeqCst) {
            return Err(LinkError::Shutdown);
        }

        Ok(())
    }

    async fn shutdown_cleanup(&mut self) {
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            self.transport.disconnect(&self.device),
        )
        .await;
    }
}

fn spawn_worker(
    transport: Arc<dyn BleTransport>,
    device: DeviceId,
    characteristic: CharacteristicId,
    write_timeout: Duration,
) -> (
    mpsc::Sender<WorkerCommand>,
    mpsc::Receiver<WorkerEvent>,
    JoinHandle<()>,
) {
    let (commands_tx, commands_rx) = mpsc::channel(4);
    let (events_tx, events_rx) = mpsc::channel(4);
    let handle = tokio::spawn(write_worker(
        transport,
        device,
        characteristic,
        commands_rx,
        events_tx,
        write_timeout,
    ));
    (commands_tx, events_rx, handle)
}

async fn write_worker(
    transport: Arc<dyn BleTransport>,
    device: DeviceId,
    characteristic: CharacteristicId,
    mut commands: mpsc::Receiver<WorkerCommand>,
    events: mpsc::Sender<WorkerEvent>,
    write_timeout: Duration,
) {
    while let Some(WorkerCommand::Write {
        generation,
        bytes,
        mode,
    }) = commands.recv().await
    {
        let result = tokio::time::timeout(
            write_timeout,
            transport.write_chunk(&device, characteristic, &bytes, mode),
        )
        .await;
        let result = match result {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(BleError::WriteTimeout),
        };
        if events
            .send(WorkerEvent::Written { generation, result })
            .await
            .is_err()
        {
            break;
        }
    }
}
