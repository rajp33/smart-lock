//! Measures how much of the main program stack is ever used.
//!
//! The linker gives the main stack all the RAM left over, so its unused part is memory the
//! lock's other features could have.

use core::ptr::addr_of_mut;

/// Value written to unused stack words. Any other value means the word has been used.
const PAINT: u32 = 0xC5C5_C5C5;

/// Bytes at the bottom of the stack to leave alone, because `esp-hal` keeps its overflow guard
/// there (60 bytes from the end by default).
const GUARD_BYTES: usize = 256;

/// Bytes below the current frame to leave alone while painting.
const FRAME_MARGIN_BYTES: usize = 1024;

unsafe extern "C" {
    static mut _stack_end_cpu0: u32;
    static mut _stack_start_cpu0: u32;
}

/// Lowest stack address that is painted.
fn bottom() -> *mut u32 {
    // The symbol is only used for its address, and the offset stays within the stack region.
    unsafe { addr_of_mut!(_stack_end_cpu0).byte_add(GUARD_BYTES) }
}

/// Fills the unused part of the main stack with a known value.
///
/// # Safety
///
/// Must be called on the main stack, before the scheduler and any interrupt handler that uses
/// deeper stack memory across this call.
#[inline(never)]
pub unsafe fn paint() {
    let marker = 0u32;
    let top = (&raw const marker as usize - FRAME_MARGIN_BYTES) & !3;
    let mut word = bottom();
    while (word as usize) < top {
        // Between the guard and the current frame nothing is live, as the stack grows down.
        unsafe {
            word.write_volatile(PAINT);
            word = word.add(1);
        }
    }
}

/// Returns `(size, never_used)` of the main stack in bytes.
pub fn usage() -> (usize, usize) {
    let end = addr_of_mut!(_stack_end_cpu0) as usize;
    let start = addr_of_mut!(_stack_start_cpu0) as usize;
    let mut word = bottom();
    // Reads stay inside the stack region, which is always mapped.
    while (word as usize) < start && unsafe { word.read_volatile() } == PAINT {
        word = unsafe { word.add(1) };
    }
    (start - end, word as usize - end)
}

/// Lowest address of a thread's stack that is painted. The scheduler keeps a
/// guard word below it.
const fn thread_bottom(stack: usize) -> usize {
    stack + GUARD_BYTES
}

/// Fills the unused part of the calling thread's stack with a known value.
///
/// # Safety
///
/// `stack` must be the lowest address of the stack this is called on.
#[inline(never)]
pub unsafe fn paint_thread(stack: usize) {
    let marker = 0u32;
    let top = (&raw const marker as usize - FRAME_MARGIN_BYTES) & !3;
    let mut word = thread_bottom(stack);
    while word < top {
        // Nothing below the current frame is live, as the stack grows down.
        unsafe { (word as *mut u32).write_volatile(PAINT) };
        word += 4;
    }
}

/// Returns the bytes of a thread's stack that were never used.
pub fn thread_never_used(stack: usize, size: usize) -> usize {
    let mut word = thread_bottom(stack);
    // Reads stay inside the stack, which is always mapped.
    while word < stack + size && unsafe { (word as *const u32).read_volatile() } == PAINT {
        word += 4;
    }
    word - stack
}
