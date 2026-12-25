use crate::model::Platform;

/// Complete 1-to-1 vector icon set extracted from `packages/desktop/src/gpuix/icons.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiIcon {
    // App shell
    Chat,
    Monitor,
    Bell,
    Globe,
    Link,
    Settings,
    ChevronLeft,
    ChevronRight,
    ChevronDown,

    // Window caption controls
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,

    // Common UI
    Plus,
    Close,
    Send,
    Smile,
    Users,
    Home,
    Reply,
    Copy,
    Check,
    Lock,
    Unlock,
    Search,
    Pause,
    Play,
    Music,
    Sliders,
    Bold,
    Type,
    Strike,
    List,
    Quote,
    Code,
    Pencil,
    Edit,
    Brush,
    Trash,
    Ban,
    ExternalLink,
    Refresh,
    MoreVertical,
    Grip,
    Clock,
    Calendar,
    Alert,
    Eye,
    ArrowDown,
    Download,
    Sparkle,
    Star,
    Pin,
    Gift,
    ChannelPoints,

    // Platform logos
    Twitch,
    YouTube,
    Kick,
    VkPlay,
}

impl UiIcon {
    pub const ALL: [UiIcon; 59] = [
        UiIcon::Chat,
        UiIcon::Monitor,
        UiIcon::Bell,
        UiIcon::Globe,
        UiIcon::Link,
        UiIcon::Settings,
        UiIcon::ChevronLeft,
        UiIcon::ChevronRight,
        UiIcon::ChevronDown,
        UiIcon::WindowMinimize,
        UiIcon::WindowMaximize,
        UiIcon::WindowRestore,
        UiIcon::WindowClose,
        UiIcon::Plus,
        UiIcon::Close,
        UiIcon::Send,
        UiIcon::Smile,
        UiIcon::Users,
        UiIcon::Home,
        UiIcon::Reply,
        UiIcon::Copy,
        UiIcon::Check,
        UiIcon::Lock,
        UiIcon::Unlock,
        UiIcon::Search,
        UiIcon::Pause,
        UiIcon::Play,
        UiIcon::Music,
        UiIcon::Sliders,
        UiIcon::Bold,
        UiIcon::Type,
        UiIcon::Strike,
        UiIcon::List,
        UiIcon::Quote,
        UiIcon::Code,
        UiIcon::Pencil,
        UiIcon::Edit,
        UiIcon::Brush,
        UiIcon::Trash,
        UiIcon::Ban,
        UiIcon::ExternalLink,
        UiIcon::Refresh,
        UiIcon::MoreVertical,
        UiIcon::Grip,
        UiIcon::Clock,
        UiIcon::Calendar,
        UiIcon::Alert,
        UiIcon::Eye,
        UiIcon::ArrowDown,
        UiIcon::Download,
        UiIcon::Sparkle,
        UiIcon::Star,
        UiIcon::Pin,
        UiIcon::Gift,
        UiIcon::ChannelPoints,
        UiIcon::Twitch,
        UiIcon::YouTube,
        UiIcon::Kick,
        UiIcon::VkPlay,
    ];

    pub const fn for_platform(platform: Platform) -> Self {
        match platform {
            Platform::Twitch => UiIcon::Twitch,
            Platform::YouTube => UiIcon::YouTube,
            Platform::Kick => UiIcon::Kick,
            Platform::VkPlay => UiIcon::VkPlay,
            Platform::Plugin => UiIcon::Sliders,
        }
    }

    pub fn svg(self) -> String {
        match self {
            UiIcon::Chat => stroke(
                r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />"#,
            ),
            UiIcon::Monitor => stroke(
                r#"<rect x="2" y="3" width="20" height="14" rx="2" /><path d="M8 21h8M12 17v4" />"#,
            ),
            UiIcon::Bell => stroke(
                r#"<path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9" /><path d="M13.73 21a2 2 0 0 1-3.46 0" />"#,
            ),
            UiIcon::Globe => stroke(
                r#"<circle cx="12" cy="12" r="10" /><line x1="2" y1="12" x2="22" y2="12" /><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" />"#,
            ),
            UiIcon::Link => stroke(
                r#"<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" /><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />"#,
            ),
            UiIcon::Settings => stroke(
                r#"<circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />"#,
            ),
            UiIcon::ChevronLeft => stroke(r#"<polyline points="15 18 9 12 15 6" />"#),
            UiIcon::ChevronRight => stroke(r#"<polyline points="9 18 15 12 9 6" />"#),
            UiIcon::ChevronDown => stroke(r#"<polyline points="6 9 12 15 18 9" />"#),

            UiIcon::WindowMinimize => caption_stroke(r#"<line x1="0.5" y1="5" x2="9.5" y2="5" />"#),
            UiIcon::WindowMaximize => {
                caption_stroke(r#"<rect x="1" y="1" width="8" height="8" rx="1" />"#)
            }
            UiIcon::WindowRestore => caption_stroke(
                r#"<rect x="1" y="3" width="6" height="6" rx="1" /><path d="M 3 3 V 1.5 A 0.5 0.5 0 0 1 3.5 1 H 8.5 A 0.5 0.5 0 0 1 9 1.5 V 6.5 A 0.5 0.5 0 0 1 8.5 7 H 7" />"#,
            ),
            UiIcon::WindowClose => caption_stroke(
                r#"<line x1="1" y1="1" x2="9" y2="9" /><line x1="9" y1="1" x2="1" y2="9" />"#,
            ),

            UiIcon::Plus => stroke(
                r#"<line x1="12" y1="5" x2="12" y2="19" /><line x1="5" y1="12" x2="19" y2="12" />"#,
            ),
            UiIcon::Close => stroke(
                r#"<line x1="18" y1="6" x2="6" y2="18" /><line x1="6" y1="6" x2="18" y2="18" />"#,
            ),
            UiIcon::Send => stroke(
                r#"<line x1="22" y1="2" x2="11" y2="13" /><polygon points="22 2 15 22 11 13 2 9 22 2" />"#,
            ),
            UiIcon::Smile => stroke(
                r#"<circle cx="12" cy="12" r="10" /><path d="M8 14s1.5 2 4 2 4-2 4-2" /><line x1="9" y1="9" x2="9.01" y2="9" /><line x1="15" y1="9" x2="15.01" y2="9" />"#,
            ),
            UiIcon::Users => stroke(
                r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" /><circle cx="9" cy="7" r="4" /><path d="M22 21v-2a4 4 0 0 0-3-3.87" /><path d="M16 3.13a4 4 0 0 1 0 7.75" />"#,
            ),
            UiIcon::Home => stroke(
                r#"<path d="M3 9l9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /><polyline points="9 22 9 12 15 12 15 22" />"#,
            ),
            UiIcon::Reply => stroke(
                r#"<polyline points="9 17 4 12 9 7" /><path d="M20 18v-2a4 4 0 0 0-4-4H4" />"#,
            ),
            UiIcon::Copy => stroke(
                r#"<rect x="9" y="9" width="13" height="13" rx="2" ry="2" /><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />"#,
            ),
            UiIcon::Check => stroke(r#"<polyline points="20 6 9 17 4 12" />"#),
            UiIcon::Lock => stroke(
                r#"<rect x="3" y="11" width="18" height="11" rx="2" ry="2" /><path d="M7 11V7a5 5 0 0 1 10 0v4" />"#,
            ),
            UiIcon::Unlock => stroke(
                r#"<rect x="3" y="11" width="18" height="11" rx="2" ry="2" /><path d="M7 11V7a5 5 0 0 1 9.9-1" />"#,
            ),
            UiIcon::Search => stroke(
                r#"<circle cx="11" cy="11" r="8" /><line x1="21" y1="21" x2="16.65" y2="16.65" />"#,
            ),
            UiIcon::Pause => stroke(
                r#"<line x1="8" y1="5" x2="8" y2="19" /><line x1="16" y1="5" x2="16" y2="19" />"#,
            ),
            UiIcon::Play => stroke(r#"<polygon points="6 3 20 12 6 21 6 3" />"#),
            UiIcon::Music => stroke(
                r#"<path d="M9 18V5l12-2v13" /><circle cx="6" cy="18" r="3" /><circle cx="18" cy="16" r="3" />"#,
            ),
            UiIcon::Sliders => stroke(
                r#"<line x1="4" y1="21" x2="4" y2="14" /><line x1="4" y1="10" x2="4" y2="3" /><line x1="12" y1="21" x2="12" y2="12" /><line x1="12" y1="8" x2="12" y2="3" /><line x1="20" y1="21" x2="20" y2="16" /><line x1="20" y1="12" x2="20" y2="3" /><line x1="1" y1="14" x2="7" y2="14" /><line x1="9" y1="8" x2="15" y2="8" /><line x1="17" y1="16" x2="23" y2="16" />"#,
            ),
            UiIcon::Bold => stroke(
                r#"<path d="M6 4h8a4 4 0 0 1 0 8H6z" /><path d="M6 12h9a4 4 0 0 1 0 8H6z" />"#,
            ),
            UiIcon::Type => stroke(
                r#"<polyline points="4 7 4 4 20 4 20 7" /><line x1="9" y1="20" x2="15" y2="20" /><line x1="12" y1="4" x2="12" y2="20" />"#,
            ),
            UiIcon::Strike => stroke(
                r#"<path d="M16 4H9a3 3 0 0 0-2.83 4" /><path d="M14 12a4 4 0 0 1 0 8H6" /><line x1="4" y1="12" x2="20" y2="12" />"#,
            ),
            UiIcon::List => stroke(
                r#"<line x1="8" y1="6" x2="21" y2="6" /><line x1="8" y1="12" x2="21" y2="12" /><line x1="8" y1="18" x2="21" y2="18" /><line x1="3" y1="6" x2="3.01" y2="6" /><line x1="3" y1="12" x2="3.01" y2="12" /><line x1="3" y1="18" x2="3.01" y2="18" />"#,
            ),
            UiIcon::Quote => stroke(
                r#"<path d="M3 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2H4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z" /><path d="M15 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2h-4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2h.75c0 2.25.25 4-2.75 4v3c0 1 0 1 1 1z" />"#,
            ),
            UiIcon::Code => stroke(
                r#"<polyline points="16 18 22 12 16 6" /><polyline points="8 6 2 12 8 18" />"#,
            ),
            UiIcon::Pencil => {
                stroke(r#"<path d="M17 3a2.828 2.828 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5L17 3z" />"#)
            }
            UiIcon::Edit => stroke(
                r#"<path d="M11 4H4a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7" /><path d="M18.5 2.5a2.121 2.121 0 0 1 3 3L12 15l-4 1 1-4 9.5-9.5z" />"#,
            ),
            UiIcon::Brush => stroke(
                r#"<path d="m9.06 11.9 8.07-8.06a2.85 2.85 0 1 1 4.03 4.03l-8.06 8.08" /><path d="M7.5 14.25c-1.5 0-2.75 1.25-2.75 2.75 0 1.38-1.12 2.5-2.5 2.5 1.15.77 2.52 1.25 4 1.25 2.76 0 5-2.24 5-5 0-1.5-1.25-2.75-2.75-2.75Z" />"#,
            ),
            UiIcon::Trash => stroke(
                r#"<polyline points="3 6 5 6 21 6" /><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />"#,
            ),
            UiIcon::Ban => stroke(
                r#"<circle cx="12" cy="12" r="10" /><line x1="4.93" y1="4.93" x2="19.07" y2="19.07" />"#,
            ),
            UiIcon::ExternalLink => stroke(
                r#"<path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" /><polyline points="15 3 21 3 21 9" /><line x1="10" y1="14" x2="21" y2="3" />"#,
            ),
            UiIcon::Refresh => stroke(
                r#"<polyline points="23 4 23 10 17 10" /><polyline points="1 20 1 14 7 14" /><path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15" />"#,
            ),
            UiIcon::MoreVertical => stroke(
                r#"<circle cx="12" cy="12" r="1" /><circle cx="12" cy="5" r="1" /><circle cx="12" cy="19" r="1" />"#,
            ),
            UiIcon::Grip => stroke(
                r#"<circle cx="9" cy="5" r="1" /><circle cx="15" cy="5" r="1" /><circle cx="9" cy="12" r="1" /><circle cx="15" cy="12" r="1" /><circle cx="9" cy="19" r="1" /><circle cx="15" cy="19" r="1" />"#,
            ),
            UiIcon::Clock => {
                stroke(r#"<circle cx="12" cy="12" r="10" /><polyline points="12 6 12 12 16 14" />"#)
            }
            UiIcon::Calendar => stroke(
                r#"<rect x="3" y="4" width="18" height="18" rx="2" ry="2" /><line x1="16" y1="2" x2="16" y2="6" /><line x1="8" y1="2" x2="8" y2="6" /><line x1="3" y1="10" x2="21" y2="10" />"#,
            ),
            UiIcon::Alert => stroke(
                r#"<path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" /><line x1="12" y1="9" x2="12" y2="13" /><line x1="12" y1="17" x2="12.01" y2="17" />"#,
            ),
            UiIcon::Eye => stroke(
                r#"<path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" /><circle cx="12" cy="12" r="3" />"#,
            ),
            UiIcon::ArrowDown => stroke(
                r#"<line x1="12" y1="5" x2="12" y2="19" /><polyline points="19 12 12 19 5 12" />"#,
            ),
            UiIcon::Download => stroke(
                r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><polyline points="7 10 12 15 17 10" /><line x1="12" y1="15" x2="12" y2="3" />"#,
            ),
            UiIcon::Sparkle => {
                fill(r#"<path d="M12 2l2.4 7.2L22 12l-7.6 2.8L12 22l-2.4-7.2L2 12l7.6-2.8z" />"#)
            }
            UiIcon::Star => stroke(
                r#"<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />"#,
            ),
            UiIcon::Pin => stroke(
                r#"<path d="M12 17v5" /><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />"#,
            ),
            UiIcon::Gift => stroke(
                r#"<rect x="3" y="8" width="18" height="4" rx="1" /><path d="M5 12v9h14v-9M12 8v13m0-13H8a2.5 2.5 0 1 1 2.5-2.5L12 8Zm0 0h4a2.5 2.5 0 1 0-2.5-2.5L12 8Z" />"#,
            ),
            UiIcon::ChannelPoints => {
                stroke(r#"<circle cx="12" cy="12" r="9" /><path d="m12 7 4 5-4 5-4-5 4-5Z" />"#)
            }

            UiIcon::Twitch => fill(
                r#"<path d="M11.571 4.714h1.715v5.143H11.57zm4.715 0H18v5.143h-1.714zM6 0L1.714 4.286v15.428h5.143V24l4.286-4.286h3.428L22.286 12V0zm14.571 11.143l-3.428 3.428h-3.429l-3 3v-3H6.857V1.714h13.714Z" />"#,
            ),
            UiIcon::YouTube => fill(
                r#"<path d="M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z" />"#,
            ),
            UiIcon::Kick => fill(
                r#"<path d="M1.333 0h8v5.333H12V2.667h2.667V0h8v8H20v2.667h-2.667v2.666H20V16h2.667v8h-8v-2.667H12v-2.666H9.333V24h-8Z" />"#,
            ),
            UiIcon::VkPlay => fill(
                r#"<path d="M4.5 2A2.5 2.5 0 0 0 2 4.5v15A2.5 2.5 0 0 0 4.5 22h15a2.5 2.5 0 0 0 2.5-2.5v-15A2.5 2.5 0 0 0 19.5 2h-15Zm4.25 4.75 8.5 5.25-8.5 5.25V6.75Z" />"#,
            ),
        }
    }
}

fn stroke(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"##
    )
}

fn caption_stroke(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="1" stroke-linecap="square" stroke-linejoin="miter">{body}</svg>"##
    )
}

fn fill(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000">{body}</svg>"##
    )
}
