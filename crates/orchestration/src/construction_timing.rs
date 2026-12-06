//! Opt-in, payload-free diagnostic timings. Nested spans are inclusive.
use std::{io::Write, time::Instant};

struct TimingEvent {
    stage: &'static str,
    elapsed_ms: u128,
    ok: bool,
}
impl TimingEvent {
    fn line(&self) -> String {
        format!(
            "COMPOSER_STAGE_TIMING {{\"stage\":\"{}\",\"elapsed_ms\":{},\"ok\":{}}}",
            self.stage, self.elapsed_ms, self.ok
        )
    }
}
fn measure_with<T, E>(
    stage: &'static str,
    operation: impl FnOnce() -> Result<T, E>,
    emit: impl FnOnce(TimingEvent),
) -> Result<T, E> {
    let start = Instant::now();
    let result = operation();
    emit(TimingEvent {
        stage,
        elapsed_ms: start.elapsed().as_millis(),
        ok: result.is_ok(),
    });
    result
}

pub(crate) fn measure<T, E>(
    stage: &'static str,
    operation: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if std::env::var("COMPOSER_STAGE_TIMING").as_deref() != Ok("1") {
        return operation();
    }
    measure_with(stage, operation, |event| {
        let _ = writeln!(std::io::stderr().lock(), "{}", event.line());
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_timer_preserves_result_and_records_error_without_payload() {
        let mut events = Vec::new();
        let result = measure_with(
            "component_preflight",
            || Err::<(), _>("private error"),
            |event| events.push(event),
        );
        assert_eq!(result, Err("private error"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].stage, "component_preflight");
        assert!(!events[0].ok);
        assert!(!events[0].line().contains("private error"));
        let result = measure_with(
            "source_acquisition",
            || Ok::<_, ()>(17),
            |event| events.push(event),
        );
        assert_eq!(result, Ok(17));
        assert_eq!(events.len(), 2);
        assert!(events[1].ok);
    }
}
