use std::sync::atomic::Ordering::{Release, Acquire};
use std::sync::atomic::AtomicBool;

pub struct SpinLock {
    locked: AtomicBool,
}

impl SpinLock {
    pub const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false)
        }
    }

    pub fn lock(&self) {
        while self.locked.swap(true, Acquire) {
            std::hint::spin_loop();
        }

        // OR
        // while self.locked.compare_exchange_weak(
        //     false, true, Acquire, Relaxed
        // ).is_ok() {
        //     std::hint::spin_loop();
        // }
    }

    pub fn unlock(&self) {
        self.locked.store(false, Release);
    }
}

fn main() {

}
