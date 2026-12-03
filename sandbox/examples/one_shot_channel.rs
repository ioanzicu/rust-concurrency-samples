// #![no_std]

use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

const EMPTY: u8 = 0;
const WRITING: u8 = 1;
const READY: u8 = 2;
const CLOSED: u8 = 3;

#[derive(Debug, PartialEq, Eq)]
pub enum RecvError {
    /// Sender was dropped without sending a value.
    Disconnected,
    /// Value is not ready yet; try again.
    Empty,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SendError<T> {
    /// Reciver was dropped before receiving.
    Disconnected(T),
}

struct Channel<T> {
    state: AtomicU8,
    slot: UnsafeCell<MaybeUninit<T>>,
}

// SAFETY `Channel<T>` synchonizes access to `slot` via atomic state transitions:
// - At most one `Sender<T>` writes to `slot` while state is `WRITING` and publishes via `Release`.
// - At most one `Receiver<T>` reads from `slot` after observing `READY` via `Acquire`.
// - `T: Send` ensures transferring `T` across threads is safe.
unsafe impl<T: Send> Sync for Channel<T> {}

impl<T> Channel<T> {
    const fn new() -> Self {
        Self {
            state: AtomicU8::new(EMPTY),
            slot: UnsafeCell::new(MaybeUninit::uninit()),
        }
    }
}

pub struct Sender<'a, T> {
    chan: &'a Channel<T>, 
    sent_or_dropped: bool,
}

pub struct Receiver<'a, T> {
    chan: &'a Channel<T>,
    taken_or_closed: bool,
}

/// Creates a paired `(Sender, Receiver)` backed by the same `Channel<T>`.
pub fn channel<T>() -> (Channel<T>,) {
    (Channel::new(),)
}

impl<T> Channel<T> {
    pub fn split(&self) -> (Sender<'_, T>, Receiver<'_, T>) {
        (
            Sender {
                chan: self,
                sent_or_dropped: false,
            },
            Receiver {
                chan: self,
                taken_or_closed: false,
            },
        )
    }
}

impl<T> Sender<'_, T> {
    /// Attempts to send `value` once.
    pub fn send(mut self, value: T) -> Result<(), SendError<T>> {
        // Claim EMPTY -> WRITING. If receiver already closed, abort and return value.
        match self.chan.state.compare_exchange(
            EMPTY,
            WRITING,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {}
            Err(CLOSED) => {
                self.sent_or_dropped = true;
                return Err(SendError::Disconnected(value));
            }
            Err(_) => {
                self.sent_or_dropped = true;
                return Err(SendError::Disconnected(value));
            }
        }

        // SAFETY: We hold exclusive write transition (`WRITING`). No other thread reads
        // `slot` until `state` becomes `READY`.
        unsafe {
            (*self.chan.slot.get()).write(value);
        }

        // Publish initialized slot to receiver.
        self.chan.state.store(READY, Ordering::Release);
        self.sent_or_dropped = true;
        Ok(())
    }
}

impl<T> Drop for Sender<'_, T> {
    fn drop(&mut self) {
        if self.sent_or_dropped {
            return;
        }

        // Dropped without sending: if still EMPTY, mark CLOSED so receiver sees
        // Disconnected.
        let _ = self.chan.state.compare_exchange(
            EMPTY,
            CLOSED,
            Ordering::Release,
            Ordering::Acquire,
        );
    }
}

impl<T> Receiver<'_, T> {
    /// Non-blocking receiver attempt.
    pub fn try_recv(&mut self) -> Result<T, RecvError> {
        if self.taken_or_closed {
            return Err(RecvError::Disconnected);
        }

        match self.chan.state.load(Ordering::Acquire) {
            EMPTY | WRITING => Err(RecvError::Empty),
            READY => {
                // SAFETY: `Acquire` load of `READY` guarantees the sender's `Release`
                // store and `slot` write happened-before this read. Moving `T` out
                // consumer the initialized value once.
                let val = unsafe { (*self.chan.slot.get()).assume_init_read() };
                self.taken_or_closed = true;
                // Mark CLOSED after reading so nobody re-reads uninitialized memory.
                self.chan.state.store(CLOSED, Ordering::Release);
                Ok(val)
            }
            CLOSED => {
                self.taken_or_closed = true;
                Err(RecvError::Disconnected)
            }
            _ => Err(RecvError::Disconnected),
        }
    }
}

impl<T> Drop for Receiver<'_, T> {
    fn drop(&mut self) {
        if self.taken_or_closed {
            return;
        }

        // If sender already wrote READY and hasn't been consumer, drop the value in-place
        // so `T`'s destructor runs and no resources leak.
        if self.chan.state.swap(CLOSED, Ordering::AcqRel) == READY {
            // SAFETY: `swap` with `AcqRel` observed `READY` before tranitioning to `CLOSED`,
            // giving us exclusive ownership to drop the initialized `T` once.
            unsafe {
                (*self.chan.slot.get()).assume_init_drop();
            }
        }

        self.taken_or_closed = true;
    }
}


// TEST

#[derive(Debug)]
struct DropProbe {
    id: u32,
    dropped: Arc<AtomicBool>,
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        println!(" [DropProbe {}] dropped cleanly", self.id);
        self.dropped.store(true, Ordering::SeqCst);
    }
}


fn main () {
    // 1. Cross-thread send + receive
    {
        let chan = Channel::<u32>::new();
        let (tx, mut rx) = chan.split();

        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(10));
                tx.send(33_u32).expect("receiver is still alive");
            });

            let received = loop {
                match rx.try_recv() {
                    Ok(v) => break v,
                    Err(RecvError::Empty) => thread::yield_now(),
                    Err(RecvError::Disconnected) => panic!("unexpected disconnect"),
                }
            };

            println!("Case 1 receiver: {received}");
        });
    }

    // 2. Sender dropped before sending
    {
        let chan = Channel::<u32>::new();
        let (tx, mut rx) = chan.split();

        drop(tx);
        assert_eq!(rx.try_recv(), Err(RecvError::Disconnected));
        println!("Case 2 observed RecvError::Disconnected on dropped sender");
    }

    // 3. Receiver drops after READY without reading -> payload drops cleanly
    {
        let dropped = Arc::new(AtomicBool::new(false));
        let chan = Channel::new();
        let (tx, rx) = chan.split();

        tx.send(DropProbe {
            id: 7,
            dropped: Arc::clone(&dropped),
        })
        .unwrap();

        drop(rx);
        assert!(dropped.load(Ordering::SeqCst));
        println!("Case 3 verified unread value was dropped when Receiver dropped");
    }
}
