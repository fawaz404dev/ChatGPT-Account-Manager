use crate::model::{Fault, Result, UsageCredits, UsageSample, UsageWindow};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, Command},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const REQUEST_BUDGET: Duration = Duration::from_secs(20);
const EXIT_BUDGET: Duration = Duration::from_secs(5);
const MAX_FRAME: usize = 1024 * 1024;

pub struct Schedule {
    interval: Duration,
    due: Instant,
    accounts: VecDeque<Uuid>,
}

impl Schedule {
    pub fn new(seconds: u32, now: Instant) -> Self {
        let interval = Duration::from_secs(seconds.into());
        Self {
            interval,
            due: now + interval,
            accounts: VecDeque::new(),
        }
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        (!self.interval.is_zero()).then(|| self.due.saturating_duration_since(now))
    }

    pub fn next(&mut self, now: Instant, eligible: impl Iterator<Item = Uuid>) -> Option<Uuid> {
        if self.interval.is_zero() {
            return None;
        }
        if self.accounts.is_empty() && now >= self.due {
            self.due = now + self.interval;
            self.accounts.extend(eligible);
        }
        self.accounts.pop_front()
    }

    pub fn finished(&mut self, now: Instant) {
        if self.accounts.is_empty() && now >= self.due {
            self.due = now + self.interval;
        }
    }
}

pub fn start(command: Command) -> Result<Receiver<Result<UsageSample>>> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("read-codex-usage".into())
        .spawn(move || {
            let _ = tx.send(fetch(command));
        })
        .map_err(|_| Fault::UsageUnavailable)?;
    Ok(rx)
}

fn fetch(mut command: Command) -> Result<UsageSample> {
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| Fault::UsageUnavailable)?;
    let result = query(&mut child);
    finish(&mut child)?;
    result
}

fn finish(child: &mut Child) -> Result<()> {
    // Closing stdin is the normal stdio shutdown. If it stalls, the
    // fallback addresses only this freshly spawned app-server process.
    drop(child.stdin.take());
    drop(child.stdout.take());
    let end = Instant::now() + EXIT_BUDGET;
    while Instant::now() < end {
        if child
            .try_wait()
            .map_err(|_| Fault::UsageUnavailable)?
            .is_some()
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(40));
    }
    child.kill().map_err(|_| Fault::UsageUnavailable)?;
    child.wait().map_err(|_| Fault::UsageUnavailable)?;
    Err(Fault::UsageUnavailable)
}

fn query(child: &mut Child) -> Result<UsageSample> {
    let mut input = child.stdin.take().ok_or(Fault::UsageUnavailable)?;
    let output = child.stdout.take().ok_or(Fault::UsageUnavailable)?;
    let (tx, rx) = mpsc::sync_channel(8);
    thread::Builder::new()
        .name("read-usage-responses".into())
        .spawn(move || {
            let mut reader = BufReader::new(output);
            let mut line = Vec::new();
            loop {
                line.clear();
                let Ok(size) = (&mut reader)
                    .take((MAX_FRAME + 1) as u64)
                    .read_until(b'\n', &mut line)
                else {
                    break;
                };
                if size == 0 || size > MAX_FRAME {
                    break;
                }
                let Ok(message) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                if message.get("id").is_some() && tx.send(message).is_err() {
                    break;
                }
            }
        })
        .map_err(|_| Fault::UsageUnavailable)?;

    let deadline = Instant::now() + REQUEST_BUDGET;
    request(
        &mut input,
        &rx,
        deadline,
        json!({
            "id": 1, "method": "initialize",
            "params": { "clientInfo": {
                "name": "account_manager_usage", "title": "Account Manager Usage", "version": env!("CARGO_PKG_VERSION")
            }}
        }),
    )?;
    send(&mut input, &json!({"method": "initialized"}))?;
    let details = request(
        &mut input,
        &rx,
        deadline,
        json!({
            "id": 2, "method": "account/read", "params": {"refreshToken": false}
        }),
    )?;
    // Only the auth mode matters. Discard the rest of the account response.
    if details.pointer("/account/type").and_then(Value::as_str) != Some("chatgpt") {
        return Err(Fault::UsageSignIn);
    }
    drop(details);
    let reply = request(
        &mut input,
        &rx,
        deadline,
        json!({
            "id": 3, "method": "account/rateLimits/read"
        }),
    )?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Fault::UsageUnavailable)?;
    decode_sample(&reply, now.as_secs() as i64)
}

fn send(input: &mut ChildStdin, value: &Value) -> Result<()> {
    serde_json::to_writer(&mut *input, value).map_err(|_| Fault::UsageUnavailable)?;
    input
        .write_all(b"\n")
        .and_then(|_| input.flush())
        .map_err(|_| Fault::UsageUnavailable)
}

fn request(
    input: &mut ChildStdin,
    responses: &Receiver<Value>,
    deadline: Instant,
    body: Value,
) -> Result<Value> {
    send(input, &body)?;
    while Instant::now() < deadline {
        match responses.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(value) if value.get("method").is_some() => return Err(Fault::UsageUnavailable),
            Ok(mut value) if value.get("id") == body.get("id") => {
                return value
                    .get_mut("result")
                    .map(Value::take)
                    .ok_or(Fault::UsageUnavailable);
            }
            Ok(_) => (),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    Err(Fault::UsageUnavailable)
}

fn decode_sample(reply: &Value, fetched_at: i64) -> Result<UsageSample> {
    let bucket = reply
        .pointer("/rateLimitsByLimitId/codex")
        .filter(|v| v.is_object())
        .or_else(|| {
            reply.get("rateLimits").filter(|v| {
                v.is_object()
                    && v.get("limitId")
                        .and_then(Value::as_str)
                        .is_none_or(|id| id == "codex")
            })
        })
        .ok_or(Fault::UsageUnavailable)?;
    let primary = bucket.get("primary").and_then(window);
    let secondary = bucket.get("secondary").and_then(window);
    let credits = bucket.get("credits").and_then(credits);
    if primary.is_none() && secondary.is_none() && credits.is_none() {
        return Err(Fault::UsageUnavailable);
    }
    Ok(UsageSample {
        fetched_at,
        primary,
        secondary,
        credits,
    })
}

fn window(value: &Value) -> Option<UsageWindow> {
    let used = value.get("usedPercent")?.as_u64()?;
    Some(UsageWindow {
        remaining_percent: 100u64.saturating_sub(used) as u8,
        duration_minutes: value
            .get("windowDurationMins")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0),
        resets_at: value
            .get("resetsAt")
            .and_then(Value::as_i64)
            .filter(|n| (1..=253402300799).contains(n)),
    })
}

fn credits(value: &Value) -> Option<UsageCredits> {
    if !value.is_object() {
        return None;
    }
    let balance = match value.get("balance") {
        Some(Value::String(text)) => Some(text.to_owned()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
    .filter(|amount| {
        amount.len() <= 32
            && amount.bytes().any(|b| b.is_ascii_digit())
            && amount
                .bytes()
                .all(|b| b.is_ascii_digit() || b".-+,".contains(&b))
    });
    let has_credits = value.get("hasCredits").and_then(Value::as_bool);
    let unlimited = value
        .get("unlimited")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(UsageCredits {
        balance,
        has_credits,
        unlimited,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduled_round_runs_each_profile_once_and_spaces_overruns() {
        let now = Instant::now();
        let mut schedule = Schedule::new(5, now);
        let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
        let eligible = || [first, second].into_iter();
        assert_eq!(schedule.next(now, eligible()), None);
        let due = now + Duration::from_secs(5);
        assert_eq!(schedule.next(due, eligible()), Some(first));
        let late = due + Duration::from_secs(8);
        schedule.finished(late);
        assert_eq!(schedule.next(late, eligible()), Some(second));
        schedule.finished(late);
        assert_eq!(schedule.next(late, eligible()), None);
        assert_eq!(
            schedule.next(late + Duration::from_secs(5), eligible()),
            Some(first)
        );
        assert_eq!(Schedule::new(0, now).next(late, eligible()), None);
    }

    #[test]
    fn decodes_the_codex_bucket_and_distinguishes_zero_from_missing() {
        let reply = json!({
            "rateLimits": { "primary": {"usedPercent": 95} },
            "rateLimitsByLimitId": { "codex": {
                "primary": { "usedPercent": 62, "windowDurationMins": 300, "resetsAt": 1798318709 },
                "secondary": { "usedPercent": 10, "windowDurationMins": 10080 },
                "credits": {"balance":"0","hasCredits":false,"unlimited":false}
            }}
        });
        let value = decode_sample(&reply, 5000).unwrap();
        assert_eq!(value.fetched_at, 5000);
        assert_eq!(value.primary.unwrap().remaining_percent, 38);
        assert_eq!(value.secondary.unwrap().remaining_percent, 90);
        assert_eq!(value.credits.unwrap().balance.as_deref(), Some("0"));
        let value =
            decode_sample(&json!({"rateLimits":{"primary":{"usedPercent":100}}}), 5001).unwrap();
        assert_eq!(value.primary.unwrap().remaining_percent, 0);
        assert!(value.credits.is_none());
    }

    #[test]
    fn does_not_expose_an_unrecognized_balance_or_other_bucket() {
        let value = decode_sample(
            &json!({"rateLimits":{"credits":{"balance":"invalid","unlimited":true}}}),
            5000,
        )
        .unwrap();
        let credits = value.credits.unwrap();
        assert!(credits.unlimited && credits.balance.is_none());
        assert_eq!(
            decode_sample(
                &json!({"rateLimits":{"limitId":"another-product","primary":{"usedPercent":0}}}),
                5000
            ),
            Err(Fault::UsageUnavailable)
        );
    }
}
