# Daemon smoke test

Hardware-gated. Requires a powered NEXG SE, a working BlueZ adapter and the guitar visible to `enya scan`. Never substitute a different device and never fabricate output.

1. `cargo build --workspace`
2. `./target/debug/enya daemon start`
3. `./target/debug/enya scan`
4. `./target/debug/enya info`
5. `./target/debug/enya get mixer.console`
6. `./target/debug/enya get settings.global`
7. `./target/debug/enya daemon stop`

Record the exact output. If the guitar is not visible, record the blocker and stop.
