//! The writing of many collections at once, off the window's thread: a
//! set renamed or deleted rewrites the file of everything in it, each
//! flushed to the disk, which for a thousand is seconds.
//!
//! The store changes at once and hands the files here. Each is in one
//! place at a time: waiting, in the writer's hand, or landed, for the
//! store to take up. A save or a delete of one takes it back first
//! ([`Writer::take_back`]), so no two writes of a file cross and an
//! older one never goes over a newer.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use greycard_library::carry::Item;
use greycard_library::collections::{Stamp, file_of, stamp_of};

/// One file to write: the collection as it stood when it was asked for,
/// and the stamp of the file it goes over, as the store knew it.
pub(super) struct Job {
    pub item: Item,
    pub known: Option<Stamp>,
    pub dir: PathBuf,
}

/// What came of a job. One that could not be written is said in the log.
pub(super) enum Landed {
    Written(Box<Item>, Stamp),
    /// The file was changed by another since the store read it: not
    /// touched, and the store's to join and write ([`super::Store::save`]).
    Changed(String),
}

#[derive(Default)]
struct Queue {
    waiting: BTreeMap<String, Job>,
    hand: Option<String>,
    landed: Vec<Landed>,
    running: bool,
}

type Told = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(super) struct Writer {
    shared: Arc<(Mutex<Queue>, Condvar)>,
    /// Called on the writer's thread once nothing is left to write.
    pub told: Option<Told>,
}

fn lock(shared: &(Mutex<Queue>, Condvar)) -> MutexGuard<'_, Queue> {
    shared.0.lock().unwrap_or_else(|e| e.into_inner())
}

impl Writer {
    /// `jobs` written, in no order said, on a thread that ends with them.
    pub fn send(&self, jobs: Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        {
            let mut q = lock(&self.shared);
            for job in jobs {
                q.waiting.insert(job.item.id().to_string(), job);
            }
            if std::mem::replace(&mut q.running, true) {
                return;
            }
        }
        let (shared, told) = (self.shared.clone(), self.told.clone());
        let spawned = std::thread::Builder::new()
            .name("greycard collections".into())
            .spawn(move || run(&shared, told.as_deref()));
        if let Err(e) = spawned {
            tracing::warn!("collections: no writer ({e}); written in place");
            run(&self.shared, None);
        }
    }

    /// The job for `id` taken off the queue, or waited for if it is the
    /// one being written: from here on the writer has none of it.
    pub fn take_back(&self, id: &str) {
        let mut q = lock(&self.shared);
        q.waiting.remove(id);
        while q.hand.as_deref() == Some(id) {
            q = self.shared.1.wait(q).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// What has come of the jobs since this was last asked.
    pub fn landed(&self) -> Vec<Landed> {
        std::mem::take(&mut lock(&self.shared).landed)
    }

    /// Back once every job is done, true, or once `stall` has gone by
    /// with none finished, false.
    pub fn finish(&self, stall: Duration) -> bool {
        let mut q = lock(&self.shared);
        while q.hand.is_some() || !q.waiting.is_empty() {
            let left = q.waiting.len();
            let (now, late) = self
                .shared
                .1
                .wait_timeout(q, stall)
                .unwrap_or_else(|e| e.into_inner());
            q = now;
            if late.timed_out() && q.waiting.len() == left && q.hand.is_some() {
                return false;
            }
        }
        true
    }
}

fn run(shared: &(Mutex<Queue>, Condvar), told: Option<&(dyn Fn() + Send + Sync)>) {
    loop {
        let job = {
            let mut q = lock(shared);
            let Some((id, job)) = q.waiting.pop_first() else {
                q.running = false;
                break;
            };
            q.hand = Some(id);
            job
        };
        let landed = write(job);
        let mut q = lock(shared);
        q.landed.extend(landed);
        q.hand = None;
        drop(q);
        shared.1.notify_all();
    }
    if let Some(told) = told {
        told();
    }
}

fn write(job: Job) -> Option<Landed> {
    let Job { item, known, dir } = job;
    let file = file_of(&dir, item.id(), matches!(item, Item::Smart(_)));
    if stamp_of(&file).is_some_and(|now| known != Some(now)) {
        return Some(Landed::Changed(item.id().to_string()));
    }
    let written = match &item {
        Item::Collection(c) => c.write(&dir),
        Item::Smart(s) => s.write(&dir),
        Item::Stack(_) => return None,
    };
    match written {
        Ok(stamp) => Some(Landed::Written(Box::new(item), stamp)),
        Err(e) => {
            tracing::warn!("collection not saved to {}: {e}", file.display());
            None
        }
    }
}
