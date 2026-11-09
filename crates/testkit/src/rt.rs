// SPDX-License-Identifier: GPL-3.0-or-later
//! Allocation checks for real-time code (CLAUDE.md rule 3).
//!
//! Linking this module installs a counting global allocator in the test binary. It
//! forwards everything to the system allocator and only counts the (de)allocations a
//! thread makes while inside [`assert_no_alloc`] or [`count_allocs`].
//!
//! Limits:
//! - Only Rust allocations are seen. C/C++ `malloc`/`new` (for example inside
//!   librubberband) bypass the Rust global allocator.
//! - A test binary can have only one global allocator, so don't install another one
//!   next to testkit.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// Nesting depth of checked sections on this thread.
    static CHECKED: Cell<u32> = const { Cell::new(0) };
    /// Nesting depth of [`permit_alloc`] on this thread.
    static PERMITTED: Cell<u32> = const { Cell::new(0) };
    /// (De)allocations seen inside checked sections on this thread.
    static COUNT: Cell<u32> = const { Cell::new(0) };
}

/// System allocator that counts calls made inside checked sections.
struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn note() {
    // `try_with` because the allocator also runs while thread-locals are torn down.
    let checked = CHECKED.try_with(Cell::get).unwrap_or(0) > 0;
    if checked && PERMITTED.try_with(Cell::get).unwrap_or(0) == 0 {
        let _ = COUNT.try_with(|c| c.set(c.get().wrapping_add(1)));
    }
}

// SAFETY: every call is forwarded unchanged to `System`, which upholds the contract.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// Increments a depth counter for its lifetime, so a panic in `f` still restores it.
struct Depth(&'static std::thread::LocalKey<Cell<u32>>);

impl Depth {
    fn enter(key: &'static std::thread::LocalKey<Cell<u32>>) -> Self {
        key.with(|d| d.set(d.get() + 1));
        Self(key)
    }
}

impl Drop for Depth {
    fn drop(&mut self) {
        self.0.with(|d| d.set(d.get() - 1));
    }
}

/// Run `f` with allocations allowed, even inside [`assert_no_alloc`]
/// (for example to set up a buffer the code under test needs).
pub fn permit_alloc<T>(f: impl FnOnce() -> T) -> T {
    let _permit = Depth::enter(&PERMITTED);
    f()
}

/// Run `f` and return its result with the number of heap (de)allocations it made on
/// this thread (a `realloc` counts once). The result is dropped outside the count.
pub fn count_allocs<T>(f: impl FnOnce() -> T) -> (T, u32) {
    let before = COUNT.with(Cell::get);
    let out = {
        let _checked = Depth::enter(&CHECKED);
        f()
    };
    (out, COUNT.with(Cell::get).wrapping_sub(before))
}

/// Run `f`, a real-time section under test, and panic if it allocated or freed memory
/// on this thread. Allocations inside [`permit_alloc`] are allowed.
///
/// # Panics
/// After `f` returns, if it (de)allocated, with the count.
#[track_caller]
pub fn assert_no_alloc<T>(f: impl FnOnce() -> T) -> T {
    let (out, n) = count_allocs(f);
    assert!(n == 0, "{n} heap (de)allocation(s) in a real-time section");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_free_code_passes() {
        let mut buf = vec![0.0f32; 512];
        let sum = assert_no_alloc(|| {
            for (i, v) in buf.iter_mut().enumerate() {
                *v = i as f32;
            }
            buf.iter().sum::<f32>()
        });
        assert_eq!(sum, 130_816.0);
    }

    #[test]
    fn counts_allocations() {
        let (v, n) = count_allocs(|| {
            let v = vec![1u8; 64];
            drop(vec![2u8; 64]);
            v
        });
        assert_eq!(v.len(), 64);
        assert_eq!(n, 3, "two allocations and one free");
    }

    #[test]
    #[should_panic(expected = "1 heap (de)allocation(s)")]
    fn allocation_fails() {
        let _boxed = assert_no_alloc(|| Box::new(1u64));
    }

    #[test]
    fn permitted_allocation_passes() {
        let v = assert_no_alloc(|| permit_alloc(|| vec![0u8; 16]));
        drop(v);
    }
}
