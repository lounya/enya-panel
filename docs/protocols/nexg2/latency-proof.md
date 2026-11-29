# Stage 4 latency proof

- Date: 2026-11-29
- Model: Enya NEXG SE
- Firmware: boot `V1.0.0`, app `V1.0.4`, device `V0.0.5`
- Battery: 1 (user approved the run below the plan's >= 3 precondition)
- Baseline master volume: 11
- Daemon: HEAD of the stage 4 branch, socket `/run/user/1000/enya-control.sock`
- Measurement: end-to-end CLI time with `date +%s%N`, one command per invocation, output to `/dev/null`
- Not measured: BLE round-trip time inside the daemon

## Reads

30 measured calls per command. Before the loop, one `enya get <path> >/dev/null`
call per command was made as a warm-up; its timing was not recorded. Percentiles
are nearest-rank.

| Command | N | min ms | p50 ms | p95 ms | max ms |
|---|---:|---:|---:|---:|---:|
| `enya get settings.global` | 30 | 86 | 132 | 134 | 135 |
| `enya get mixer.console` | 30 | 88 | 89 | 134 | 136 |

The values are bimodal around 88 ms and 134 ms. The gap is consistent with CLI
process and daemon scheduling; it was not isolated further.

## Write cycle

Approved reversible cycle: master 11 -> 10 -> 11.

| Step | Result | Time ms |
|---|---|---:|
| `enya set global.master_volume 10 --allow-destructive` | `value: 10` | 325 |
| `enya --json get settings.global` | `master_volume: 10`, battery 1 | 103 |
| `enya set global.master_volume 11 --allow-destructive` | `value: 11` | 365 |
| `enya --json get settings.global` | `master_volume: 11`, battery 1 | 71 |

Final master volume: 11. Read-back after both writes matched the requested value.
No write error occurred, so no restore path was needed.

## Design rule

The executor timeout is 15 s. 10% is 1500 ms. The observed p95 for both reads is
134 ms, well below 10%, so no timeout or transport change is indicated.

The write timeout is 5 s. 10% is 500 ms. The write max is 365 ms (7.3%), also
below 10%, so the write path does not need a timeout change either.

## Notes

- The write commands are slower than reads because they include a conditional
  pre-read, the write and two read-backs inside one CLI invocation.
- The guitar reported battery 1 for the whole run. The user explicitly approved
  proceeding below the plan's >= 3 precondition. The run completed without a power
  loss; a power loss during the write could have left the master at 10.
