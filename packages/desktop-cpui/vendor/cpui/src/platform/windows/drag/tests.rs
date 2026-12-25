use std::path::PathBuf;

use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DV_E_FORMATETC, S_OK};
use windows::Win32::System::Com::{FORMATETC, IDataObject};
use windows::Win32::System::Ole::{CF_BITMAP, IDropSource};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};

use super::super::drop::{files_of, format, kinds_of, text_of};
use super::{Data, DragOut, Source};

#[test]
fn what_is_dragged_out_reads_as_what_a_window_takes_and_ends_as_the_system_asks() {
    let out = DragOut {
        text: Some("a\nb".into()),
        files: vec![PathBuf::from(r"C:\x\a.txt"), PathBuf::from(r"C:\x\ü b.txt")],
        later: None,
    };
    let data: IDataObject = Data::new(&out).into();

    // As another program, or this window's own drop target, reads it.
    let kinds = kinds_of(&data);
    assert!(kinds.files && !kinds.text, "files are not also text");
    assert_eq!(text_of(&data).as_deref(), Some("a\nb"));
    assert_eq!(files_of(&data), out.files);
    // SAFETY: a valid data object and format.
    let other = unsafe {
        data.QueryGetData(&FORMATETC {
            cfFormat: CF_BITMAP.0,
            ..format(0)
        })
    };
    assert_eq!(other, DV_E_FORMATETC);

    let source: IDropSource = Source.into();
    let keys = |held: bool| MODIFIERKEYS_FLAGS(if held { MK_LBUTTON.0 } else { 0 });
    // SAFETY: plain values.
    unsafe {
        assert_eq!(source.QueryContinueDrag(false, keys(true)), S_OK);
        assert_eq!(
            source.QueryContinueDrag(false, keys(false)),
            DRAGDROP_S_DROP
        );
        assert_eq!(
            source.QueryContinueDrag(true, keys(true)),
            DRAGDROP_S_CANCEL
        );
    }
}

#[test]
fn deferred_files_are_made_when_asked_for_not_when_asked_about() {
    let made = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = made.clone();
    let out = DragOut::files_later(1, move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        vec![PathBuf::from(r"C:\x\a.txt")]
    });
    let data: IDataObject = Data::new(&out).into();
    // Passing over a window only asks which formats there are.
    assert!(kinds_of(&data).files);
    assert_eq!(made.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert_eq!(files_of(&data), [PathBuf::from(r"C:\x\a.txt")]);
    assert_eq!(files_of(&data), [PathBuf::from(r"C:\x\a.txt")]);
    assert_eq!(made.load(std::sync::atomic::Ordering::Relaxed), 1);
}
