use std::error::Error;
use std::io;
use std::time::Duration;

const MAX_WAIT: Duration = Duration::from_secs(30);

/// Runs an operation again after network errors, waiting `base`, then twice as long each time.
pub struct Retry {
    pub times: u8,
    pub base: Duration,
    /// Gets a line for each retry.
    pub notify: fn(String),
}

impl Retry {
    pub fn run<T>(
        &self,
        mut op: impl FnMut() -> Result<T, Box<dyn Error>>,
    ) -> Result<T, Box<dyn Error>> {
        let mut wait = self.base;
        for attempt in 1..=self.times {
            match op() {
                Err(e) if retryable(e.as_ref()) && !crate::stop::requested() => {
                    (self.notify)(format!(
                        "retry {attempt}/{} in {}s: {e}",
                        self.times,
                        wait.as_secs()
                    ));
                    crate::stop::sleep(wait);
                    crate::stop::check()?;
                    wait = (wait * 2).min(MAX_WAIT);
                }
                result => return result,
            }
        }

        op()
    }
}

fn retryable(e: &(dyn Error + 'static)) -> bool {
    if let Some(e) = e.downcast_ref::<ureq::Error>() {
        return match e {
            ureq::Error::StatusCode(code) => *code == 429 || *code >= 500,
            ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Protocol(_)
            | ureq::Error::BodyStalled
            | ureq::Error::Decompress(..) => true,
            _ => false,
        };
    }

    e.downcast_ref::<io::Error>().is_some_and(|e| {
        matches!(
            e.kind(),
            io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::ConnectionRefused
                | io::ErrorKind::NotConnected
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::TimedOut
                // `download` reports a range that ended early this way, and resumes it.
                | io::ErrorKind::UnexpectedEof
                | io::ErrorKind::NetworkDown
                | io::ErrorKind::NetworkUnreachable
                | io::ErrorKind::HostUnreachable
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn run(times: u8, errors: Vec<Box<dyn Error>>) -> (Result<u8, Box<dyn Error>>, usize) {
        thread_local! {
            static NOTES: Cell<usize> = const { Cell::new(0) };
        }
        let mut errors = errors.into_iter();
        let retry = Retry {
            times,
            base: Duration::ZERO,
            notify: |_| NOTES.with(|n| n.set(n.get() + 1)),
        };

        let result = retry.run(|| errors.next().map_or(Ok(7), Err));

        (result, NOTES.with(Cell::take))
    }

    #[test]
    fn retries_network_errors_until_success() {
        let (result, notes) = run(
            3,
            vec![
                Box::new(ureq::Error::ConnectionFailed),
                Box::new(ureq::Error::StatusCode(503)),
            ],
        );

        assert_eq!(result.unwrap(), 7);
        assert_eq!(notes, 2);
    }

    #[test]
    fn stops_after_the_retry_limit() {
        let errors = (0..5)
            .map(|_| Box::new(io::Error::from(io::ErrorKind::ConnectionReset)) as Box<dyn Error>)
            .collect();

        let (result, notes) = run(2, errors);

        assert!(result.is_err());
        assert_eq!(notes, 2);
    }

    #[test]
    fn does_not_retry_permanent_errors() {
        let (result, notes) = run(
            3,
            vec![
                Box::new(ureq::Error::StatusCode(404)),
                Box::new(ureq::Error::ConnectionFailed),
            ],
        );
        assert!(result.is_err());
        assert_eq!(notes, 0);

        let (result, notes) = run(3, vec!["Video unavailable".into()]);
        assert!(result.is_err());
        assert_eq!(notes, 0);

        let (result, notes) = run(
            3,
            vec![Box::new(io::Error::from(io::ErrorKind::QuotaExceeded))],
        );
        assert!(result.is_err());
        assert_eq!(notes, 0);
    }
}
