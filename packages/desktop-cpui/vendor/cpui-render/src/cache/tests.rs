//! Tests of `Generations`.

use super::*;

impl<K: Hash + Eq + Copy, V> Generations<K, V> {
    pub(crate) fn len(&self) -> usize {
        self.new.len() + self.old.len()
    }
}

#[test]
fn generations_keep_what_was_just_used() {
    // Entries moved back from the old generation are not rebuilt.
    let mut cache: Generations<u32, u32> = Generations::new(2);
    let mut made = 0;
    let mut get = |cache: &mut Generations<u32, u32>, key: u32| {
        *cache.get_or_insert_with(
            key,
            |_| 1,
            || {
                made += 1;
                key * 10
            },
        )
    };
    assert_eq!(get(&mut cache, 1), 10);
    assert_eq!(get(&mut cache, 2), 20);
    assert_eq!(get(&mut cache, 3), 30);
    assert_eq!(get(&mut cache, 4), 40);
    assert_eq!(get(&mut cache, 1), 10);
    assert_eq!(get(&mut cache, 4), 40);
    assert_eq!(made, 4);
}

#[test]
fn a_spike_generation_does_not_keep_its_bucket_table() {
    let mut cache: Generations<u32, u32> = Generations::new(usize::MAX);
    for key in 0..1000 {
        cache.get_or_insert_with(key, |_| 0, || key);
    }
    let spike = cache.new.capacity();
    cache.swap();
    for key in 0..4 {
        cache.get_or_insert_with(key, |_| 0, || key);
    }
    cache.swap();
    assert!(cache.new.capacity() < spike, "{}", cache.new.capacity());
}

#[test]
fn per_frame_generations_keep_a_frame_larger_than_one_generation() {
    // 8 entries per frame, room for 4: only per-frame rotation hits from the second frame on.
    let frame = |cache: &mut Generations<u32, u32>, made: &mut usize| {
        for key in 0..8 {
            cache.get_or_insert_with(
                key,
                |_| 1,
                || {
                    *made += 1;
                    key
                },
            );
        }
    };
    let mut cache = Generations::per_frame(4);
    let mut made = 0;
    for _ in 0..3 {
        cache.new_frame();
        frame(&mut cache, &mut made);
    }
    assert_eq!(made, 8);

    // Four times the limit forces rotation within a frame.
    let mut cache = Generations::per_frame(1);
    let mut made = 0;
    for key in 0..10 {
        cache.get_or_insert_with(
            key,
            |_| 1,
            || {
                made += 1;
                key
            },
        );
    }
    assert!(cache.bytes <= 5);
}
