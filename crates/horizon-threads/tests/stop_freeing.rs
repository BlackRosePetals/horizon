//! Its own process: `stop_freeing` is for good.
#![cfg(all(target_os = "linux", not(feature = "test-allocation-count")))]

use horizon_threads::heap_sample::{SamplingAllocator, stop_freeing};
use std::alloc::{GlobalAlloc, Layout};
use std::collections::HashSet;

const LAYOUT: Layout = Layout::new::<[u8; 64]>();

fn blocks() -> Vec<*mut u8> {
    // SAFETY: a non-zero layout.
    (0..10_000)
        .map(|_| unsafe { SamplingAllocator.alloc(LAYOUT) })
        .collect()
}

/// Frees `blocks`, then allocates as many and returns how many of the freed ones came back.
fn handed_out_again(blocks_freed: Vec<*mut u8>) -> usize {
    let freed: HashSet<_> = blocks_freed.iter().copied().collect();
    for block in blocks_freed {
        // SAFETY: each block came from `blocks` with this layout, and is freed once.
        unsafe { SamplingAllocator.dealloc(block, LAYOUT) };
    }
    blocks().iter().filter(|b| freed.contains(b)).count()
}

#[test]
fn a_block_freed_while_exiting_is_never_handed_out_again() {
    // The control: mimalloc reuses freed blocks.
    assert!(handed_out_again(blocks()) > 0);
    let held = blocks();
    stop_freeing();
    assert_eq!(handed_out_again(held), 0);
}
