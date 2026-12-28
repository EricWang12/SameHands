//! What happens behind the window, on other threads and the same way on every system: looking at the
//! computer again and again, and turning on or off.

use super::{Job, Snapshot};
use samehands_host::switch::Wanted;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Asks for a repaint. It is called from other threads.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Shared {
    snapshot: Mutex<Option<Snapshot>>,
    wanted: Mutex<Wanted>,
    job: Mutex<Option<Result<(), String>>>,
    running: Mutex<bool>,
    look_now: Mutex<bool>,
    poke: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn look_now(&self) {
        *lock(&self.look_now) = true;
        self.poke.notify_all();
    }
}

pub struct Behind {
    shared: Arc<Shared>,
    pub wake: Wake,
}

impl Behind {
    /// `look` finds out how things are; it runs every two seconds, or at once when something changed.
    pub fn start(wake: Wake, look: impl FnMut(&Wanted) -> Snapshot + Send + 'static) -> Behind {
        let shared = Arc::new(Shared::default());
        let (s, w) = (shared.clone(), wake.clone());
        // Ends with the process.
        std::thread::spawn(move || watch(&s, &*w, look));
        Behind { shared, wake }
    }

    /// `None` until the first look is done.
    pub fn snapshot(&self) -> Option<Snapshot> {
        lock(&self.shared.snapshot).clone()
    }

    pub fn set_wanted(&self, wanted: &Wanted) {
        let mut known = lock(&self.shared.wanted);
        if *known != *wanted {
            *known = wanted.clone();
            drop(known);
            self.shared.look_now();
        }
    }

    /// Do something that takes a while, unless something is being done already.
    pub fn run(&self, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
        if std::mem::replace(&mut *lock(&self.shared.running), true) {
            return;
        }
        *lock(&self.shared.job) = None;
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let result = work();
            *lock(&shared.job) = Some(result);
            *lock(&shared.running) = false;
            shared.look_now();
            wake();
        });
    }

    pub fn job(&self) -> Job {
        if *lock(&self.shared.running) {
            return Job::Running;
        }
        match &*lock(&self.shared.job) {
            Some(Err(e)) => Job::Failed(e.clone()),
            _ => Job::Idle,
        }
    }

    pub fn clear_job(&self) {
        *lock(&self.shared.job) = None;
    }
}

fn watch(shared: &Shared, wake: &(dyn Fn() + Send + Sync), mut look: impl FnMut(&Wanted) -> Snapshot) {
    loop {
        let wanted = lock(&shared.wanted).clone();
        let now = Some(look(&wanted));
        if std::mem::replace(&mut *lock(&shared.snapshot), now.clone()) != now {
            wake();
        }
        let asked = lock(&shared.look_now);
        let (mut asked, _) = shared
            .poke
            .wait_timeout_while(asked, Duration::from_secs(2), |asked| !*asked)
            .unwrap_or_else(PoisonError::into_inner);
        *asked = false;
    }
}

/// Wait until it is so, but not longer than `limit`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn within(limit: Duration, is_so: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        if is_so() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::super::Computer;
    use super::*;
    use samehands_host::switch::Power;
    use std::cell::Cell;
    use std::sync::mpsc::channel;

    #[test]
    fn waiting_ends_with_the_answer_or_the_time() {
        let looks = Cell::new(0);
        let the_third = || looks.replace(looks.get() + 1) == 2;
        assert!(within(Duration::from_secs(60), the_third) && looks.get() == 3);
        assert!(!within(Duration::ZERO, || false));
    }

    fn snapshot(power: Power) -> Snapshot {
        let computer = Computer { name: String::new(), note: "" };
        Snapshot {
            power,
            working: false,
            rival: false,
            apple_keyboard: None,
            keyboards: Vec::new(),
            computer,
        }
    }

    /// The window learns of a change at once, not at the next look.
    #[test]
    fn a_job_is_followed_by_a_look() {
        let (to, woken) = channel();
        let on = Arc::new(Mutex::new(false));
        let seen = on.clone();
        let look = move |_: &Wanted| snapshot(if *lock(&seen) { Power::On } else { Power::Off });
        let wake = move || {
            let _ = to.send(());
        };
        let b = Behind::start(Arc::new(wake), look);
        let wait = || woken.recv_timeout(Duration::from_millis(1500)).expect("nobody woke the window");
        wait();
        assert_eq!(b.snapshot().unwrap().power, Power::Off);
        b.run(move || {
            *lock(&on) = true;
            Ok(())
        });
        while b.snapshot().unwrap().power != Power::On {
            wait();
        }
        assert_eq!(b.job(), Job::Idle);
        b.run(|| Err("no".into()));
        while b.job() != Job::Failed("no".into()) {
            wait();
        }
        b.clear_job();
        assert_eq!(b.job(), Job::Idle);
    }
}
