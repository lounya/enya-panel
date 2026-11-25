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
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            default_timeout: Duration::from_secs(15),
            retry: RetryPolicy::None,
        }
    }
}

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
        let matcher = self
            .map
            .matcher_for(step.command.id)
            .ok_or(PlanError::UnsupportedCommand(step.command.id))?;
        let timeout = step.timeout.unwrap_or(self.config.default_timeout);
        let mut retries = 0;
        loop {
            match self
                .link
                .write(frame.clone(), matcher.clone(), timeout)
                .await
            {
                Ok(raw) => {
                    events.extend(self.map.decode(step.command.id, &raw)?);
                    return Ok(());
                }
                Err(LinkError::Quarantined { until }) => {
                    tokio::time::sleep_until(until).await;
                    continue;
                }
                Err(LinkError::ResponseTimeout) if retries < self.config.retry.retries() => {
                    retries += 1;
                    continue;
                }
                Err(error) => return Err(PlanError::Link(error)),
            }
        }
    }
}
