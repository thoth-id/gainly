
use std::any::Any;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use crate::feature::Mailbox;

/// Runs `handle` for each job on a thread of its own and sends what it returns to the control
/// thread, to the feature the mailbox belongs to. The thread ends when the control thread is
/// gone or every sender of the jobs is dropped. `handle` also gets the queue, to take the jobs
/// that piled up behind the first.
pub fn spawn_worker<Job: Send + 'static, Report: Any + Send>(
    name: &str,
    mailbox: Mailbox,
    mut handle: impl FnMut(Job, &Receiver<Job>) -> Report + Send + 'static,
) -> io::Result<Sender<Job>> {
    let (jobs, queue) = mpsc::channel::<Job>();
    thread::Builder::new().name(name.to_string()).spawn(move || {
        while let Ok(job) = queue.recv() {
            if !mailbox.send(handle(job, &queue)) {
                return;
            }
        }
    })?;
    Ok(jobs)
}
