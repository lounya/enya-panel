# GATT cache detection

- Model: Enya NEXG SE
- Advertised name: `NEXG2 System`
- Profile: `nexg2/0`
- Date: 2026-11-29

BlueZ caches GATT attributes per device, `[GATT] Cache = always` by default, including
for unpaired devices. Disconnect/reconnect and a repeated discovery return the same
cache until the device sends Service Changed or the cache is removed. The service
detects a stale cache and names the missing piece; it never unpairs on its own.

## v1 detection

Connect checks the discovery result in `Service::connect_transport`:

| Check | Result |
|---|---|
| `discover()` is empty | sleep 200 ms and discover once more |
| still empty | `GattCacheStale { characteristic: None, property: None }` |
| write UUID missing | `GattCacheStale { characteristic: Some(uuid), property: None }` |
| write has `write_without_response` but not `write` | `Unsupported("write-without-response is not supported for {uuid}")` |
| write has no `write` | `GattCacheStale { characteristic: Some(uuid), property: Some("write") }` |
| notify UUID missing | `GattCacheStale { characteristic: Some(uuid), property: None }` |
| notify has no `notify` | `GattCacheStale { characteristic: Some(uuid), property: Some("notify") }` |

`LinkTask` always writes with response, so a characteristic that only advertises
`write_without_response` is `Unsupported`, not a cache problem.

`ServiceError::GattCacheStale` maps to `ApiErrorCode::Transport`. The daemon sends
`error.to_string()` as the message, so the CLI and the UI show the text below without
changes.

On reconnect `LinkTask::reconnect` discovers again and checks both UUIDs. A missing
characteristic is a transport error with
`GATT characteristic {uuid} missing after reconnect; remove the device in the system Bluetooth settings, disconnect, scan and reconnect`.
Empty discovery is retried once after 200 ms, then the transport error is
`discovery returned no characteristics after reconnect`. Reconnect does not re-check
properties: connect already did.

A `DeviceNotFound` from connect, discover or subscribe makes `Service::connect` scan
once and repeat the whole block. That covers the manual "remove" case where the adapter
no longer knows the device but `last_scan` still lists it.

## Error text

Missing characteristic:

```
GATT cache for {device} is missing characteristic {characteristic}; remove the device in the system Bluetooth settings, scan and reconnect; pair only if the system requires it
```

Missing property:

```
GATT cache for {device} has characteristic {characteristic} without the {property} property; remove the device in the system Bluetooth settings, scan and reconnect; pair only if the system requires it
```

Empty discovery:

```
discovery returned no characteristics; retry, scan, and if it persists, remove and reconnect
```

## Manual recovery

1. Disconnect.
2. Remove the device in the system Bluetooth settings.
3. Scan.
4. Connect.

Pair only if the system asks. The NEXG SE works without pairing, so the instruction does
not say "pair again". Removing the device is the only reliable way to clear the BlueZ
attribute cache; the service does not do it automatically because it drops the bond.

## v1 and post-v1

- v1: discovery mismatch on connect (missing UUID or property), empty discovery retry,
  and missing UUID on reconnect.
- post-v1: repeated ATT errors and Service Changed. They are not classified in v1 and
  stay `Transport` with the raw transport text. Without logs a stale cache cannot be
  told apart from a real ATT error, and a false "unpair" is worse than an honest
  transport error.

## Transport cache on disconnect

`BtleplugTransport::disconnect` takes the handle before clearing anything, then aborts
the per-device notification task, removes the disconnect task, and clears the cached
characteristics and the `peripherals` entry. Only then does it call `handle.disconnect()`.
A failed or timed-out physical disconnect still leaves a clean cache. When the handle is
found but `is_connected()` is false, it returns `NotConnected` instead of calling
disconnect again.

`BtleplugTransport::peripheral` falls back to `adapter.peripherals()` on a cache miss,
caches the found handle and returns `DeviceNotFound` only when the adapter does not know
the device.

## Manual connect -> disconnect -> connect

Step: connect through the daemon, disconnect, connect again without a scan in between.

Observed result on 2026-11-29: the second connect succeeded in 1573 ms without a new
scan. `Service::disconnect` cleared the session and `BtleplugTransport::disconnect`
cleared the transport cache, so `peripheral()` re-resolved the handle from the adapter.
The service reused the cached `last_scan` snapshot, so no scan was needed. No
`GattCacheStale` was reported. The BlueZ attribute cache was not cleared by this; a
stale attribute cache would still be detected on the next connect and reported with the
text above.
