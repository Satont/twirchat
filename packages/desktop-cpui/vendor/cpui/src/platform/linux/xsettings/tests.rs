use super::*;

/// An `_XSETTINGS_SETTINGS` property: antialiasing on, a color, and a stripe order.
fn property(big: bool) -> Vec<u8> {
    let word = |n: u32| {
        if big {
            n.to_be_bytes()
        } else {
            n.to_le_bytes()
        }
    };
    let mut data = vec![u8::from(big), 0, 0, 0];
    data.extend(word(7));
    data.extend(word(3));
    let mut entry = |kind: u8, name: &str, value: &[u8]| {
        let len = name.len() as u16;
        data.extend([kind, 0]);
        data.extend(if big {
            len.to_be_bytes()
        } else {
            len.to_le_bytes()
        });
        data.extend(name.as_bytes());
        data.resize(data.len().next_multiple_of(4), 0);
        data.extend(word(0));
        data.extend(value);
    };
    entry(0, "Xft/Antialias", &word(1));
    entry(2, "Net/Accent", &[0; 8]);
    entry(1, "Xft/RGBA", &[&word(3)[..], b"bgr\0"].concat());
    data
}

#[test]
fn xsettings_come_before_the_x_resources() {
    let resources = "Xft.dpi:\t96\nXft.rgba:\trgb\nXft.hintstyle:\thintnone\n";
    for big in [false, true] {
        let data = property(big);
        let settings = settings_of(Some(&data), Some(resources.as_bytes()));
        let expected = DesktopTextSettings {
            antialias: Some(DesktopAntialias::Subpixel(SubpixelOrder::Bgr)),
            hinting: Some(false),
        };
        assert_eq!(settings, expected, "big endian: {big}");
        // A truncated property keeps what came before.
        for len in 0..data.len() {
            let _ = Xft::from_xsettings(&data[..len]);
        }
    }
    let off = settings_of(None, Some(b"Xft.antialias: false\nXft.rgba: rgb"));
    assert_eq!(off.antialias, Some(DesktopAntialias::None));
    assert_eq!(settings_of(None, None), DesktopTextSettings::default());
}
