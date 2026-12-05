use core::cell::UnsafeCell;
use core::hint;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};
use std::thread;

pub struct MySpinMutex<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

pub struct MyMutexGuard<'a, T> {
    mutex: &'a MySpinMutex<T>,
}

//SAFETY: `MySpinMutex<T>` serializes access so only one thread holds `&mut T` at a time.
//Sharing `&MySpinMutex<T>` across threads only requires `T: Send` because `T` is sent
//between threads across lock/unlock boundaries, never aliased concurrently.
unsafe impl<T: Send> Send for MySpinMutex<T> {}
unsafe impl<T: Send> Sync for MySpinMutex<T> {}

// Guard provides `&T` / `&mut T` to `T`, so `Sync` is needed if shared across threads.
unsafe impl<T: Sync> Sync for MyMutexGuard<'_, T> {}

impl<T> MySpinMutex<T> {
    pub const fn new(data: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(data),
        }
    }

    pub fn lock(&self) -> MyMutexGuard<'_, T> {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                hint::spin_loop();
            }
        }

        MyMutexGuard {
            mutex: self
        }
    }
}

impl<T> Deref for MyMutexGuard<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        // SAFETY: Holding `MyMutexGuard` proves this thread uniquely acquired the lock.
        unsafe {
            &*self.mutex.data.get()
        }
    }
}

impl<T> DerefMut for MyMutexGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: Holding `MyMutexGuard` grants exclusive mutable access to `data`.
        unsafe {
            &mut *self.mutex.data.get()
        }
    }
}

impl<T> Drop for MyMutexGuard<'_, T> {
    #[inline]
    fn drop(&mut self) {
        // `Release` publishes all writes made through `&mut T` while holding the guard.
        self.mutex.locked.store(false, Ordering::Release);
    }
}

fn main() {
    let counter = MySpinMutex::new(0_usize);
    
    thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..10_000 {
                    let mut guard = counter.lock();
                    *guard += 1;
                }
            });
        }
    });

    let final_count = *counter.lock();
    println!("Final counter value: {final_count}");
    assert_eq!(final_count, 80_000);
}
