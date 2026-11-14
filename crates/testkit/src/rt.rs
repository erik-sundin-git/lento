// SPDX-License-Identifier: GPL-3.0-or-later
//! Allocation checks for real-time code (CLAUDE.md rule 3).
//!
//! How allocations are seen:
//! - **Linux/glibc:** this module interposes the C `malloc` family (`malloc`, `calloc`,
//!   `realloc`, `free`, `memalign`, `aligned_alloc`, `posix_memalign`, `valloc`,
//!   `pvalloc`) and forwards to glibc's `__libc_*` entry points. The dynamic linker binds
//!   calls from shared libraries (librubberband's C++ `new`, libstdc++) to these symbols
//!   first, and Rust's `System` allocator uses them too, so C, C++ and Rust allocations
//!   are all counted, once each. Don't define these symbols anywhere else in a test binary.
//! - **Other targets:** a counting `#[global_allocator]` that sees Rust allocations only.
//!
//! Scope: the counter is **per thread**. Only (de)allocations made by the calling thread
//! inside [`assert_no_alloc`] or [`count_allocs`] count; other threads (the test harness,
//! a background thread of the code under test) are not seen. Run the real-time section on
//! the test's own thread. A `realloc` counts once, and `free(NULL)` not at all.
//!
//! Every check first verifies, once per process, that the hook sees a known allocation,
//! so a hook that is not linked in fails loudly instead of passing.

use std::cell::Cell;

thread_local! {
    // Const-initialised and without `Drop`: plain TLS that never allocates on access.
    /// Nesting depth of checked sections on this thread.
    static CHECKED: Cell<u32> = const { Cell::new(0) };
    /// Nesting depth of [`permit_alloc`] on this thread.
    static PERMITTED: Cell<u32> = const { Cell::new(0) };
    /// (De)allocations seen inside checked sections on this thread.
    static COUNT: Cell<u32> = const { Cell::new(0) };
}

fn note() {
    let checked = CHECKED.try_with(Cell::get).unwrap_or(0) > 0;
    if checked && PERMITTED.try_with(Cell::get).unwrap_or(0) == 0 {
        let _ = COUNT.try_with(|c| c.set(c.get().wrapping_add(1)));
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod hook {
    //! The interposed C allocator. Each function has the contract of its C namesake.
    #![allow(clippy::missing_safety_doc)]
    use super::note;
    use std::ffi::{c_int, c_void};

    unsafe extern "C" {
        fn __libc_malloc(size: usize) -> *mut c_void;
        fn __libc_calloc(n: usize, size: usize) -> *mut c_void;
        fn __libc_realloc(p: *mut c_void, size: usize) -> *mut c_void;
        fn __libc_free(p: *mut c_void);
        fn __libc_memalign(align: usize, size: usize) -> *mut c_void;
        fn __libc_valloc(size: usize) -> *mut c_void;
        fn __libc_pvalloc(size: usize) -> *mut c_void;
    }

    // SAFETY (all functions below): the arguments are forwarded unchanged to glibc's own
    // implementation, so the caller's C contract carries over.

    /// Counting `malloc`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
        note();
        unsafe { __libc_malloc(size) }
    }

    /// Counting `calloc`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn calloc(n: usize, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_calloc(n, size) }
    }

    /// Counting `realloc`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn realloc(p: *mut c_void, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_realloc(p, size) }
    }

    /// Counting `free` (`free(NULL)` is not counted).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn free(p: *mut c_void) {
        if !p.is_null() {
            note();
        }
        unsafe { __libc_free(p) }
    }

    /// Counting `memalign`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn memalign(align: usize, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_memalign(align, size) }
    }

    /// Counting `aligned_alloc` (glibc's memalign accepts every alignment it does).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn aligned_alloc(align: usize, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_memalign(align, size) }
    }

    /// Counting `posix_memalign`; `out` must be writable.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn posix_memalign(
        out: *mut *mut c_void,
        align: usize,
        size: usize,
    ) -> c_int {
        note();
        if !align.is_power_of_two() || !align.is_multiple_of(size_of::<usize>()) {
            return 22; // EINVAL
        }
        let p = unsafe { __libc_memalign(align, size) };
        if p.is_null() {
            return 12; // ENOMEM
        }
        unsafe { *out = p };
        0
    }

    /// Counting `valloc`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn valloc(size: usize) -> *mut c_void {
        note();
        unsafe { __libc_valloc(size) }
    }

    /// Counting `pvalloc`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn pvalloc(size: usize) -> *mut c_void {
        note();
        unsafe { __libc_pvalloc(size) }
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
mod fallback {
    //! Rust-only counting allocator for targets without the malloc hook.
    use super::note;
    use std::alloc::{GlobalAlloc, Layout, System};

    struct CountingAllocator;

    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    // SAFETY: every call is forwarded unchanged to `System`, which upholds the contract.
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note();
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            note();
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            note();
            unsafe { System.realloc(ptr, layout, new_size) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            note();
            unsafe { System.dealloc(ptr, layout) }
        }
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

fn counted<T>(f: impl FnOnce() -> T) -> (T, u32) {
    let before = COUNT.with(Cell::get);
    let out = {
        let _checked = Depth::enter(&CHECKED);
        f()
    };
    (out, COUNT.with(Cell::get).wrapping_sub(before))
}

/// Panic unless the hook counts a known allocation (checked once per process).
fn ensure_hook_active() {
    static CHECK: std::sync::Once = std::sync::Once::new();
    CHECK.call_once(|| {
        // Referencing the hook keeps the linker from dropping it.
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        std::hint::black_box(hook::malloc as unsafe extern "C" fn(usize) -> _);
        let ((), n) = counted(|| drop(std::hint::black_box(Box::new(0u64))));
        assert!(
            n >= 2,
            "allocation hook is not active: a Box counted {n} operations"
        );
    });
}

/// Run `f` with allocations allowed, even inside [`assert_no_alloc`]
/// (for example to set up a buffer the code under test needs).
pub fn permit_alloc<T>(f: impl FnOnce() -> T) -> T {
    let _permit = Depth::enter(&PERMITTED);
    f()
}

/// Run `f` and return its result with the number of heap (de)allocations it made on
/// this thread. The result is dropped outside the count.
///
/// # Panics
/// If the allocation hook is not active.
pub fn count_allocs<T>(f: impl FnOnce() -> T) -> (T, u32) {
    ensure_hook_active();
    counted(f)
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

    #[test]
    fn over_aligned_rust_allocation_is_counted_once() {
        #[repr(align(4096))]
        struct Page(#[allow(dead_code)] u8);
        let ((), n) = count_allocs(|| drop(std::hint::black_box(Box::new(Page(0)))));
        assert_eq!(n, 2);
    }

    /// Allocations inside C code (here glibc's `strdup`) are counted, as Rubber Band's are.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn c_allocations_are_counted() {
        unsafe extern "C" {
            fn strdup(s: *const std::ffi::c_char) -> *mut std::ffi::c_char;
        }
        let ((), n) = count_allocs(|| {
            // SAFETY: a NUL-terminated literal; the copy is freed with the matching `free`.
            unsafe { hook::free(strdup(c"slowdown".as_ptr()).cast()) }
        });
        assert_eq!(n, 2, "strdup's malloc and the free");
    }
}
