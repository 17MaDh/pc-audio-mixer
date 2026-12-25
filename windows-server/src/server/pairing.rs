//! The short-lived code that lets a new device pair.
//!
//! Six digits are easy to guess given enough tries, so a code exists only
//! while the pairing window is open, dies after a few wrong guesses, and is
//! never replaced without a click on this PC.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(120);
const MAX_WRONG_TRIES: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Closed,
    Waiting {
        code: String,
        remaining: Duration,
    },
    /// Too old, or guessed wrong too often.
    Expired,
    Paired {
        name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No code is valid right now.
    Closed,
    WrongCode,
}

enum State {
    Closed,
    Waiting { code: String, expires: Instant, wrong_tries: u32 },
    Expired,
    Paired { name: String },
}

pub struct Pairing(Mutex<State>);

impl Default for Pairing {
    fn default() -> Self {
        Self(Mutex::new(State::Closed))
    }
}

impl Pairing {
    /// Creates a new code, replacing any earlier one.
    pub fn open(&self) -> String {
        self.open_at(Instant::now())
    }

    pub fn close(&self) {
        *self.lock() = State::Closed;
    }

    pub fn status(&self) -> Status {
        self.status_at(Instant::now())
    }

    /// Uses up the code if it is right. `name` is shown to the person at the PC.
    pub fn redeem(&self, code: &str, name: &str) -> Result<(), Refusal> {
        self.redeem_at(code, name, Instant::now())
    }

    fn open_at(&self, now: Instant) -> String {
        let code = format!("{:06}", rand::random_range(0..1_000_000));
        *self.lock() = State::Waiting { code: code.clone(), expires: now + LIFETIME, wrong_tries: 0 };
        code
    }

    fn status_at(&self, now: Instant) -> Status {
        match &*self.lock() {
            State::Closed => Status::Closed,
            State::Waiting { code, expires, .. } if now < *expires => {
                Status::Waiting { code: code.clone(), remaining: *expires - now }
            }
            State::Waiting { .. } | State::Expired => Status::Expired,
            State::Paired { name } => Status::Paired { name: name.clone() },
        }
    }

    fn redeem_at(&self, attempt: &str, name: &str, now: Instant) -> Result<(), Refusal> {
        let mut state = self.lock();
        let State::Waiting { code, expires, wrong_tries } = &mut *state else {
            return Err(Refusal::Closed);
        };
        if now >= *expires {
            *state = State::Expired;
            return Err(Refusal::Closed);
        }
        if attempt != code {
            *wrong_tries += 1;
            if *wrong_tries >= MAX_WRONG_TRIES {
                *state = State::Expired;
            }
            return Err(Refusal::WrongCode);
        }
        *state = State::Paired { name: name.to_owned() };
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(code: &str) -> &'static str {
        if code == "000000" { "000001" } else { "000000" }
    }

    #[test]
    fn nothing_pairs_while_closed() {
        let pairing = Pairing::default();
        assert_eq!(pairing.redeem("000000", "x"), Err(Refusal::Closed));
        let code = pairing.open();
        pairing.close();
        assert_eq!(pairing.redeem(&code, "x"), Err(Refusal::Closed));
    }

    #[test]
    fn a_code_works_exactly_once() {
        let pairing = Pairing::default();
        let code = pairing.open();
        assert_eq!(code.len(), 6);
        assert_eq!(pairing.redeem(&code, "Tablet"), Ok(()));
        assert_eq!(pairing.status(), Status::Paired { name: "Tablet".into() });
        assert_eq!(pairing.redeem(&code, "Other"), Err(Refusal::Closed));
    }

    #[test]
    fn a_code_expires() {
        let pairing = Pairing::default();
        let start = Instant::now();
        let code = pairing.open_at(start);
        assert!(matches!(pairing.status_at(start + LIFETIME / 2), Status::Waiting { .. }));
        assert_eq!(pairing.status_at(start + LIFETIME), Status::Expired);
        assert_eq!(pairing.redeem_at(&code, "x", start + LIFETIME), Err(Refusal::Closed));
    }

    #[test]
    fn five_wrong_tries_kill_the_code() {
        let pairing = Pairing::default();
        let code = pairing.open();
        for _ in 0..MAX_WRONG_TRIES {
            assert_eq!(pairing.redeem(wrong(&code), "x"), Err(Refusal::WrongCode));
        }
        assert_eq!(pairing.status(), Status::Expired);
        assert_eq!(pairing.redeem(&code, "x"), Err(Refusal::Closed));
    }

    #[test]
    fn four_wrong_tries_do_not() {
        let pairing = Pairing::default();
        let code = pairing.open();
        for _ in 0..MAX_WRONG_TRIES - 1 {
            let _ = pairing.redeem(wrong(&code), "x");
        }
        assert_eq!(pairing.redeem(&code, "x"), Ok(()));
    }
}
