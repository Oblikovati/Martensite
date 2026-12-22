//! Each call completes its own job: overlapping, nested and panicking calls (#106, #684).
use super::{DispatchGuard, JobRef, Launcher, ThreadPool};
use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

struct PanicOnDrop;
impl Drop for PanicOnDrop {
    fn drop(&mut self) {
        panic!("payload destructor failure");
    }
}

#[test]
fn every_participant_can_call_the_same_launcher_again() {
    let pool = ThreadPool::new(3);
    let launcher = Launcher::new(&pool, 3);
    let visits = Mutex::new(Vec::new());
    launcher
        .perform_workers(|outer| {
            let caller = std::thread::current().id();
            let nested = launcher.perform(0, 4, |_, item| {
                assert_eq!(std::thread::current().id(), caller);
                visits.lock().unwrap().push((outer, item));
            });
            nested.unwrap();
        })
        .unwrap();
    let mut observed = visits.into_inner().unwrap();
    observed.sort_unstable();
    let expected: Vec<_> = (0..3)
        .flat_map(|outer| (0..4).map(move |item| (outer, item)))
        .collect();
    assert_eq!(observed, expected);
}

#[test]
fn nested_perform_workers_still_runs_the_share_of_every_participant() {
    let pool = ThreadPool::new(3);
    let launcher = Launcher::new(&pool, 3);
    let shares = Mutex::new(Vec::new());
    launcher
        .perform(0, 1, |_, _| {
            let nested = launcher.perform_workers(|index| shares.lock().unwrap().push(index));
            nested.unwrap();
        })
        .unwrap();
    assert_eq!(shares.into_inner().unwrap(), [0, 1, 2]);
}

#[test]
fn nested_failure_stays_with_the_nested_call() {
    let pool = ThreadPool::new(1);
    let launcher = Launcher::new(&pool, 1);
    launcher
        .perform(0, 1, |_, _| {
            let nested = launcher.perform(0, 1, |_, _| panic!("nested failure"));
            assert_eq!(nested.unwrap_err().message(), "panic: nested failure");
        })
        .unwrap();
    launcher.perform(0, 1, |_, _| {}).unwrap();
}

#[test]
fn overlapping_call_completes_while_the_workers_are_busy() {
    let pool = ThreadPool::new(2);
    let launcher = Launcher::new(&pool, 2);
    let (started, ready) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    std::thread::scope(|scope| {
        let active = scope.spawn(|| {
            launcher.perform_workers(|index| {
                if index == 0 {
                    started.send(()).unwrap();
                    let gate = released.lock().unwrap();
                    gate.recv_timeout(Duration::from_secs(5)).unwrap();
                }
            })
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut values = [1, 2, 3];
        let overlapping = launcher.perform_iter(values.iter_mut(), |_, value| *value *= 2);
        release.send(()).unwrap();
        overlapping.unwrap();
        assert_eq!(values, [2, 4, 6]);
        active.join().unwrap().unwrap();
    });
}

#[test]
fn panicking_payload_destructor_on_the_caller_waits_for_the_workers() {
    check_payload_destructor(2);
}

#[test]
fn panicking_payload_destructor_on_a_worker_keeps_that_worker_alive() {
    check_payload_destructor(0);
}

fn check_payload_destructor(panicking_index: i32) {
    let pool = ThreadPool::new(3);
    let launcher = Launcher::new(&pool, 3);
    let completed = AtomicBool::new(false);
    let threads = Mutex::new(BTreeMap::new());
    let failure = launcher
        .perform_workers(|index| {
            let thread = std::thread::current().id();
            threads.lock().unwrap().insert(index, thread);
            if index == panicking_index {
                panic_any(PanicOnDrop);
            }
            if index == 1 {
                std::thread::sleep(Duration::from_millis(20));
                completed.store(true, Ordering::SeqCst);
            }
        })
        .unwrap_err();
    assert_eq!(failure.message(), "Error: Unknown exception");
    assert!(completed.load(Ordering::SeqCst));
    let first = std::mem::take(&mut *threads.lock().unwrap());
    // The self-thread's failure stays recorded, so only the visited threads are compared.
    let _ = launcher.perform_workers(|index| {
        let thread = std::thread::current().id();
        threads.lock().unwrap().insert(index, thread);
    });
    assert_eq!(threads.into_inner().unwrap(), first);
}

#[test]
fn unwinding_dispatch_waits_for_published_jobs_and_frees_the_launcher() {
    let pool = ThreadPool::new(2);
    let launcher = Launcher::new(&pool, 2);
    let completed = AtomicBool::new(false);
    let body = |index| {
        if index == 0 {
            std::thread::sleep(Duration::from_millis(20));
            completed.store(true, Ordering::SeqCst);
        }
    };
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let mut dispatch: DispatchGuard<'_> = launcher.claim_dispatch().unwrap();
        dispatch.publish(JobRef::erase(&body));
        panic!("dispatch abandoned before its drain");
    }));
    assert!(outcome.is_err());
    assert!(completed.load(Ordering::SeqCst));
    assert!(launcher.claim_dispatch().is_some());
}
