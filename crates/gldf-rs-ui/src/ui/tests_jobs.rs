//! Work beside the UI: jobs in slots, their progress and results; bytes
//! the shell gives a screen.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use super::*;

/// What a sub-model does with a job of its own.
#[derive(Default)]
struct Part {
    doubled: u32,
}

impl Part {
    fn view(&self, ui: &mut Ui<'_, Self>) {
        ui.button("double", "Double").on_press(|m, cx| {
            let from = m.doubled.max(1);
            cx.spawn(
                "double",
                move |_| from * 2,
                |m: &mut Part, v, _| m.doubled = v,
            );
        });
        ui.label(format!("doubled {}", self.doubled)).id("doubled");
    }
}

/// A screen that adds numbers beside the UI.
#[derive(Default)]
struct Worker {
    upto: u32,
    sum: Option<u64>,
    /// Lets a test hold a job until it says so.
    gate: Option<Arc<Mutex<Receiver<()>>>>,
    stopped_seen: Arc<Mutex<Vec<u32>>>,
    file: Vec<u8>,
    part: Part,
}

impl Screen for Worker {
    const ROUTE: &'static str = "worker";

    fn open(_env: &Env, _link: &LinkPairs) -> Self {
        Self {
            upto: 10,
            ..Self::default()
        }
    }

    fn bytes(&mut self, name: &str, bytes: Vec<u8>, _cx: &mut Cx<'_, Self>) {
        if name == "file:t1" {
            self.file = bytes;
        }
    }

    fn view(&self, ui: &mut Ui<'_, Self>) {
        ui.number("upto", "Up to", f64::from(self.upto))
            .range(1.0..=1_000_000.0)
            .on_change(|m, v, _| m.upto = v as u32);
        ui.button("add", "Add").on_press(|m, cx| {
            let (upto, gate, seen) = (m.upto, m.gate.clone(), m.stopped_seen.clone());
            m.sum = None;
            cx.spawn(
                "sum",
                move |job| {
                    job.progress(0.0, "adding");
                    if let Some(gate) = gate {
                        let _ = gate.lock().unwrap().recv();
                    }
                    if job.cancelled() {
                        seen.lock().unwrap().push(upto);
                    }
                    job.progress(1.0, "adding");
                    (1..=u64::from(upto)).sum::<u64>()
                },
                |m, sum, cx| {
                    m.sum = Some(sum);
                    cx.intent_with("added", sum);
                },
            );
        });
        ui.button("stop", "Stop").on_press(|_, cx| cx.cancel("sum"));
        ui.button("read", "Read")
            .on_press(|_, cx| cx.effect(Effect::ReadFile { token: "t1".into() }));
        if let Some(job) = ui.job("sum") {
            ui.progress("busy", &job.phase)
                .fraction(job.fraction.unwrap_or(0.0));
        }
        if let Some(sum) = self.sum {
            ui.value("sum", "Sum", sum.to_string());
        }
        ui.label(format!("{} bytes", self.file.len())).id("file");
        ui.scope(
            "part",
            |m: &Self| &m.part,
            |m: &mut Self| &mut m.part,
            |ui| self.part.view(ui),
        );
    }
}

fn open() -> Session<Worker> {
    Session::open(Env::new("en"), &Vec::new())
}

/// A session whose jobs run on threads; the receiver hears each wake.
fn threaded() -> (Session<Worker>, Receiver<()>) {
    let mut s = open();
    let (tx, woken) = channel();
    let tx = Mutex::new(tx);
    s.set_runner(Runner::threads(move || {
        let _ = tx.lock().unwrap().send(());
    }));
    (s, woken)
}

/// Poll after each wake until `done` holds.
fn until(s: &mut Session<Worker>, woken: &Receiver<()>, done: impl Fn(&Session<Worker>) -> bool) {
    for _ in 0..200 {
        if done(s) {
            return;
        }
        let _ = woken.recv_timeout(std::time::Duration::from_millis(50));
        s.poll();
    }
    panic!("the job never came back");
}

fn gate(s: &mut Session<Worker>) -> Sender<()> {
    let (open, closed) = channel();
    s.update(|m, _| m.gate = Some(Arc::new(Mutex::new(closed))));
    open
}

#[test]
fn without_a_runner_the_work_is_done_in_the_same_answer() {
    let mut s = open();
    let patch = s.dispatch(UiEvent::press("add"));
    assert_eq!(s.model().sum, Some(55));
    assert!(patch.changed.iter().any(|n| n.id == "sum"));
    assert!(s.table().get("busy").is_none(), "nothing runs any more");
    assert!(matches!(&s.take_effects()[..], [Effect::Intent { name, .. }] if name == "added"));
    // nothing new: a poll costs nothing and changes nothing
    let rev = s.rev();
    assert!(s.poll().changed.is_empty());
    assert_eq!(s.rev(), rev);
}

#[test]
fn on_a_thread_the_answer_shows_the_work_and_the_result_comes_later() {
    let (mut s, woken) = threaded();
    let open = gate(&mut s);
    s.dispatch(UiEvent::press("add"));
    // the job is held: the screen shows it working, with what it says of
    // itself once it has said it
    until(
        &mut s,
        &woken,
        |s| matches!(s.table().get("busy").map(|n| &n.kind), Some(Kind::Progress(p)) if p.text == "adding"),
    );
    assert_eq!(s.model().sum, None);
    assert!(s.working());
    let Kind::Progress(p) = &s.table().get("busy").unwrap().kind else {
        panic!()
    };
    assert_eq!(p.fraction, Some(0.0));
    open.send(()).unwrap();
    until(&mut s, &woken, |s| s.model().sum.is_some());
    assert_eq!(s.model().sum, Some(55));
    assert!(!s.working());
    assert!(s.table().get("busy").is_none() && s.table().get("sum").is_some());
    assert!(matches!(&s.take_effects()[..], [Effect::Intent { name, .. }] if name == "added"));
}

#[test]
fn the_latest_job_in_a_slot_wins() {
    let (mut s, woken) = threaded();
    let open = gate(&mut s);
    s.dispatch(UiEvent::press("add")); // up to 10, held
    s.dispatch(UiEvent::change("upto", Value::Num(100.0)));
    s.dispatch(UiEvent::press("add")); // up to 100: the first is told to stop
    open.send(()).unwrap();
    open.send(()).unwrap();
    until(&mut s, &woken, |s| s.model().sum.is_some());
    assert_eq!(
        s.model().sum,
        Some(5050),
        "the first job's result is dropped"
    );
    // (both jobs are over before the test ends)
    for _ in 0..100 {
        if !s.model().stopped_seen.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        *s.model().stopped_seen.lock().unwrap(),
        [10],
        "it was told to stop"
    );
    assert_eq!(s.take_effects().len(), 1, "one result, one intent");
}

#[test]
fn a_stopped_job_leaves_nothing() {
    let (mut s, woken) = threaded();
    let open = gate(&mut s);
    s.dispatch(UiEvent::press("add"));
    until(&mut s, &woken, |s| s.table().get("busy").is_some());
    s.dispatch(UiEvent::press("stop"));
    assert!(s.table().get("busy").is_none());
    open.send(()).unwrap();
    // its result arrives and is dropped
    for _ in 0..20 {
        let _ = woken.recv_timeout(std::time::Duration::from_millis(20));
        s.poll();
    }
    assert_eq!(s.model().sum, None);
    assert!(s.take_effects().is_empty());
}

#[test]
fn a_parts_job_changes_the_part() {
    let mut s = open();
    s.dispatch(UiEvent::press("part/double"));
    assert_eq!(s.model().part.doubled, 2);
    s.dispatch(UiEvent::press("part/double"));
    assert_eq!(s.model().part.doubled, 4);
    let (mut s, woken) = threaded();
    s.dispatch(UiEvent::press("part/double"));
    until(&mut s, &woken, |s| s.model().part.doubled == 2);
}

#[test]
fn bytes_the_shell_gives() {
    let mut s = open();
    s.dispatch(UiEvent::press("read"));
    let effects = s.take_effects();
    assert_eq!(effects, [Effect::ReadFile { token: "t1".into() }]);
    // through JSON, as a shell in another language gets it
    assert_eq!(
        serde_json::to_string(&effects[0]).unwrap(),
        r#"{"fx":"read_file","token":"t1"}"#
    );
    let patch = s.give("file:t1", vec![1, 2, 3]);
    assert_eq!(s.model().file, [1, 2, 3]);
    assert!(patch.changed.iter().any(|n| n.id == "file"));
    // bytes nobody asked for change nothing
    assert!(s.give("file:other", vec![9]).changed.is_empty());
}
