use crate::types::{
    BleError, BleEvent, CharacteristicId, CharacteristicInfo, DeviceId, ScanFilter, WriteMode,
    WriteOutcome,
};
use async_trait::async_trait;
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
