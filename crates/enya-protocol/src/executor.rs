use crate::command_map::CommandMap;
use crate::frame::EncodeError;
use crate::link::{LinkError, LinkHandle};
use crate::plan::{CommandPlan, PlanError, PlanOutcome, PlanStep, RetryPolicy};
use enya_core::SafetyLevel;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct ExecutorConfig {
    pub default_timeout: Duration,
    pub retry: RetryPolicy,
    pub quarantine_limit: u32,
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            default_timeout: Duration::from_secs(15),
            retry: RetryPolicy::None,
            quarantine_limit: 3,
        }
    }
}

#[derive(Clone)]
pub struct Executor {
    link: LinkHandle,
    map: Arc<dyn CommandMap>,
    config: ExecutorConfig,
}

impl Executor {
    pub fn new(link: LinkHandle, map: Arc<dyn CommandMap>, config: ExecutorConfig) -> Self {
        Self { link, map, config }
    }
}

#[async_trait::async_trait]
pub trait PlanExecutor: Send + Sync {
    async fn execute(&self, plan: &CommandPlan) -> Result<PlanOutcome, PlanError>;
}

#[async_trait::async_trait]
impl PlanExecutor for Executor {
    async fn execute(&self, plan: &CommandPlan) -> Result<PlanOutcome, PlanError> {
        if plan.steps.is_empty() {
            return Err(PlanError::EmptyPlan);
        }
        let mut events = Vec::new();
        for step in &plan.steps {
            self.execute_step(step, plan.allow_destructive, &mut events)
                .await?;
        }
        Ok(PlanOutcome::Completed { events })
    }
}

impl Executor {
    async fn execute_step(
        &self,
        step: &PlanStep,
        allow_destructive: bool,
        events: &mut Vec<enya_core::Event>,
    ) -> Result<(), PlanError> {
        let spec = self
            .map
            .spec(step.command.id)
            .ok_or(PlanError::UnsupportedCommand(step.command.id))?;
        if spec.safety == SafetyLevel::Destructive && !allow_destructive {
            return Err(PlanError::UnsafeCommand(step.command.id));
        }
        if self.config.retry.retries() > 0 && !spec.idempotent {
            return Err(PlanError::NonIdempotentRetry(step.command.id));
        }
        let frames = self.map.encode(&step.command)?;
        let frame = frames
            .into_iter()
            .next()
            .ok_or(PlanError::Encode(EncodeError::UnsupportedCommand))?;
        let matcher = self.map.matcher_for(step.command.id);
        let timeout = step.timeout.unwrap_or(self.config.default_timeout);
        let mut retries = 0;
        let mut quarantined = 0;
        let mut recovered = false;
        loop {
            let result = match &matcher {
                Some(matcher) => self
                    .link
                    .write(frame.clone(), matcher.clone(), timeout)
                    .await
                    .map(Some),
                None => self
                    .link
                    .write_only(frame.clone(), timeout)
                    .await
                    .map(|_| None),
            };
            match result {
                Ok(Some(raw)) => {
                    events.extend(self.map.decode(step.command.id, &raw)?);
                    return Ok(());
                }
                Ok(None) => return Ok(()),
                Err(error) if step.requires_fresh_state && is_state_dependent_failure(&error) => {
                    return Err(PlanError::Link(error));
                }
                Err(LinkError::Quarantined { until }) => {
                    if quarantined >= self.config.quarantine_limit {
                        return Err(PlanError::Link(LinkError::Quarantined { until }));
                    }
                    quarantined += 1;
                    tokio::time::sleep_until(until).await;
                }
                Err(LinkError::ResponseTimeout) if retries < self.config.retry.retries() => {
                    retries += 1;
                }
                Err(error @ (LinkError::NeedsReconnect | LinkError::Disconnected))
                    if !recovered =>
                {
                    recovered = true;
                    if let Err(reconnect_error) = self.link.reconnect().await {
                        return Err(PlanError::Link(reconnect_error));
                    }
                    // NeedsReconnect is rejected before a frame is sent; a
                    // Disconnected write may have reached the device, so only
                    // retry it when the command is idempotent.
                    if matches!(error, LinkError::Disconnected) && !spec.idempotent {
                        return Err(PlanError::Link(error));
                    }
                }
                Err(error @ (LinkError::Gap | LinkError::PartialWrite)) if !recovered => {
                    recovered = true;
                    if let Err(reconnect_error) = self.link.reconnect().await {
                        return Err(PlanError::Link(reconnect_error));
                    }
                    // Both mean a frame may have reached the device; never
                    // replay a non-idempotent command.
                    if !spec.idempotent {
                        return Err(PlanError::Link(error));
                    }
                }
                Err(error @ LinkError::Transport(_)) => {
                    if let Err(reconnect_error) = self.link.reconnect().await {
                        return Err(PlanError::Link(reconnect_error));
                    }
                    // A transport error may follow a sent frame; reconnect for
                    // the next command but never replay this one.
                    return Err(PlanError::Link(error));
                }
                Err(error) => return Err(PlanError::Link(error)),
            }
        }
    }
}

pub(crate) fn is_state_dependent_failure(error: &LinkError) -> bool {
    matches!(
        error,
        LinkError::NeedsReconnect
            | LinkError::Disconnected
            | LinkError::Gap
            | LinkError::PartialWrite
            | LinkError::Quarantined { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_dependent_failures_are_classified() {
        assert!(is_state_dependent_failure(&LinkError::NeedsReconnect));
        assert!(is_state_dependent_failure(&LinkError::Disconnected));
        assert!(is_state_dependent_failure(&LinkError::Gap));
        assert!(is_state_dependent_failure(&LinkError::PartialWrite));
        assert!(is_state_dependent_failure(&LinkError::Quarantined {
            until: tokio::time::Instant::now(),
        }));
        assert!(!is_state_dependent_failure(&LinkError::Busy));
    }
}
