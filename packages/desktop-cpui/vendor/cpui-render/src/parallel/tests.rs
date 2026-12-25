use super::*;

#[test]
fn bands_cover_every_row_exactly_once() {
    let (stride, rows) = (1 << 11, 2000);
    let mut px = vec![0u32; stride * rows + 7];
    let work = px.len();
    bands(&mut px, stride, 4, work, |first, band| {
        for (i, line) in band.chunks_mut(stride).enumerate() {
            for p in line {
                *p += (first + i) as u32 + 1;
            }
        }
    });
    for (y, line) in px.chunks(stride).enumerate() {
        assert!(line.iter().all(|&p| p == y as u32 + 1), "row {y}");
    }
}

#[test]
fn small_buffers_run_on_the_caller() {
    let caller = std::thread::current().id();
    let mut px = vec![0u32; 4096];
    bands(&mut px, 64, 4, 4096, |first, band| {
        assert_eq!((first, band.len()), (0, 4096));
        assert_eq!(std::thread::current().id(), caller);
    });
}

#[test]
fn concurrent_callers_all_finish() {
    let total = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..50 {
                    run(8, &|_| {
                        total.fetch_add(1, Ordering::Relaxed);
                    });
                }
            });
        }
    });
    assert_eq!(total.load(Ordering::Relaxed), 4 * 50 * 8);
}

/// A panic in any band reaches the submitter, and later jobs still complete.
#[test]
fn a_panic_in_any_band_reaches_the_caller() {
    use std::sync::atomic::AtomicUsize;
    for failing in 0..4 {
        let result = std::panic::catch_unwind(|| {
            run(4, &|index| {
                // Let every thread claim, so the failing band is not always the caller's.
                std::thread::sleep(std::time::Duration::from_millis(5));
                assert_ne!(index, failing, "band {failing} fails");
            });
        });
        assert!(
            result.is_err(),
            "the panic in band {failing} did not reach the caller"
        );
    }
    let done = AtomicUsize::new(0);
    run(8, &|_| {
        done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    assert_eq!(done.into_inner(), 8);
}

#[test]
fn moving_rows_in_bands_matches_a_serial_copy() {
    let (height, stride) = (1400, 2016);
    let initial: Vec<u32> = (0..height * stride).map(|i| i as u32).collect();
    let mut seam = Vec::new();
    for (columns, rows, dy) in [
        ((0, stride), 40..height - 37, -37),
        ((0, stride), 77..height, 37),
        ((17, 1952), 100..height - 120, -25),
        ((17, 1952), 125..height - 95, 25),
    ] {
        let mut moved = initial.clone();
        assert!(move_rows(
            &mut moved,
            stride,
            4,
            columns,
            rows.clone(),
            dy,
            &mut seam
        ));
        let mut expected = initial.clone();
        let (x0, width) = columns;
        let ys: Vec<usize> = if dy > 0 {
            rows.rev().collect()
        } else {
            rows.collect()
        };
        for y in ys {
            let from = (y as isize - dy as isize) as usize * stride + x0;
            expected.copy_within(from..from + width, y * stride + x0);
        }
        assert!(moved == expected, "{columns:?} by {dy}");
    }
}
