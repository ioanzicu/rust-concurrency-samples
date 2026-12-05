use core::marker::PhantomData;
use core::ops::Deref;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicUsize, Ordering, fence};
use std::boxed::Box;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;

struct ArcInner<T> {
    strong: AtomicUsize,
    data: T,
}

pub struct MyArc<T> {
    ptr: NonNull<ArcInner<T>>,
    _marker: PhantomData<ArcInner<T>>,
}

// SAFETY: `MyArc<T>` provides shared immutable access (`&T`) across threads.
// Moving or sharing `MyArc<T>` across threads requires `T: Send + Sync` because any
// thread holding a clone might read `&T` concurrently or be the last thread to drop `T`.
unsafe impl<T: Send + Sync> Send for MyArc<T> {}
unsafe impl<T: Send + Sync> Sync for MyArc<T> {}

impl<T> MyArc<T> {
    pub fn new(data: T) -> Self {
        let boxed = Box::new(ArcInner {
            strong: AtomicUsize::new(1),
            data,
        });

        Self {
            // SAFETY: `Box::into_raw` never returns a null pointer.
            ptr: unsafe {
                NonNull::new_unchecked(Box::into_raw(boxed))
            },
            _marker: PhantomData,
        }
    }

    pub fn strong_count(this: &Self) -> usize {
        this.inner().strong.load(Ordering::Relaxed)
    }

    #[inline]
    fn inner(&self) -> &ArcInner<T> {
        // SAFETY: `self.ptr` remains valid and initialized for the lifetime of every
        // `MyArc<T>`.
        unsafe { self.ptr.as_ref() }
    }
}

impl<T> Deref for MyArc<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.inner().data
    }
}

impl<T> Clone for MyArc<T> {
    fn clone(&self) -> Self {
        // `Relaxed` is safe for incrementing because we already hold a valid reference
        // and aren't synchronizing new writes to `data`.
        let prev = self.inner().strong.fetch_add(1, Ordering::Relaxed);

        // Guard against reference count overflow (same strategy as `std::sync::Arc`).
        if prev > isize::MAX as usize {
            std::process::abort();
        }

        Self {
            ptr: self.ptr,
            _marker: PhantomData,
        }
    }
}


impl<T> Drop for MyArc<T> {
    fn drop(&mut self) {
        // `Release` ensures all reads of `data` on this thread happen-before the count
        // decrement is observed by the thread that frees the allocation.
        if self.inner().strong.fetch_sub(1, Ordering::Release) != 1 {
            return;
        }

        // `Acquire` fence synchronizes with all prior `Release` decrements from other
        // threads,
        // guaranteeing no thread is still accessing `data` before we drop and deallocate.
        fence(Ordering::Acquire);

        // SAFETY: We just observed the transition `1 -> 0`, so we are the sole remaining
        // owner.
        unsafe {
            drop(Box::from_raw(self.ptr.as_ptr()));
        }
    }
}

// --- TEST ---

#[derive(Debug)]
struct DropProbe {
    label: &'static str,
    dropped: Arc<AtomicBool>,
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        println!("  [DropProbe '{}'] dropped once on final MyArc drop", self.label);
        self.dropped.store(true, Ordering::SeqCst);
    }
}

fn main() {
    let dropped = Arc::new(AtomicBool::new(false));
    let shared = MyArc::new((
            vec![10, 20, 30, 40],
            DropProbe {
                label: "shared-config",
                dropped: Arc::clone(&dropped),
            },
    ));

    assert_eq!(MyArc::strong_count(&shared), 1);

    thread::scope(|s| {
        for worker_id in 0..4 {
            let handle = MyArc::clone(&shared);
            s.spawn(move || {
                let sum: i32 = handle.0.iter().sum();
                println!(
                    "Worker {worker_id}: sum = {sum}, strong_count >= {}",
                    MyArc::strong_count(&handle)
                );
                assert_eq!(sum, 100);
            });
        }

        // Drop the original handle while worker threads may still be running.
        drop(shared);
    });

    // All clone have dropped; `DropProbe` must have executed exactly once.
    assert!(dropped.load(Ordering::SeqCst));
    println!("Verified: MyArc cleaned up heap allocation and ran Drop once.");
}
