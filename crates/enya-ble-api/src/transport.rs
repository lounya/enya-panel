use crate::types::{
    BleError, BleEvent, CharacteristicId, CharacteristicInfo, DeviceId, ScanFilter, WriteMode,
    WriteOutcome,
};
use async_trait::async_trait;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

#[async_trait]
pub trait BleTransport: Send + Sync {
    async fn scan(&self, filter: ScanFilter) -> Result<(), BleError>;
    async fn stop_scan(&self) -> Result<(), BleError>;
    async fn connect(&self, id: &DeviceId) -> Result<(), BleError>;
    async fn disconnect(&self, id: &DeviceId) -> Result<(), BleError>;
    async fn discover(&self, id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError>;
    async fn subscribe(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
    ) -> Result<(), BleError>;
    async fn write_chunk(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
        bytes: &[u8],
        mode: WriteMode,
    ) -> Result<WriteOutcome, BleError>;
    fn events(&self) -> broadcast::Receiver<BleEvent>;
}

const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy)]
pub struct TransportTimeouts {
    pub connect: Duration,
    pub discover: Duration,
    pub subscribe: Duration,
}

pub struct TimeoutTransport {
    inner: Arc<dyn BleTransport>,
    timeouts: TransportTimeouts,
}

impl TimeoutTransport {
    pub fn new(inner: Arc<dyn BleTransport>, timeouts: TransportTimeouts) -> Self {
        Self { inner, timeouts }
    }

    async fn disconnect_after_timeout(&self, id: &DeviceId) {
        let _ = tokio::time::timeout(DISCONNECT_TIMEOUT, self.inner.disconnect(id)).await;
    }
}

#[async_trait]
impl BleTransport for TimeoutTransport {
    async fn scan(&self, filter: ScanFilter) -> Result<(), BleError> {
        self.inner.scan(filter).await
    }

    async fn stop_scan(&self) -> Result<(), BleError> {
        self.inner.stop_scan().await
    }

    async fn connect(&self, id: &DeviceId) -> Result<(), BleError> {
        match tokio::time::timeout(self.timeouts.connect, self.inner.connect(id)).await {
            Ok(result) => result,
            Err(_) => {
                self.disconnect_after_timeout(id).await;
                Err(BleError::Timeout {
                    operation: "connect",
                })
            }
        }
    }

    async fn disconnect(&self, id: &DeviceId) -> Result<(), BleError> {
        self.inner.disconnect(id).await
    }

    async fn discover(&self, id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
        match tokio::time::timeout(self.timeouts.discover, self.inner.discover(id)).await {
            Ok(result) => result,
            Err(_) => {
                self.disconnect_after_timeout(id).await;
                Err(BleError::Timeout {
                    operation: "discover",
                })
            }
        }
    }

    async fn subscribe(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
    ) -> Result<(), BleError> {
        match tokio::time::timeout(
            self.timeouts.subscribe,
            self.inner.subscribe(id, characteristic),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => {
                self.disconnect_after_timeout(id).await;
                Err(BleError::Timeout {
                    operation: "subscribe",
                })
            }
        }
    }

    async fn write_chunk(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
        bytes: &[u8],
        mode: WriteMode,
    ) -> Result<WriteOutcome, BleError> {
        self.inner
            .write_chunk(id, characteristic, bytes, mode)
            .await
    }

    fn events(&self) -> broadcast::Receiver<BleEvent> {
        self.inner.events()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use uuid::Uuid;

    struct HangingTransport {
        disconnects: AtomicUsize,
        events: broadcast::Sender<BleEvent>,
    }

    impl HangingTransport {
        fn new() -> Self {
            let (events, _) = broadcast::channel(16);
            Self {
                disconnects: AtomicUsize::new(0),
                events,
            }
        }
    }

    #[async_trait]
    impl BleTransport for HangingTransport {
        async fn scan(&self, _filter: ScanFilter) -> Result<(), BleError> {
            Ok(())
        }

        async fn stop_scan(&self) -> Result<(), BleError> {
            Ok(())
        }

        async fn connect(&self, _id: &DeviceId) -> Result<(), BleError> {
            std::future::pending().await
        }

        async fn disconnect(&self, _id: &DeviceId) -> Result<(), BleError> {
            self.disconnects.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        async fn discover(&self, _id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
            std::future::pending().await
        }

        async fn subscribe(
            &self,
            _id: &DeviceId,
            _characteristic: CharacteristicId,
        ) -> Result<(), BleError> {
            std::future::pending().await
        }

        async fn write_chunk(
            &self,
            _id: &DeviceId,
            _characteristic: CharacteristicId,
            _bytes: &[u8],
            _mode: WriteMode,
        ) -> Result<WriteOutcome, BleError> {
            Ok(WriteOutcome::Complete)
        }

        fn events(&self) -> broadcast::Receiver<BleEvent> {
            self.events.subscribe()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn connect_times_out_and_disconnects() {
        let inner = Arc::new(HangingTransport::new());
        let transport = TimeoutTransport::new(
            inner.clone(),
            TransportTimeouts {
                connect: Duration::from_secs(1),
                discover: Duration::from_secs(1),
                subscribe: Duration::from_secs(1),
            },
        );
        let error = transport
            .connect(&DeviceId("dev".into()))
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            BleError::Timeout {
                operation: "connect"
            }
        ));
        assert_eq!(inner.disconnects.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn discover_and_subscribe_time_out() {
        let inner = Arc::new(HangingTransport::new());
        let transport = TimeoutTransport::new(
            inner.clone(),
            TransportTimeouts {
                connect: Duration::from_secs(1),
                discover: Duration::from_secs(1),
                subscribe: Duration::from_secs(1),
            },
        );
        let device = DeviceId("dev".into());
        let characteristic =
            CharacteristicId(Uuid::parse_str("0000ab0d-0000-1000-8000-00805f9b34fb").unwrap());

        let error = transport.discover(&device).await.unwrap_err();
        assert!(matches!(
            error,
            BleError::Timeout {
                operation: "discover"
            }
        ));
        assert_eq!(inner.disconnects.load(Ordering::SeqCst), 1);

        let error = transport
            .subscribe(&device, characteristic)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            BleError::Timeout {
                operation: "subscribe"
            }
        ));
        assert_eq!(inner.disconnects.load(Ordering::SeqCst), 2);
    }
}
