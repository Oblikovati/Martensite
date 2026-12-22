//! A borrowed job handed to pool threads,
//! and the conversion of a failing job into the `Standard_ProgramError` the launcher raises.
//!
//! Like a launcher that passes a pointer to a job on its own stack, the pool
//! hands borrowed jobs to long-lived threads. The borrow is erased here, and only here:
//! `Launcher::perform` waits for every thread it woke before the job goes out of scope.
//! No panic of a job leaves [`perform_body`], and the launcher's dispatch guard waits even
//! when its own frame unwinds, so that wait cannot be skipped (#684).
#![allow(unsafe_code)]
use crate::standard::Failure;
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
};

/// The job body: called once per participating thread with that thread's index.
pub(super) type JobBody<'a> = dyn Fn(i32) + Sync + 'a;

/// A job pointer whose borrow was erased; valid until the launcher's wait returns.
#[derive(Clone, Copy)]
pub(super) struct JobRef {
    body: *const JobBody<'static>,
}
// SAFETY: the body is `Sync`, so calling it through a shared pointer from any thread is
// sound; the pointer itself is only dereferenced while the launcher keeps the job alive.
unsafe impl Send for JobRef {}

impl JobRef {
    /// Erases the borrow of `body`; the caller must not let `body` end before every
    /// thread that received the reference reported idle.
    pub(super) fn erase(body: &JobBody<'_>) -> Self {
        let pointer: *const JobBody<'_> = body;
        // SAFETY: only the lifetime bound changes (identical fat-pointer layout); the
        // launcher's run/wait protocol keeps the referent alive for every dereference.
        let body: *const JobBody<'static> = unsafe { std::mem::transmute(pointer) };
        Self { body }
    }
    /// Runs the job for `thread_index` and records the first
    /// failure, returning it; `job.perform(0)`.
    pub(super) fn perform(self, thread_index: i32) -> Option<Failure> {
        // SAFETY: see `erase`; the launcher waits for this call to return.
        let body: &JobBody<'_> = unsafe { &*self.body };
        perform_body(body, thread_index)
    }
}

/// Runs `body` for `thread_index` and returns its failure; it never unwinds;
/// `perform_body(&|_| {}, 0)`.
pub(super) fn perform_body(body: &JobBody<'_>, thread_index: i32) -> Option<Failure> {
    let payload = catch_unwind(AssertUnwindSafe(|| body(thread_index))).err()?;
    let failure: Failure = program_error(payload.as_ref());
    discard_payload(payload);
    Some(failure)
}

/// Drops a panic payload whose destructor may panic too (#684). The panic hook has reported
/// that second panic; its own payload is leaked, because dropping it could panic again.
fn discard_payload(payload: Box<dyn Any + Send>) {
    if let Err(second) = catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        std::mem::forget(second);
    }
}

/// Failure capture: a `Failure` payload keeps "Type: message" and its stack, a
/// text panic reads "panic: <text>" (the `std::exception` clause prints the type name),
/// any other payload is "Error: Unknown exception".
fn program_error(payload: &(dyn Any + Send)) -> Failure {
    if let Some(failure) = payload.downcast_ref::<Failure>() {
        let message: String = format!("{}: {}", failure.exception_type(), failure.message());
        return standard_program_error(&message, failure.stack_string());
    }
    let text: Option<&str> = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    match text {
        Some(text) => standard_program_error(&format!("panic: {text}"), ""),
        None => standard_program_error("Error: Unknown exception", ""),
    }
}

/// `Standard_ProgramError(message, stack)`; `standard_program_error("bad", "")`.
pub(super) fn standard_program_error(message: &str, stack: &str) -> Failure {
    Failure::with_type("Standard_ProgramError", message, stack)
}
