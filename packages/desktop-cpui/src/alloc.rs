#[cfg(feature = "mimalloc")]
use std::sync::Once;

#[cfg(feature = "mimalloc")]
static INIT_ALLOCATOR: Once = Once::new();

/// Configures mimalloc for low steady-state desktop RSS across Linux, macOS, and Windows:
/// - `mi_option_purge_delay` (15) = 50 ms so freed segments return promptly to the OS
/// - `mi_option_allow_thp` (43) = 0 on Linux so Transparent Huge Pages do not inflate RSS
#[cfg(feature = "mimalloc")]
pub fn init_allocator() {
    INIT_ALLOCATOR.call_once(|| unsafe {
        libmimalloc_sys::mi_option_set(15, 50);
        #[cfg(target_os = "linux")]
        libmimalloc_sys::mi_option_set(43, 0);
    });
}

#[cfg(not(feature = "mimalloc"))]
pub fn init_allocator() {}

/// Prompts mimalloc to collect and purge unused pages back to the OS.
#[cfg(feature = "mimalloc")]
pub fn release_unused_memory_to_os() {
    unsafe {
        libmimalloc_sys::mi_collect(true);
    }
}

#[cfg(not(feature = "mimalloc"))]
pub fn release_unused_memory_to_os() {}
