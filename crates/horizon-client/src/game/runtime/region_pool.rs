//! The threads region ticks run on: kept between regions, so a tick with a hundred regions does not start a
//! hundred threads (that took more of the server thread's tick than the regions' own wait), and ended after
//! [`IDLE_FOR`] without one.
//!
//! An idle thread must end, not only collect: mimalloc gives back a page once nothing in it is used, and lets no
//! other thread allocate in the partly used pages of a heap whose thread lives. A thread that ends hands those
//! pages over to whichever thread allocates next.
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;

/// How long a thread waits for another region: longer than the pauses of a server that keeps splitting and
/// merging them.
const IDLE_FOR: Duration = Duration::from_secs(30);

struct Pool {
    state: Mutex<State>,
    wake: Condvar,
    idle_for: Duration,
}

struct State {
    /// Jobs promised to threads that wait: never more than `idle`.
    jobs: VecDeque<Job>,
    /// Threads waiting for a job.
    idle: usize,
    started: usize,
}

impl Pool {
    const fn new(idle_for: Duration) -> Self {
        Self {
            state: Mutex::new(State {
                jobs: VecDeque::new(),
                idle: 0,
                started: 0,
            }),
            wake: Condvar::new(),
            idle_for,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&'static self, job: Job) -> bool {
        let n = {
            let mut st = self.lock();
            if st.idle > st.jobs.len() {
                st.jobs.push_back(job);
                drop(st);
                self.wake.notify_one();
                return true;
            }
            st.started += 1;
            st.started - 1
        };
        // A region's tick is the server thread's work, on its own thread: it gets the server thread's
        // stack, not std's 2 MiB default, which a command or a structure search deep in a region's tick
        // outgrew.
        std::thread::Builder::new()
            .name(format!("Region worker {n}"))
            .stack_size(super::integrated::server_thread_stack())
            .spawn(move || self.work(job))
            .is_ok()
    }

    fn work(&self, mut job: Job) {
        // The first call only registers the thread.
        horizon_threads::release_if_asked();
        loop {
            job();
            horizon_threads::release_free_memory();
            match self.next() {
                Some(next) => job = next,
                None => return,
            }
        }
    }

    /// The next job, or None once this thread waited [`IDLE_FOR`] without one.
    fn next(&self) -> Option<Job> {
        let until = Instant::now() + self.idle_for;
        let mut st = self.lock();
        st.idle += 1;
        loop {
            let job = st.jobs.pop_front();
            let left = until.saturating_duration_since(Instant::now());
            if job.is_some() || left.is_zero() {
                // Under the lock `run` promises jobs with: none is promised to a thread that ends.
                st.idle -= 1;
                return job;
            }
            st = self
                .wake
                .wait_timeout(st, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Runs `job` on a pool thread; a new thread starts only when every one is busy (each resident region's loop keeps
/// its thread until the region is let go: `region_cell.rs`). Returns false if no thread could start.
pub(super) fn run(job: impl FnOnce() + Send + 'static) -> bool {
    // Production installations of mods are process-wide. A test's is its own thread's: the region it ticks on a
    // pool thread sees the same mods (game/world/integrated.rs does this for the server thread).
    #[cfg(test)]
    let job = {
        let job = mod_api::testing::inherit_mods(move |_: &()| job());
        move || job(&())
    };
    static POOL: Pool = Pool::new(IDLE_FOR);
    POOL.run(Box::new(job))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// Jobs in turn share a thread, jobs at once get one each, and all the threads end when no job comes.
    #[test]
    fn region_threads_are_reused_and_end_when_idle() {
        static POOL: Pool = Pool::new(Duration::from_millis(300));
        let (ran, on) = channel();
        let mut threads = Vec::new();
        for _ in 0..3 {
            let ran = ran.clone();
            assert!(POOL.run(Box::new(move || {
                ran.send(std::thread::current().id()).unwrap()
            })));
            threads.push(on.recv().unwrap());
            while POOL.lock().idle == 0 {
                std::thread::yield_now();
            }
        }
        assert!(threads.iter().all(|t| *t == threads[0]));

        let both = std::sync::Arc::new(std::sync::Barrier::new(2));
        for _ in 0..2 {
            let (both, ran) = (both.clone(), ran.clone());
            assert!(POOL.run(Box::new(move || {
                both.wait();
                ran.send(std::thread::current().id()).unwrap();
            })));
        }
        assert_ne!(on.recv().unwrap(), on.recv().unwrap());

        let until = Instant::now() + Duration::from_secs(10);
        std::thread::sleep(Duration::from_millis(400));
        while POOL.lock().idle > 0 {
            assert!(Instant::now() < until, "an idle region thread did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(POOL.run(Box::new(move || {
            ran.send(std::thread::current().id()).unwrap()
        })));
        assert!(!threads.contains(&on.recv().unwrap()));
    }
}
