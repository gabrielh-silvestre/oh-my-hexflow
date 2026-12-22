//! Times and counts of the current run, sent by `std::sync::mpsc` to one collector thread.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub(crate) struct Meter {
    pub lock_wait: Duration,
    pub disk: Duration,
    pub child: BTreeMap<String, Duration>,
    /// Records of the project when the run first opened the database.
    pub records: Option<u64>,
}

enum Sample {
    Store(Duration, Duration),
    Child(String, Duration),
    Records(u64),
}

enum Message {
    Add(ThreadId, Sample),
    Take(ThreadId, Sender<Meter>),
}

#[expect(
    clippy::disallowed_types,
    reason = "memory-exception: passing a sender through GitProbe and ProcessRunner was discarded, it changes 3 signatures and about 30 call sites"
)]
static COLLECTOR: std::sync::OnceLock<Sender<Message>> = std::sync::OnceLock::new();

pub(crate) fn store(lock_wait: Duration, disk: Duration) {
    if lock_wait + disk > Duration::ZERO {
        add(Sample::Store(lock_wait, disk));
    }
}

/// A pause between retries is part of the wait for the lock.
pub(crate) fn retry_pause(pause: Duration) {
    add(Sample::Store(pause, Duration::ZERO));
}

pub(crate) fn records(count: u64) {
    add(Sample::Records(count));
}

/// Only the file name of the program is kept, and only when it is a plain name.
pub(crate) fn child(program: &OsStr, started: Instant) {
    let plain = |name: &&str| {
        name.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    let name = Path::new(program)
        .file_name()
        .and_then(OsStr::to_str)
        .filter(plain)
        .unwrap_or("other");
    add(Sample::Child(name.to_owned(), started.elapsed()));
}

/// Hands over what this thread measured since the last call.
pub(crate) fn take() -> Meter {
    let Some(collector) = COLLECTOR.get() else {
        return Meter::default();
    };
    let (reply, answer) = mpsc::channel();
    let _ = collector.send(Message::Take(thread::current().id(), reply));

    answer.recv().unwrap_or_default()
}

fn add(sample: Sample) {
    let collector = COLLECTOR.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        // Sem a thread o receptor cai e os envios só falham: a medição some, o comando segue.
        let _ = thread::Builder::new().spawn(move || collect(receiver));
        sender
    });
    let _ = collector.send(Message::Add(thread::current().id(), sample));
}

fn collect(receiver: Receiver<Message>) {
    let mut meters: Vec<(ThreadId, Meter)> = Vec::new();
    for message in receiver {
        match message {
            Message::Add(owner, sample) => {
                let index = meters.iter().position(|(id, _)| *id == owner);
                let index = index.unwrap_or_else(|| {
                    meters.push((owner, Meter::default()));
                    meters.len() - 1
                });
                let meter = &mut meters[index].1;
                match sample {
                    Sample::Store(lock_wait, disk) => {
                        meter.lock_wait += lock_wait;
                        meter.disk += disk;
                    }
                    Sample::Child(program, time) => {
                        *meter.child.entry(program).or_default() += time;
                    }
                    Sample::Records(count) => {
                        meter.records.get_or_insert(count);
                    }
                }
            }
            Message::Take(owner, reply) => {
                let taken = meters
                    .iter()
                    .position(|(id, _)| *id == owner)
                    .map(|index| meters.swap_remove(index).1);
                let _ = reply.send(taken.unwrap_or_default());
            }
        }
    }
}
