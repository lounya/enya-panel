use enya_ble_api::{BleError, BleTransport, CharacteristicId, DeviceId, WriteMode, WriteOutcome};
use enya_core::{Command, CommandId, CommandParams, Event, MixerChannels, SoundConsoleState};
use enya_mock::{CannedTransport, MockTransport};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::executor::{Executor, ExecutorConfig, PlanExecutor};
use enya_protocol::frame::{Frame, FrameCodec};
use enya_protocol::link::{LinkConfig, LinkError, LinkEvent, LinkHandle, LinkTask};
use enya_protocol::plan::{
    CommandPlan, PlanError, PlanOutcome, PlanStep, ResponseMatcher, RetryPolicy,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use uuid::Uuid;

const TEST_COMMANDS: &str = r#"
[[commands]]
id = "get_active_state"
request_opcode = 0x1004
response_opcode = 0x2004
request = []
verified = true
safety = "safe"
idempotent = true
event = "active_state"

[commands.request_layout]
params = []

[commands.response]
kind = "fields"
fields = [{ name = "active_state", offset = 0, len = 1, encoding = "u8" }]

[commands.fixture]
request = ""
response = "01"

[[commands]]
id = "set_sound_console"
request_opcode = 0x0019
response_opcode = 0x2020
request = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
verified = true
safety = "state_changing"
idempotent = true
event = "sound_console"

[commands.request_layout]
params = [
  { name = "switch", offset = 0, len = 1 },
  { name = "kind", offset = 1, len = 1 },
  { name = "gt_in", offset = 2, len = 2 },
  { name = "line_out", offset = 4, len = 2 },
  { name = "line_in", offset = 6, len = 2 },
  { name = "otg", offset = 8, len = 2 },
  { name = "mic", offset = 10, len = 2 },
  { name = "hp", offset = 12, len = 2 },
  { name = "bt", offset = 14, len = 2 },
  { name = "gt", offset = 16, len = 2 },
]

[commands.response]
kind = "fields"
fields = [
  { name = "switch", offset = 0, len = 1, encoding = "u8" },
  { name = "kind", offset = 1, len = 1, encoding = "u8" },
  { name = "gt_in", offset = 2, len = 2, encoding = "u16_be" },
]

[commands.fixture]
request = "010200000032003C00460050005A0028001E"
response = "010201F4"

[[commands]]
id = "set_active_state"
request_opcode = 0x0004
response_opcode = 0x2004
request = [0]
verified = true
safety = "destructive"
idempotent = false
event = "active_state"

[commands.request_layout]
params = [{ name = "active_state", offset = 0, len = 1 }]

[commands.response]
kind = "fields"
fields = [{ name = "active_state", offset = 0, len = 1, encoding = "u8" }]

[commands.fixture]
request = "01"
response = "01"

[[commands]]
id = "set_tone_mode"
request_opcode = 0x0023
response_opcode = 0
request = [0, 0]
safety = "state_changing"
idempotent = true
event = "none"

[commands.request_layout]
params = [{ name = "mode", offset = 0, len = 1 }]

[commands.response]
kind = "none"
"#;

fn test_map() -> Arc<Nexg2CommandMap> {
    Arc::new(Nexg2CommandMap::from_toml(TEST_COMMANDS).unwrap())
}

fn config() -> LinkConfig {
    LinkConfig {
        chunk_size: 20,
        write_mode: WriteMode::WithResponse,
        write_timeout: Duration::from_millis(50),
        stale_window: Duration::from_millis(100),
    }
}

fn response_frame(opcode: u16, payload: Vec<u8>) -> Vec<u8> {
    Nexg2Codec::default()
        .encode(&Frame { opcode, payload })
        .unwrap()
}

fn valid_response_frame(opcode: u16) -> Vec<u8> {
    Nexg2Codec::default()
        .encode(&Frame {
            opcode,
            payload: vec![0, 0],
        })
        .unwrap()
}

fn spawn_link(
    transport: Arc<dyn BleTransport>,
    map: Arc<Nexg2CommandMap>,
    config: LinkConfig,
) -> (LinkHandle, broadcast::Receiver<LinkEvent>) {
    LinkTask::spawn(
        transport,
        DeviceId("mock".into()),
        CharacteristicId(Uuid::parse_str("0000ab0c-0000-1000-8000-00805f9b34fb").unwrap()),
        CharacteristicId(Uuid::parse_str("0000ab0d-0000-1000-8000-00805f9b34fb").unwrap()),
        Box::new(Nexg2Codec::default()),
        map,
        config,
    )
}

async fn wait_for_writes(transport: &MockTransport, count: usize) {
    for _ in 0..200 {
        if transport.writes().len() >= count {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("write did not reach the transport");
}

fn active_state_command() -> Command {
    Command {
        id: CommandId::GetActiveState,
        params: CommandParams::None,
    }
}

fn sound_console_command() -> Command {
    Command {
        id: CommandId::SetSoundConsole,
        params: CommandParams::SoundConsole {
            switch: 1,
            kind: 2,
            gt_in: 500,
            channels: Some(MixerChannels {
                line_out: 50,
                line_in: 60,
                otg: 70,
                mic: 80,
                hp: 90,
                bt: 40,
                gt: 30,
            }),
        },
    }
}

#[tokio::test(start_paused = true)]
async fn plan_succeeds_on_matching_response() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    transport.respond_to_next_write(response_frame(0x2004, vec![1]));

    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: active_state_command(),
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    assert_eq!(
        executor.execute(&plan).await.unwrap(),
        PlanOutcome::Completed {
            events: vec![Event::ActiveState(1)]
        }
    );
}

#[tokio::test(start_paused = true)]
async fn reconnects_after_a_disconnect_and_retries_the_step() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    transport.emit_disconnected();
    tokio::task::yield_now().await;
    transport.respond_to_next_write(response_frame(0x2004, vec![1]));

    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: active_state_command(),
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    assert_eq!(
        executor.execute(&plan).await.unwrap(),
        PlanOutcome::Completed {
            events: vec![Event::ActiveState(1)]
        }
    );
    assert_eq!(transport.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn retries_an_idempotent_step_after_a_mid_write_disconnect() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    let executor = Arc::new(Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    ));
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: active_state_command(),
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    let task = tokio::spawn(async move { executor.execute(&plan).await });

    for _ in 0..10 {
        if !transport.writes().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    transport.emit_disconnected();
    transport.respond_to_next_write(response_frame(0x2004, vec![1]));

    assert_eq!(
        task.await.unwrap().unwrap(),
        PlanOutcome::Completed {
            events: vec![Event::ActiveState(1)]
        }
    );
    assert_eq!(transport.writes().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn write_does_not_block_notification_processing() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    let writer = tokio::spawn({
        let link = link.clone();
        async move {
            link.write(
                Frame {
                    opcode: 0x1004,
                    payload: vec![],
                },
                ResponseMatcher::Opcode(0x2004),
                Duration::from_millis(50),
            )
            .await
        }
    });
    for _ in 0..10 {
        if !transport.writes().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    transport.push_notification(response_frame(0x2004, vec![1]));
    let raw = writer.await.unwrap().unwrap();
    assert_eq!(raw.opcode, 0x2004);
}

#[tokio::test(start_paused = true)]
async fn second_write_while_pending_is_busy() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    let frame = Frame {
        opcode: 0x1004,
        payload: vec![],
    };
    let first = tokio::spawn({
        let link = link.clone();
        let frame = frame.clone();
        async move {
            link.write(
                frame,
                ResponseMatcher::Opcode(0x2004),
                Duration::from_millis(50),
            )
            .await
        }
    });
    for _ in 0..10 {
        if !transport.writes().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let error = link
        .write(
            frame,
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Busy));
    transport.push_notification(response_frame(0x2004, vec![1]));
    let _ = first.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn timeout_resets_codec_and_quarantines_next_write() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    let frame = Frame {
        opcode: 0x1004,
        payload: vec![],
    };
    let matcher = ResponseMatcher::Opcode(0x2004);

    transport.push_notification(vec![0xAA, 0x55, 0x00]);
    let error = link
        .write(frame.clone(), matcher.clone(), Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::ResponseTimeout));

    let error = link
        .write(frame.clone(), matcher.clone(), Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Quarantined { .. }));

    tokio::time::advance(Duration::from_millis(150)).await;
    let writer = tokio::spawn({
        let link = link.clone();
        async move { link.write(frame, matcher, Duration::from_millis(50)).await }
    });
    for _ in 0..10 {
        if transport.writes().len() >= 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    transport.push_notification(response_frame(0x2004, vec![1]));
    let raw = writer.await.unwrap().unwrap();
    assert_eq!(raw.opcode, 0x2004);
}

#[tokio::test(start_paused = true)]
async fn late_response_during_quarantine_is_not_a_response() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    let frame = Frame {
        opcode: 0x1004,
        payload: vec![],
    };
    let matcher = ResponseMatcher::Opcode(0x2004);

    let error = link
        .write(frame.clone(), matcher.clone(), Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::ResponseTimeout));

    transport.push_notification(response_frame(0x2004, vec![9]));
    let late = tokio::time::timeout(Duration::from_millis(20), events.recv())
        .await
        .unwrap()
        .unwrap();
    match late {
        LinkEvent::Frame(frame) => assert_eq!(frame.payload, vec![9]),
        other => panic!("unexpected event: {other:?}"),
    }

    tokio::time::advance(Duration::from_millis(150)).await;
    let writer = tokio::spawn({
        let link = link.clone();
        async move { link.write(frame, matcher, Duration::from_millis(50)).await }
    });
    for _ in 0..10 {
        if transport.writes().len() >= 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    transport.push_notification(response_frame(0x2004, vec![1]));
    let raw = writer.await.unwrap().unwrap();
    assert_eq!(raw.payload, vec![1]);
}

#[tokio::test(start_paused = true)]
async fn partial_write_requires_reconnect() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    transport.set_write_outcome(WriteOutcome::Partial { written: 1 });
    let frame = Frame {
        opcode: 0x0019,
        payload: vec![1, 2, 1, 244],
    };
    let matcher = ResponseMatcher::Opcode(0x2020);

    let error = link
        .write(frame.clone(), matcher.clone(), Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::PartialWrite));
    let error = link
        .write(frame.clone(), matcher.clone(), Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::NeedsReconnect));

    link.reconnect().await.unwrap();
    transport.set_write_outcome(WriteOutcome::Complete);
    transport.respond_to_next_write(response_frame(0x2020, vec![1, 2, 1, 244]));
    let raw = link
        .write(frame, matcher, Duration::from_millis(50))
        .await
        .unwrap();
    assert_eq!(raw.opcode, 0x2020);

    let writes = transport.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[1].bytes[0], 0xAA);
}

#[tokio::test(start_paused = true)]
async fn partial_write_does_not_replay_a_non_idempotent_write() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    transport.set_write_outcome(WriteOutcome::Partial { written: 1 });

    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: Command {
                id: CommandId::SetActiveState,
                params: CommandParams::ActiveState(true),
            },
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: true,
    };
    let error = executor.execute(&plan).await.unwrap_err();
    assert!(matches!(error, PlanError::Link(LinkError::PartialWrite)));
    assert_eq!(transport.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn gap_does_not_replay_a_non_idempotent_write() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    let executor = Arc::new(Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    ));
    let write = tokio::spawn({
        let executor = executor.clone();
        async move {
            executor
                .execute(&CommandPlan {
                    steps: vec![PlanStep {
                        command: Command {
                            id: CommandId::SetActiveState,
                            params: CommandParams::ActiveState(true),
                        },
                        timeout: None,
                        requires_fresh_state: false,
                    }],
                    allow_destructive: true,
                })
                .await
        }
    });
    wait_for_writes(&transport, 1).await;
    for _ in 0..65 {
        transport.push_notification(vec![0xAA, 0x55]);
    }
    let error = write.await.unwrap().unwrap_err();
    assert!(matches!(error, PlanError::Link(LinkError::Gap)));
    assert_eq!(transport.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn fresh_state_step_returns_needs_reconnect_without_reconnect() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    transport.emit_disconnected();
    tokio::task::yield_now().await;

    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: active_state_command(),
            timeout: None,
            requires_fresh_state: true,
        }],
        allow_destructive: false,
    };
    let error = executor.execute(&plan).await.unwrap_err();
    assert!(matches!(error, PlanError::Link(LinkError::NeedsReconnect)));
    assert_eq!(transport.connect_count(), 0);
    assert!(transport.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn unsolicited_same_opcode_is_classified_once() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    let writer = tokio::spawn({
        let link = link.clone();
        async move {
            link.write(
                Frame {
                    opcode: 0x1004,
                    payload: vec![],
                },
                ResponseMatcher::Opcode(0x2004),
                Duration::from_millis(50),
            )
            .await
        }
    });
    for _ in 0..10 {
        if !transport.writes().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    transport.push_notification(response_frame(0x2004, vec![1]));
    let raw = writer.await.unwrap().unwrap();
    assert_eq!(raw.opcode, 0x2004);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), events.recv())
            .await
            .is_err()
    );
}

#[tokio::test(start_paused = true)]
async fn duplicate_response_is_published_as_frame() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    let frame = Frame {
        opcode: 0x1004,
        payload: vec![],
    };
    let matcher = ResponseMatcher::Opcode(0x2004);
    transport.respond_to_next_write(response_frame(0x2004, vec![1]));
    let _ = link
        .write(frame, matcher, Duration::from_millis(50))
        .await
        .unwrap();

    transport.push_notification(response_frame(0x2004, vec![1]));
    let event = tokio::time::timeout(Duration::from_millis(20), events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(event, LinkEvent::Frame(_)));
}

#[tokio::test(start_paused = true)]
async fn destructive_step_requires_permission() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: Command {
                id: CommandId::SetActiveState,
                params: CommandParams::ActiveState(true),
            },
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    let error = executor.execute(&plan).await.unwrap_err();
    assert!(matches!(
        error,
        PlanError::UnsafeCommand(CommandId::SetActiveState)
    ));
    assert!(transport.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn retry_waits_out_quarantine_and_sends_two_writes() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let mut link_config = config();
    // The 18-byte mixer frame exceeds the default 20-byte chunk; keep this
    // retry test on one chunk so the scripted response lands on the retry.
    link_config.chunk_size = 32;
    let (link, _events) = spawn_link(transport.clone(), map.clone(), link_config);
    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::Retries(1),
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: sound_console_command(),
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    let execute = tokio::spawn(async move { executor.execute(&plan).await });
    for _ in 0..10 {
        if !transport.writes().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    transport.respond_to_next_write(response_frame(
        0x2020,
        vec![
            1, 2, 1, 244, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30,
        ],
    ));
    let outcome = execute.await.unwrap().unwrap();
    assert_eq!(transport.writes().len(), 2);
    assert_eq!(
        outcome,
        PlanOutcome::Completed {
            events: vec![Event::SoundConsole(SoundConsoleState {
                switch: 1,
                kind: 2,
                gt_in: 500,
                channels: Some(MixerChannels {
                    line_out: 50,
                    line_in: 60,
                    otg: 70,
                    mic: 80,
                    hp: 90,
                    bt: 40,
                    gt: 30,
                }),
            })]
        }
    );
}

#[tokio::test(start_paused = true)]
async fn non_idempotent_command_rejects_retry() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::Retries(1),
            quarantine_limit: 3,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: Command {
                id: CommandId::SetActiveState,
                params: CommandParams::ActiveState(true),
            },
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: true,
    };
    let error = executor.execute(&plan).await.unwrap_err();
    assert!(matches!(
        error,
        PlanError::NonIdempotentRetry(CommandId::SetActiveState)
    ));
    assert!(transport.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn empty_plan_is_rejected() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport, map.clone(), config());
    let executor = Executor::new(link, map, ExecutorConfig::default());
    let error = executor.execute(&CommandPlan::default()).await.unwrap_err();
    assert!(matches!(error, PlanError::EmptyPlan));
}

#[tokio::test(start_paused = true)]
async fn write_only_step_completes_without_a_response() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    let executor = Executor::new(link, map, ExecutorConfig::default());
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: Command {
                id: CommandId::SetToneMode,
                params: CommandParams::ToneMode { mode: 5 },
            },
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    assert_eq!(
        executor.execute(&plan).await.unwrap(),
        PlanOutcome::Completed { events: vec![] }
    );
    assert_eq!(transport.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn write_only_step_surfaces_the_worker_write_timeout() {
    let transport = Arc::new(MockTransport::new());
    transport.set_write_timeout(true);
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    let executor = Executor::new(link, map, ExecutorConfig::default());
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: Command {
                id: CommandId::SetToneMode,
                params: CommandParams::ToneMode { mode: 5 },
            },
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    let error = executor.execute(&plan).await.unwrap_err();
    assert!(matches!(
        error,
        PlanError::Link(LinkError::Transport(BleError::WriteTimeout))
    ));
    assert_eq!(transport.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn quarantine_limit_returns_a_link_error() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map.clone(), config());
    // force the first write to time out so the link quarantines the next one
    transport.push_notification(vec![0xAA, 0x55, 0x00]);
    let frame = Frame {
        opcode: 0x1004,
        payload: vec![],
    };
    let matcher = ResponseMatcher::Opcode(0x2004);
    assert!(matches!(
        link.write(frame.clone(), matcher.clone(), Duration::from_millis(50))
            .await,
        Err(LinkError::ResponseTimeout)
    ));
    let executor = Executor::new(
        link,
        map,
        ExecutorConfig {
            default_timeout: Duration::from_millis(50),
            retry: RetryPolicy::None,
            quarantine_limit: 0,
        },
    );
    let plan = CommandPlan {
        steps: vec![PlanStep {
            command: Command {
                id: CommandId::GetActiveState,
                params: CommandParams::None,
            },
            timeout: None,
            requires_fresh_state: false,
        }],
        allow_destructive: false,
    };
    assert!(matches!(
        executor.execute(&plan).await,
        Err(PlanError::Link(LinkError::Quarantined { .. }))
    ));
}

#[tokio::test(start_paused = true)]
async fn chunks_are_sent_in_order() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let mut link_config = config();
    link_config.chunk_size = 4;
    let (link, _events) = spawn_link(transport.clone(), map, link_config);
    let frame = Frame {
        opcode: 0x0019,
        payload: vec![1, 2, 1, 244],
    };
    let error = link
        .write(
            frame.clone(),
            ResponseMatcher::Opcode(0x2020),
            Duration::from_millis(20),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::ResponseTimeout));

    let writes = transport.writes();
    assert_eq!(
        writes
            .iter()
            .map(|write| write.bytes.len())
            .collect::<Vec<_>>(),
        vec![4, 4, 3]
    );
    let mut joined = Vec::new();
    for write in writes {
        joined.extend_from_slice(&write.bytes);
    }
    assert_eq!(joined, Nexg2Codec::default().encode(&frame).unwrap());
}

#[tokio::test(start_paused = true)]
async fn reconnect_emits_reconnected_and_needs_resync() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    transport.emit_disconnected();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Disconnected
    ));
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    assert!(transport.is_connected());
}

#[tokio::test(start_paused = true)]
async fn needs_resync_is_emitted_once_per_dirty_transition() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    transport.emit_disconnected();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Disconnected
    ));
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));
    // on_ble_event drains the transport queue after Disconnected, so the
    // second event must arrive after the first drain has finished.
    tokio::time::sleep(Duration::from_millis(1)).await;
    transport.emit_disconnected();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Disconnected
    ));
    assert!(events.try_recv().is_err());
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
}

#[tokio::test(start_paused = true)]
async fn disconnected_drain_drops_queued_transport_events() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    transport.emit_disconnected();
    transport.emit_disconnected();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Disconnected
    ));
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));
    tokio::task::yield_now().await;
    assert!(
        events.try_recv().is_err(),
        "the queued second Disconnected was not drained"
    );
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
}

#[tokio::test(start_paused = true)]
async fn reconnect_checks_both_characteristics() {
    let transport = Arc::new(MockTransport::new());
    transport.omit_characteristic("0000ab0d-0000-1000-8000-00805f9b34fb");
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    let error = link.reconnect().await.unwrap_err();
    assert!(
        matches!(error, LinkError::Transport(BleError::Transport(message))
        if message.contains("missing after reconnect"))
    );
}

#[tokio::test(start_paused = true)]
async fn reconnect_retries_empty_discovery_once() {
    let transport = Arc::new(MockTransport::new());
    transport.empty_discover_times(1);
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(transport.is_connected());
}

#[tokio::test(start_paused = true)]
async fn shutdown_rejects_new_writes() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    link.shutdown().await.unwrap();
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Shutdown));
}

#[tokio::test(start_paused = true)]
async fn reconnect_aborts_on_shutdown() {
    let transport = Arc::new(MockTransport::new());
    transport.delay_connect(Duration::from_secs(60));
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    let reconnect = tokio::spawn({
        let link = link.clone();
        async move { link.reconnect().await }
    });
    tokio::task::yield_now().await;
    link.shutdown().await.unwrap();
    let error = reconnect.await.unwrap().unwrap_err();
    assert!(matches!(error, LinkError::Shutdown));
    assert!(!transport.is_connected());
    assert!(events.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn drop_handle_disconnects_transport() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(transport.is_connected());
    drop(link);
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert!(!transport.is_connected());
}

#[tokio::test(start_paused = true)]
async fn closed_transport_events_mark_dirty() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    transport.close_events();
    let event = events.recv().await.unwrap();
    assert!(matches!(event, LinkEvent::NeedsResync));
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::NeedsReconnect));
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    transport.push_notification(valid_response_frame(0x2004));
    let event = events.recv().await.unwrap();
    assert!(matches!(event, LinkEvent::Frame(frame) if frame.opcode == 0x2004));
}

#[tokio::test(start_paused = true)]
async fn stale_buffered_response_does_not_confirm_after_reconnect() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    transport.push_notification(valid_response_frame(0x2004));
    link.reconnect().await.unwrap();
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::ResponseTimeout));
    assert_eq!(transport.writes().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn real_disconnected_after_post_subscribe_drain_reconnects_next_write() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    transport.emit_disconnected();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Disconnected
    ));
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        LinkError::NeedsReconnect | LinkError::Disconnected
    ));
    transport.respond_to_next_write(valid_response_frame(0x2004));
    link.reconnect().await.unwrap();
    let frame = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
    assert_eq!(frame.opcode, 0x2004);
}

#[tokio::test(start_paused = true)]
async fn notification_after_reconnect_reaches_the_link() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    transport.push_notification(valid_response_frame(0x2004));
    let event = events.recv().await.unwrap();
    assert!(matches!(event, LinkEvent::Frame(frame) if frame.opcode == 0x2004));
}

#[tokio::test(start_paused = true)]
async fn worker_stop_marks_dirty() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    link.test_stop_worker().await;
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::NeedsReconnect));
}

#[tokio::test(start_paused = true)]
async fn worker_error_without_pending_marks_dirty() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    link.test_worker_error().await;
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));
}

#[tokio::test(start_paused = true)]
async fn lagged_transport_events_mark_dirty() {
    let transport = Arc::new(MockTransport::with_event_capacity(1));
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    wait_for_event_receiver(&transport).await;
    transport.push_notification(vec![1]);
    transport.push_notification(vec![2]);
    transport.push_notification(vec![3]);
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::NeedsReconnect));
}

#[tokio::test(start_paused = true)]
async fn test_hooks_fail_writes_and_emit_without_killing_the_link() {
    let transport = Arc::new(MockTransport::new());
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());

    link.test_emit(LinkEvent::NeedsResync);
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::NeedsResync
    ));

    link.test_fail_next(LinkError::Gap);
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Gap));
    assert!(transport.writes().is_empty());

    link.test_fail_on_opcode(0x0019, LinkError::Busy);
    transport.respond_to_next_write(valid_response_frame(0x2004));
    let frame = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
    assert_eq!(frame.opcode, 0x2004);
    let error = link
        .write(
            Frame {
                opcode: 0x0019,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2020),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Busy));

    link.test_fail_on_call(2, LinkError::Shutdown);
    transport.respond_to_next_write(valid_response_frame(0x2004));
    link.write(
        Frame {
            opcode: 0x1004,
            payload: vec![],
        },
        ResponseMatcher::Opcode(0x2004),
        Duration::from_millis(50),
    )
    .await
    .unwrap();
    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_millis(50),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Shutdown));
}

async fn wait_for_event_receiver(transport: &MockTransport) {
    for _ in 0..200 {
        if transport.event_receiver_count() > 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("link did not subscribe to transport events");
}

#[tokio::test(start_paused = true)]
async fn reconnect_drains_disconnected_from_best_effort_disconnect() {
    let transport = Arc::new(MockTransport::new());
    transport.disconnect_emits_disconnected();
    let map = test_map();
    let (link, mut events) = spawn_link(transport.clone(), map, config());
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    link.reconnect().await.unwrap();
    assert!(matches!(
        events.recv().await.unwrap(),
        LinkEvent::Reconnected
    ));
    assert!(events.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn shutdown_does_not_write_a_queued_command() {
    let transport = Arc::new(MockTransport::new());
    transport.delay_connect(Duration::from_secs(60));
    let map = test_map();
    let (link, _events) = spawn_link(transport.clone(), map, config());
    let reconnect = tokio::spawn({
        let link = link.clone();
        async move { link.reconnect().await }
    });
    tokio::task::yield_now().await;
    let write = tokio::spawn({
        let link = link.clone();
        async move {
            link.write(
                Frame {
                    opcode: 0x1004,
                    payload: vec![],
                },
                ResponseMatcher::Opcode(0x2004),
                Duration::from_millis(50),
            )
            .await
        }
    });
    tokio::task::yield_now().await;
    link.shutdown().await.unwrap();
    assert!(matches!(
        write.await.unwrap().unwrap_err(),
        LinkError::Shutdown
    ));
    assert!(matches!(
        reconnect.await.unwrap().unwrap_err(),
        LinkError::Shutdown
    ));
    assert!(transport.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_closed_pending_survives_while_the_worker_is_busy() {
    let transport = Arc::new(CannedTransport::nexg2());
    transport.delay_write_chunk_once(Duration::from_millis(20));
    let (link, mut events) = spawn_link(transport.clone(), test_map(), config());

    let first = tokio::spawn({
        let link = link.clone();
        async move {
            link.write(
                Frame {
                    opcode: 0x1004,
                    payload: vec![],
                },
                ResponseMatcher::Opcode(0x2004),
                Duration::from_secs(5),
            )
            .await
        }
    });
    for _ in 0..200 {
        if !transport.writes().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(transport.writes().len(), 1);
    first.abort();
    let _ = first.await;

    let error = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, LinkError::Busy));

    tokio::time::advance(Duration::from_millis(21)).await;
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(10)).await;
    tokio::task::yield_now().await;
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, LinkEvent::Frame(frame) if frame.opcode == 0x2004),
            "the canceled read leaked its response as an unsolicited frame"
        );
    }

    let response = link
        .write(
            Frame {
                opcode: 0x1004,
                payload: vec![],
            },
            ResponseMatcher::Opcode(0x2004),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert_eq!(response.opcode, 0x2004);
}
