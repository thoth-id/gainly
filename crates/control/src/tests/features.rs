//! The registry: hooks in registration order, the claim on params-only commands, the routing of
//! reports and the stop at shutdown.

use std::any::Any;
use std::sync::mpsc;

use api::CoreHandle;
use model::StateStore;

use super::*;
use crate::{Context, Control, Descriptor, Feature, Mailbox, Message, Request, submitter};

struct Probe {
    id: &'static str,
    log: Arc<std::sync::Mutex<Vec<String>>>,
    fail_with: Option<&'static str>,
}

impl Probe {
    fn note(&self, what: &str) {
        self.log.lock().unwrap().push(format!("{} {what}", self.id));
    }
}

impl Feature for Probe {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: self.id, version: "0.0.0", capabilities: &[] }
    }

    fn start(&mut self, _ctx: &mut Context) {
        self.note("start");
    }

    fn after_command(&mut self, _ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        if matches!(request.command, Command::SetVolume { .. }) {
            self.note("command");
            if let Some(error) = self.fail_with {
                return Err(error.to_string());
            }
        }
        Ok(())
    }

    fn on_report(&mut self, _ctx: &mut Context, report: Box<dyn Any + Send>) {
        if let Ok(number) = report.downcast::<u32>() {
            self.note(&format!("report {number}"));
        }
    }

    fn stop(&mut self, _ctx: &mut Context) {
        self.note("stop");
    }
}

#[test]
fn hooks_run_in_registration_order_up_to_the_first_failure_and_reports_reach_their_feature() {
    let dir = std::env::temp_dir().join(format!("app-control-features-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rig = devices_rig();
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    let probe = |id, fail_with| Probe { id, log: Arc::clone(&log), fail_with };
    let (tx, rx) = mpsc::channel::<Message>();
    let core = CoreHandle::new(State::new(), submitter(tx.clone()));
    let control = Control::new(State::new(), rig.runtime, StateStore::new(&dir), core.clone(), Vec::new())
        .register(probe("first", None))
        .register(probe("second", Some("boom")))
        .register(probe("third", None));
    let thread = control.spawn(rx).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let set = Command::SetVolume { channel: "mic".into(), mix: MixId::Chat, volume: 0.25 };
        assert_eq!(core.execute(set).await, Err("boom".to_string()));
    });
    assert!(Mailbox::new(tx.clone(), "third").send(7_u32));
    assert!(Mailbox::new(tx.clone(), "nobody").send(8_u32), "a report for an unknown feature is dropped");
    let (reply, outcome) = tokio::sync::oneshot::channel();
    let image = model::ImageInfo { id: "i".into(), name: "i".into(), width: 1, height: 1 };
    Mailbox::new(tx.clone(), "nobody").send(crate::ImageUpload { image, reply });
    assert_eq!(outcome.blocking_recv().unwrap().err().as_deref(), Some("video is not available"));

    tx.send(Message::Shutdown).unwrap();
    thread.join().unwrap();
    assert_eq!(
        *log.lock().unwrap(),
        ["first start", "second start", "third start", "first command", "second command", "third report 7", "first stop", "second stop", "third stop"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
