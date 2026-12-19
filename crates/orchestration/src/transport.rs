//! Bounded recovery for read-only public metadata and local model inference.
use std::process::{Command, Output};

pub(crate) fn transient_curl_exit(code: Option<i32>) -> bool {
    // DNS/connect/partial transfer/timeout/empty reply/send/receive failures.
    // Certificate failures, malformed URLs, HTTP authentication errors and
    // size-limit violations are deliberately excluded.
    matches!(code, Some(5 | 6 | 7 | 18 | 28 | 52 | 55 | 56))
}

fn transient_http(code: &[u8]) -> bool {
    matches!(code, b"408" | b"429" | b"500" | b"502" | b"503" | b"504")
}

fn bounded_retry<T>(
    mut attempt: impl FnMut() -> T,
    retryable: impl Fn(&T) -> bool,
    mut delay: impl FnMut(),
) -> T {
    let first = attempt();
    if retryable(&first) {
        delay();
        attempt()
    } else {
        first
    }
}

pub(crate) fn public_metadata_output(
    command: &mut Command,
    max_bytes: usize,
) -> std::io::Result<Output> {
    bounded_retry(
        || command.output(),
        |result| {
            result.as_ref().is_ok_and(|output| {
                output.stdout.len() <= max_bytes
                    && (transient_curl_exit(output.status.code())
                        || (output.status.success()
                            && output
                                .stdout
                                .rsplit(|b| *b == b'\n')
                                .next()
                                .is_some_and(transient_http)))
            })
        },
        || std::thread::sleep(std::time::Duration::from_secs(1)),
    )
}

pub(crate) const LOCAL_TRANSIENT: &str = "local provider transient transport failure";

pub(crate) fn local_inference(
    mut attempt: impl FnMut() -> Result<String, String>,
) -> Result<String, String> {
    use composer_integration::PublicMetadataBudget;
    use std::time::Duration;
    if PublicMetadataBudget::exhausted() {
        return Err("advisory inference deadline exhausted".into());
    }
    let first = attempt();
    // A fixed retry sleep must not spend the next slot's time. Outside
    // adaptive discovery there is no advisory scope and legacy behavior holds.
    let delay = Duration::from_secs(1);
    if first.as_ref().is_err_and(|error| error == LOCAL_TRANSIENT)
        && PublicMetadataBudget::remaining().is_none_or(|left| left > delay)
    {
        std::thread::sleep(delay);
        if !PublicMetadataBudget::exhausted() {
            return attempt();
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_once_and_only_for_transient_failures() {
        let mut attempts = 0;
        let result = bounded_retry(
            || {
                attempts += 1;
                28
            },
            |code| transient_curl_exit(Some(*code)),
            || {},
        );
        assert_eq!((result, attempts), (28, 2));
        for permanent in [3, 22, 23, 60, 63] {
            let mut calls = 0;
            bounded_retry(
                || {
                    calls += 1;
                    permanent
                },
                |code| transient_curl_exit(Some(*code)),
                || {},
            );
            assert_eq!(calls, 1);
        }
        assert!(transient_http(b"503"));
        assert!(transient_http(b"429"));
        assert!(!transient_http(b"404"));
        assert!(!transient_http(b"401"));
    }

    #[test]
    fn adaptive_inference_does_not_sleep_or_retry_past_allowance() {
        use composer_integration::PublicMetadataBudget;
        use std::time::Duration;
        let _guard = PublicMetadataBudget::start(Duration::from_millis(100));
        let mut calls = 0;
        let result = local_inference(|| {
            calls += 1;
            Err(LOCAL_TRANSIENT.into())
        });
        assert_eq!(result, Err(LOCAL_TRANSIENT.into()));
        assert_eq!(calls, 1);
        let _expired = PublicMetadataBudget::start(Duration::ZERO);
        let result = local_inference(|| panic!("expired scope must not call transport"));
        assert!(result.is_err());
    }

    #[test]
    fn recovery_returns_fresh_result_not_failed_attempt() {
        let mut replies = [Err("temporary"), Ok("valid")].into_iter();
        assert_eq!(
            bounded_retry(|| replies.next().unwrap(), Result::is_err, || {}),
            Ok("valid")
        );
    }
}
