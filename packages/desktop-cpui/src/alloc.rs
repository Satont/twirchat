use std::sync::Once;

static INIT_ALLOCATOR: Once = Once::new();

/// Configures mimalloc for low steady-state desktop RSS:
/// - `mi_option_purge_delay` (15) = 50 ms so freed segments return promptly to the OS
/// - `mi_option_allow_thp` (43) = 0 so Linux Transparent Huge Pages do not inflate RSS
pub fn init_allocator() {
    INIT_ALLOCATOR.call_once(|| unsafe {
        libmimalloc_sys::mi_option_set(15, 50);
        libmimalloc_sys::mi_option_set(43, 0);
    });
}

/// Prompts mimalloc to collect and purge unused pages back to the OS.
pub fn release_unused_memory_to_os() {
    unsafe {
        libmimalloc_sys::mi_collect(true);
    }
}
