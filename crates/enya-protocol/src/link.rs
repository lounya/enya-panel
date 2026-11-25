use crate::frame::{DecodeError, EncodeError, Frame, FrameCodec, RawFrame};
use crate::plan::ResponseMatcher;
use enya_ble_api::chunk::{ChunkError, chunk_frame};
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, DeviceId, WriteMode, WriteOutcome,
};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct LinkConfig {
    pub chunk_size: usize,
    pub write_mode: WriteMode,
    pub write_timeout: Duration,
    pub stale_window: Duration,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            chunk_size: 20,
            write_mode: WriteMode::WithResponse,
            write_timeout: Duration::from_secs(5),
            stale_window: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEvent {
    Frame(RawFrame),
    ProtocolError(DecodeError),
    Disconnected,
}

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("link is busy")]
    Busy,
    #[error("link is quarantined until {until:?}")]
    Quarantined { until: Instant },
    #[error("reconnect required after a partial write")]
    NeedsReconnect,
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
}

impl LinkHandle {
    pub async fn write(
        &self,
        frame: Frame,
        matcher: ResponseMatcher,
        timeout: Duration,
    ) -> Result<RawFrame, LinkError> {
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

    pub async fn reconnect(&self) -> Result<(), LinkError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(LinkCommand::Reconnect { reply })
            .await
            .map_err(|_| LinkError::Shutdown)?;
        response.await.map_err(|_| LinkError::Shutdown)?
    }

    pub async fn shutdown(&self) -> Result<(), LinkError> {
        let (reply, response) = oneshot::channel();
        self.tx
            .send(LinkCommand::Shutdown { reply })
            .await
            .map_err(|_| LinkError::Shutdown)?;
        response.await.map_err(|_| LinkError::Shutdown)
    }
}

enum LinkCommand {
    Write {
        frame: Frame,
        matcher: ResponseMatcher,
        timeout: Duration,
        reply: oneshot::Sender<Result<RawFrame, LinkError>>,
    },
    Reconnect {
        reply: oneshot::Sender<Result<(), LinkError>>,
    },
    Shutdown {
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

struct Pending {
    generation: u64,
    matcher: ResponseMatcher,
    reply: oneshot::Sender<Result<RawFrame, LinkError>>,
    deadline: Instant,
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
    worker_tx: mpsc::Sender<WorkerCommand>,
    worker_events: mpsc::Receiver<WorkerEvent>,
    worker_handle: JoinHandle<()>,
    worker_gone: bool,
    events_tx: broadcast::Sender<LinkEvent>,
    pending: Option<Pending>,
    dirty: bool,
    quarantine_until: Option<Instant>,
    generation: u64,
    worker_busy: bool,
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
            worker_tx,
            worker_events,
            worker_handle,
            worker_gone: false,
            events_tx,
            pending: None,
            dirty: false,
            quarantine_until: None,
            generation: 0,
            worker_busy: false,
        };
        tokio::spawn(task.run(rx));
        (LinkHandle { tx }, events_rx)
    }

    async fn run(mut self, mut rx: mpsc::Receiver<LinkCommand>) {
        loop {
            let deadline = self.pending.as_ref().map(|pending| pending.deadline);
            let timeout = async {
                match deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                command = rx.recv() => match command {
                    Some(command) => if self.on_command(command).await { break; },
                    None => break,
                },
                event = self.transport_events.recv() => match event {
                    Ok(event) => self.on_ble_event(event),
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        self.fail_pending(LinkError::Disconnected);
                        self.dirty = true;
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
                        self.dirty = true;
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
                if self.dirty {
                    let _ = reply.send(Err(LinkError::NeedsReconnect));
                    return false;
                }
                if self.pending.is_some() || self.worker_busy || self.worker_gone {
                    let _ = reply.send(Err(LinkError::Busy));
                    return false;
                }
                if let Some(until) = self.quarantine_until
                    && Instant::now() < until
                {
                    let _ = reply.send(Err(LinkError::Quarantined { until }));
                    return false;
                }
                let bytes = match self.codec.encode(&frame) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        let _ = reply.send(Err(LinkError::Encode(error)));
                        return false;
                    }
                };
                let chunks = match chunk_frame(&bytes, self.config.chunk_size) {
                    Ok(chunks) => chunks.into_iter().map(Vec::from).collect(),
                    Err(error) => {
                        let _ = reply.send(Err(LinkError::Chunk(error)));
                        return false;
                    }
                };
                self.generation += 1;
                self.pending = Some(Pending {
                    generation: self.generation,
                    matcher,
                    reply,
                    deadline: Instant::now() + timeout,
                    chunks,
                });
                self.send_next_chunk();
                false
            }
            LinkCommand::Reconnect { reply } => {
                self.fail_pending(LinkError::Disconnected);
                self.worker_handle.abort();
                let result = self.reconnect().await;
                if result.is_ok() {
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
                }
                let _ = reply.send(result);
                false
            }
            LinkCommand::Shutdown { reply } => {
                self.fail_pending(LinkError::Shutdown);
                self.worker_handle.abort();
                let _ = reply.send(());
                true
            }
        }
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
                self.dirty = true;
            }
            return;
        };
        if generation != pending.generation {
            if !matches!(&result, Ok(WriteOutcome::Complete)) {
                self.dirty = true;
            }
            return;
        }
        match result {
            Ok(WriteOutcome::Complete) => {
                let has_more = !pending.chunks.is_empty();
                if has_more {
                    self.send_next_chunk();
                }
            }
            Ok(WriteOutcome::Partial { .. }) => {
                self.fail_dirty(LinkError::NeedsReconnect);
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
                                self.map.correlate(&pending.matcher, &frame)
                                    == crate::command_map::Correlation::Match
                            });
                            if matched {
                                let pending = self.pending.take().expect("checked above");
                                let _ = pending.reply.send(Ok(frame));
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
                self.dirty = true;
                let _ = self.events_tx.send(LinkEvent::Disconnected);
            }
            BleEvent::Scan(_) => {}
        }
    }

    fn on_timeout(&mut self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.codec.reset();
        self.quarantine_until = Some(Instant::now() + self.config.stale_window);
        let _ = pending.reply.send(Err(LinkError::ResponseTimeout));
    }

    fn fail_pending(&mut self, error: LinkError) {
        if let Some(pending) = self.pending.take() {
            let _ = pending.reply.send(Err(error));
        }
    }

    fn fail_dirty(&mut self, error: LinkError) {
        if let Some(pending) = self.pending.take() {
            self.codec.reset();
            self.dirty = true;
            let _ = pending.reply.send(Err(error));
        }
    }

    async fn reconnect(&mut self) -> Result<(), LinkError> {
        self.transport
            .connect(&self.device)
            .await
            .map_err(LinkError::Transport)?;
        self.transport
            .discover(&self.device)
            .await
            .map_err(LinkError::Transport)?;
        self.transport
            .subscribe(&self.device, self.notify_characteristic)
            .await
            .map_err(LinkError::Transport)?;
        Ok(())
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
