use btleplug::api::{
    Central, CentralEvent, CharPropFlags, Characteristic, Manager as _, Peripheral as _,
    ScanFilter as BtScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, CharacteristicInfo,
    CharacteristicProperties, DeviceId, ScanEvent, ScanFilter, WriteMode, WriteOutcome,
};
use futures::StreamExt;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, broadcast};
use tokio::task::JoinHandle;
use uuid::Uuid;

#[derive(Default)]
struct State {
    peripherals: HashMap<DeviceId, Peripheral>,
    characteristics: HashMap<(DeviceId, Uuid), Characteristic>,
    notification_tasks: HashMap<(DeviceId, CharacteristicId), JoinHandle<()>>,
    disconnect_tasks: HashMap<DeviceId, JoinHandle<()>>,
    scan_task: Option<JoinHandle<()>>,
}

pub struct BtleplugTransport {
    _manager: Manager,
    adapter: Adapter,
    state: Arc<Mutex<State>>,
    events: broadcast::Sender<BleEvent>,
}

impl BtleplugTransport {
    pub async fn new() -> Result<Self, BleError> {
        let manager = Manager::new()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let adapter = manager
            .adapters()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?
            .into_iter()
            .next()
            .ok_or(BleError::AdapterUnavailable)?;
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            _manager: manager,
            adapter,
            state: Arc::new(Mutex::new(State::default())),
            events,
        })
    }

    async fn peripheral(&self, id: &DeviceId) -> Result<Peripheral, BleError> {
        let cached = self.state.lock().await.peripherals.get(id).cloned();
        if let Some(peripheral) = cached {
            return Ok(peripheral);
        }
        let peripherals = self
            .adapter
            .peripherals()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let found = peripherals
            .into_iter()
            .find(|peripheral| peripheral.id().to_string() == id.0);
        if let Some(peripheral) = found {
            self.state
                .lock()
                .await
                .peripherals
                .insert(id.clone(), peripheral.clone());
            return Ok(peripheral);
        }
        Err(BleError::DeviceNotFound(id.clone()))
    }

    async fn clear_device(&self, id: &DeviceId) {
        let mut state = self.state.lock().await;
        state.notification_tasks.retain(|(device, _), task| {
            if device == id {
                task.abort();
                false
            } else {
                true
            }
        });
        if let Some(task) = state.disconnect_tasks.remove(id) {
            task.abort();
        }
        clear_device_cache(&mut state.characteristics, |(device, _)| device == id);
        state.peripherals.remove(id);
    }

    async fn characteristic(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
    ) -> Result<Characteristic, BleError> {
        self.state
            .lock()
            .await
            .characteristics
            .get(&(id.clone(), characteristic.0))
            .cloned()
            .ok_or(BleError::CharacteristicNotFound(characteristic))
    }
}

fn cache_peripheral<T>(cache: &mut HashMap<DeviceId, T>, device: DeviceId, fresh: T) {
    cache.entry(device).or_insert(fresh);
}

fn clear_device_cache<K: Eq + std::hash::Hash, V>(
    map: &mut HashMap<K, V>,
    mut belongs_to_device: impl FnMut(&K) -> bool,
) {
    map.retain(|key, _| !belongs_to_device(key));
}

async fn emit_scan_event(
    adapter: &Adapter,
    state: &Mutex<State>,
    events: &broadcast::Sender<BleEvent>,
    name_prefix: &Option<String>,
    id: PeripheralId,
    discovered: bool,
) {
    let Ok(peripheral) = adapter.peripheral(&id).await else {
        return;
    };
    let properties = peripheral.properties().await.ok().flatten();
    let name = properties
        .as_ref()
        .and_then(|value| value.local_name.clone());
    let matches_prefix = match name_prefix {
        Some(prefix) => name
            .as_deref()
            .is_some_and(|candidate| candidate.starts_with(prefix)),
        None => true,
    };
    if !matches_prefix {
        return;
    }
    let rssi = properties.as_ref().and_then(|value| value.rssi);
    let device = DeviceId(id.to_string());
    // A peripheral's resolved GATT services live on the wrapper instance, so a
    // scan must not swap in a fresh wrapper for a device we already discovered:
    // writes would then resolve against an empty service cache.
    cache_peripheral(
        &mut state.lock().await.peripherals,
        device.clone(),
        peripheral,
    );
    let event = if discovered {
        ScanEvent::Discovered {
            id: device,
            name,
            rssi,
        }
    } else {
        ScanEvent::Updated {
            id: device,
            name,
            rssi,
        }
    };
    let _ = events.send(BleEvent::Scan(event));
}

#[async_trait::async_trait]
impl BleTransport for BtleplugTransport {
    async fn scan(&self, filter: ScanFilter) -> Result<(), BleError> {
        let previous = self.state.lock().await.scan_task.take();
        if let Some(task) = previous {
            task.abort();
        }

        // subscribe before start_scan, otherwise cached devices can be announced first
        let mut stream = self
            .adapter
            .events()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let _ = self.adapter.stop_scan().await;
        self.adapter
            .start_scan(BtScanFilter {
                services: filter.service_uuids.clone(),
            })
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;

        let adapter = self.adapter.clone();
        let state = self.state.clone();
        let events = self.events.clone();
        let name_prefix = filter.name_prefix;
        let task = tokio::spawn(async move {
            while let Some(event) = stream.next().await {
                match event {
                    CentralEvent::DeviceDiscovered(id) => {
                        emit_scan_event(&adapter, &state, &events, &name_prefix, id, true).await;
                    }
                    CentralEvent::DeviceUpdated(id) => {
                        emit_scan_event(&adapter, &state, &events, &name_prefix, id, false).await;
                    }
                    CentralEvent::DeviceDisconnected(id) => {
                        let _ = events.send(BleEvent::Scan(ScanEvent::Lost {
                            id: DeviceId(id.to_string()),
                        }));
                    }
                    CentralEvent::RssiUpdate { id, rssi } => {
                        let _ = events.send(BleEvent::Scan(ScanEvent::Updated {
                            id: DeviceId(id.to_string()),
                            name: None,
                            rssi: Some(rssi),
                        }));
                    }
                    _ => {}
                }
            }
        });
        self.state.lock().await.scan_task = Some(task);
        Ok(())
    }

    async fn stop_scan(&self) -> Result<(), BleError> {
        self.adapter
            .stop_scan()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let previous = self.state.lock().await.scan_task.take();
        if let Some(task) = previous {
            task.abort();
        }
        Ok(())
    }

    async fn connect(&self, id: &DeviceId) -> Result<(), BleError> {
        let peripheral = self.peripheral(id).await?;
        peripheral
            .connect()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;

        let mut stream = self
            .adapter
            .events()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let device = id.clone();
        let events = self.events.clone();
        let task = tokio::spawn(async move {
            while let Some(event) = stream.next().await {
                match event {
                    CentralEvent::DeviceDisconnected(peripheral_id)
                        if DeviceId(peripheral_id.to_string()) == device =>
                    {
                        let _ = events.send(BleEvent::Disconnected {
                            device: device.clone(),
                        });
                        break;
                    }
                    _ => {}
                }
            }
        });
        let previous = self
            .state
            .lock()
            .await
            .disconnect_tasks
            .insert(id.clone(), task);
        if let Some(task) = previous {
            task.abort();
        }
        Ok(())
    }

    async fn disconnect(&self, id: &DeviceId) -> Result<(), BleError> {
        let cached = self.state.lock().await.peripherals.get(id).cloned();
        let peripheral = match cached {
            Some(peripheral) => Some(peripheral),
            None => match self.adapter.peripherals().await {
                Ok(peripherals) => peripherals
                    .into_iter()
                    .find(|peripheral| peripheral.id().to_string() == id.0),
                Err(error) => {
                    self.clear_device(id).await;
                    return Err(BleError::Transport(error.to_string()));
                }
            },
        };
        // Clean before the physical disconnect: a failed or timed-out disconnect
        // must still leave the cache and tasks clean for the next connect.
        self.clear_device(id).await;
        let Some(peripheral) = peripheral else {
            return Err(BleError::DeviceNotFound(id.clone()));
        };
        if !peripheral
            .is_connected()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?
        {
            return Err(BleError::NotConnected(id.clone()));
        }
        peripheral
            .disconnect()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))
    }

    async fn discover(&self, id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
        let peripheral = self.peripheral(id).await?;
        peripheral
            .discover_services()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let mut state = self.state.lock().await;
        let mut infos = Vec::new();
        for characteristic in peripheral.characteristics() {
            let flags = characteristic.properties;
            infos.push(CharacteristicInfo {
                id: CharacteristicId(characteristic.uuid),
                properties: CharacteristicProperties {
                    write: flags.contains(CharPropFlags::WRITE),
                    write_without_response: flags.contains(CharPropFlags::WRITE_WITHOUT_RESPONSE),
                    notify: flags.contains(CharPropFlags::NOTIFY),
                },
            });
            state
                .characteristics
                .insert((id.clone(), characteristic.uuid), characteristic);
        }
        Ok(infos)
    }

    async fn subscribe(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
    ) -> Result<(), BleError> {
        let peripheral = self.peripheral(id).await?;
        let resolved = self.characteristic(id, characteristic).await?;
        peripheral
            .subscribe(&resolved)
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;

        let mut notifications = peripheral
            .notifications()
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        let events = self.events.clone();
        let device = id.clone();
        let task = tokio::spawn(async move {
            while let Some(notification) = notifications.next().await {
                let _ = events.send(BleEvent::Notification {
                    device: device.clone(),
                    characteristic: CharacteristicId(notification.uuid),
                    bytes: notification.value,
                });
            }
        });
        let previous = self
            .state
            .lock()
            .await
            .notification_tasks
            .insert((id.clone(), characteristic), task);
        if let Some(task) = previous {
            task.abort();
        }
        Ok(())
    }

    async fn write_chunk(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
        bytes: &[u8],
        mode: WriteMode,
    ) -> Result<WriteOutcome, BleError> {
        let peripheral = self.peripheral(id).await?;
        let characteristic = self.characteristic(id, characteristic).await?;
        let write_type = match mode {
            WriteMode::WithResponse => WriteType::WithResponse,
            WriteMode::WithoutResponse => WriteType::WithoutResponse,
        };
        peripheral
            .write(&characteristic, bytes, write_type)
            .await
            .map_err(|error| BleError::Transport(error.to_string()))?;
        Ok(WriteOutcome::Complete)
    }

    fn events(&self) -> broadcast::Receiver<BleEvent> {
        self.events.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_keeps_the_peripheral_that_owns_the_gatt_cache() {
        let mut cache = HashMap::new();
        let device = DeviceId("hci0/dev_test".into());
        cache_peripheral(&mut cache, device.clone(), 1_u8);
        cache_peripheral(&mut cache, device.clone(), 2_u8);
        assert_eq!(cache.get(&device), Some(&1));
    }

    #[test]
    fn clear_device_cache_removes_every_entry_for_the_device() {
        let mut cache: HashMap<String, u8> = HashMap::new();
        cache.insert("a1".into(), 1);
        cache.insert("a2".into(), 2);
        cache.insert("b".into(), 3);
        clear_device_cache(&mut cache, |key| key.starts_with('a'));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get("b"), Some(&3));
    }

    #[test]
    fn clear_device_cache_keeps_entries_of_other_devices() {
        let characteristic = Uuid::parse_str("0000ab0c-0000-1000-8000-00805f9b34fb").unwrap();
        let mut cache: HashMap<(String, Uuid), u8> = HashMap::new();
        cache.insert(("a".into(), characteristic), 1);
        cache.insert(("a".into(), Uuid::nil()), 2);
        cache.insert(("b".into(), characteristic), 3);
        clear_device_cache(&mut cache, |(device, _)| device == "a");
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get(&("b".into(), characteristic)), Some(&3));
    }
}
