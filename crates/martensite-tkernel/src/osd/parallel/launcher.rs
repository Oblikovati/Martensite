//! A launcher locks idle pool workers for one parallel job; the caller
//! joins as the last thread index, and alone when the pool is busy.
use super::{
    ThreadPool,
    job::{JobBody, JobRef, perform_body, standard_program_error},
    worker::Worker,
};
use crate::standard::Failure;
use std::{
    marker::PhantomData,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
};

#[cfg(test)]
mod completion_tests;
#[cfg(test)]
mod migration_tests;

/// The right of one call to use the workers. Dropping it waits for every published job,
/// also while unwinding, before another call can use them (#106, #684).
struct DispatchGuard<'a> {
    threads: &'a [Arc<Worker>],
    dispatching: &'a AtomicBool,
    published: usize,
    joined: usize,
}

impl DispatchGuard<'_> {
    fn publish(&mut self, job: JobRef) {
        for thread in self.threads {
            // Counted first: a worker may already hold the job if `wake_up` unwinds.
            self.published += 1;
            thread.wake_up(Some(job));
        }
    }
    fn drain(&mut self) {
        while self.joined < self.published {
            self.threads[self.joined].wait_idle();
            self.joined += 1;
        }
    }
}

impl Drop for DispatchGuard<'_> {
    fn drop(&mut self) {
        self.drain();
        self.dispatching.store(false, Ordering::Release);
    }
}

/// A pool launcher; `Launcher::new(&pool, -1).perform(0, 10, |thread, index| {})?`.
pub struct Launcher<'a> {
    // Locked pool workers followed by the self-thread.
    threads: Vec<Arc<Worker>>,
    self_thread: Arc<Worker>,
    nb_threads: i32,
    // Set while one call uses the workers, so borrowed JobRefs never overlap (#106).
    dispatching: AtomicBool,
    pool: PhantomData<&'a ThreadPool>,
}

/// The launcher size: `max_threads > 0` caps it by the pool, a negative value asks
/// for the pool default (at least 1), and 0 means the caller alone.
fn requested_threads(pool: &ThreadPool, max_threads: i32) -> i32 {
    if max_threads > 0 {
        max_threads.min(pool.nb_threads())
    } else if max_threads < 0 {
        pool.nb_default_threads_to_launch().max(1)
    } else {
        1
    }
}

impl<'a> Launcher<'a> {
    /// Locks up to `requested - 1` idle workers, numbered from 0 in pool order, then adds
    /// the calling thread with the next index; `Launcher::new(&pool, -1)`.
    pub fn new(pool: &'a ThreadPool, max_threads: i32) -> Self {
        let requested: i32 = requested_threads(pool, max_threads);
        let mut threads: Vec<Arc<Worker>> = Vec::new();
        if requested > 1 {
            for worker in pool.workers().iter() {
                if !worker.lock() {
                    continue;
                }
                worker.set_index(threads.len() as i32);
                threads.push(Arc::clone(worker));
                if threads.len() as i32 == requested - 1 {
                    break;
                }
            }
        }
        let self_thread: Arc<Worker> = Worker::new(threads.len() as i32, true);
        threads.push(Arc::clone(&self_thread));
        let nb_threads: i32 = threads.len() as i32;
        Self {
            threads,
            self_thread,
            nb_threads,
            dispatching: AtomicBool::new(false),
            pool: PhantomData,
        }
    }
    /// Tells whether more than one thread was locked; `launcher.has_threads()`.
    pub const fn has_threads(&self) -> bool {
        self.nb_threads >= 2
    }
    /// The locked workers plus the caller; `launcher.nb_threads()`.
    pub const fn nb_threads(&self) -> i32 {
        self.nb_threads
    }
    /// Always 0; `launcher.lower_thread_index()`.
    pub const fn lower_thread_index(&self) -> i32 {
        0
    }
    /// `nb_threads() - 1`, the caller's index; `launcher.upper_thread_index()`.
    pub const fn upper_thread_index(&self) -> i32 {
        self.lower_thread_index() + self.nb_threads - 1
    }
    /// Calls `functor(thread_index, index)` once for each index in
    /// `begin..end`, handed out through a shared atomic counter; `launcher.perform(0, 8, f)?`.
    ///
    /// A panicking functor stops its thread's share; one failure is returned as
    /// `Standard_ProgramError("<type>: <message>")`, several as "Multiple exceptions:\n…".
    /// While another call uses this launcher, a nested or concurrent call runs the share of
    /// every participant in turn on its own thread, so it always completes (#684).
    /// After `release` nothing runs (kept on purpose).
    pub fn perform(
        &self,
        begin: i32,
        end: i32,
        functor: impl Fn(i32, i32) + Sync,
    ) -> Result<(), Failure> {
        let next: AtomicI32 = AtomicI32::new(begin);
        self.perform_job(&|thread_index: i32| {
            // Each worker takes the next index until the end, with a wrapping fetch_add.
            let mut index: i32 = next.fetch_add(1, Ordering::SeqCst);
            while index < end {
                functor(thread_index, index);
                index = next.fetch_add(1, Ordering::SeqCst);
            }
        })
    }
    /// Hands out the items of `items`
    /// one at a time under a mutex and calls `functor(thread_index, item)`; the way Rust
    /// shares mutable elements (`values.iter_mut()`); `launcher.perform_iter(v.iter_mut(), f)?`.
    pub fn perform_iter<I>(
        &self,
        items: I,
        functor: impl Fn(i32, I::Item) + Sync,
    ) -> Result<(), Failure>
    where
        I: Iterator + Send,
        I::Item: Send,
    {
        let range: Mutex<I> = Mutex::new(items);
        self.perform_job(&|thread_index: i32| {
            while let Some(item) = next_item(&range) {
                functor(thread_index, item);
            }
        })
    }
    /// Runs `body(thread_index)` once per locked participant (`0..self.nb_threads()`),
    /// joining every worker before returning (#631).
    ///
    /// ```
    /// use martensite_tkernel::osd::{Launcher, ThreadPool};
    /// let pool = ThreadPool::new(2);
    /// let launcher = Launcher::new(&pool, 2);
    /// launcher.perform_workers(|_thread_index| {}).unwrap();
    /// ```
    pub fn perform_workers(&self, body: impl Fn(i32) + Sync) -> Result<(), Failure> {
        self.perform_job(&body)
    }
    /// `perform` = publish then drain; the job must outlive both, which the guard ensures.
    fn perform_job(&self, body: &JobBody<'_>) -> Result<(), Failure> {
        let Some(mut dispatch) = self.claim_dispatch() else {
            return self.perform_on_caller(body);
        };
        dispatch.publish(JobRef::erase(body));
        dispatch.drain();
        // Read before the guard lets another call overwrite the recorded failures.
        let failures: Vec<Failure> = self.threads.iter().filter_map(|t| t.failure()).collect();
        Self::report_failures(&failures)
    }
    /// The workers, or None while another call uses them.
    fn claim_dispatch(&self) -> Option<DispatchGuard<'_>> {
        self.dispatching
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()?;
        Some(DispatchGuard {
            threads: &self.threads,
            dispatching: &self.dispatching,
            published: 0,
            joined: 0,
        })
    }
    /// Waiting for busy workers would deadlock a nested call, whose caller is one of them.
    fn perform_on_caller(&self, body: &JobBody<'_>) -> Result<(), Failure> {
        let failures: Vec<Failure> = (0..self.nb_threads)
            .filter_map(|thread_index| perform_body(body, thread_index))
            .collect();
        Self::report_failures(&failures)
    }
    fn report_failures(failures: &[Failure]) -> Result<(), Failure> {
        match failures {
            [] => Ok(()),
            [single] => Err(single.clone()),
            several => {
                let texts: Vec<&str> = several.iter().map(Failure::message).collect();
                let message: String = format!("Multiple exceptions:\n{}", texts.join("\n"));
                Err(standard_program_error(&message, ""))
            }
        }
    }
    /// Frees the locked workers; later `perform` calls do nothing; `launcher.release()`.
    pub fn release(&mut self) {
        self.threads
            .iter()
            .filter(|thread| !Arc::ptr_eq(thread, &self.self_thread))
            .for_each(|thread| thread.free());
        self.threads.clear();
        self.nb_threads = 0;
    }
}

fn next_item<I: Iterator>(range: &Mutex<I>) -> Option<I::Item> {
    range
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .next()
}

impl Drop for Launcher<'_> {
    /// `~Launcher`: releases the locked workers.
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod concurrent_perform_tests {
    use super::{Launcher, ThreadPool};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn shared_launcher_completes_concurrent_borrowed_jobs() {
        let pool = ThreadPool::new(4);
        let launcher = Launcher::new(&pool, 4);
        let first_hits = AtomicUsize::new(0);
        let second_hits = AtomicUsize::new(0);

        std::thread::scope(|scope| {
            let launcher_ref = &launcher;
            let first_ref = &first_hits;
            let second_ref = &second_hits;
            scope.spawn(move || {
                for _ in 0..8 {
                    launcher_ref
                        .perform(0, 32, |_, _| {
                            first_ref.fetch_add(1, Ordering::Relaxed);
                        })
                        .expect("first concurrent perform must succeed");
                }
            });
            scope.spawn(move || {
                for _ in 0..8 {
                    launcher_ref
                        .perform(0, 32, |_, _| {
                            second_ref.fetch_add(1, Ordering::Relaxed);
                        })
                        .expect("second concurrent perform must succeed");
                }
            });
        });

        assert_eq!(first_hits.load(Ordering::Relaxed), 256);
        assert_eq!(second_hits.load(Ordering::Relaxed), 256);
    }
}
