//! Built-in text of the framework.

/// The framework's own text, such as alert buttons and the touch edit menu.
///
/// Start from a built-in locale ([`Locale::en`], the default, [`Locale::zh_cn`],
/// [`Locale::zh_tw`], [`Locale::ja`], [`Locale::ko`]), one chosen by language
/// ([`Locale::for_language`], [`Locale::system`]), and set it with
/// [`Options::locale`](crate::Options::locale) or [`Ui::set_locale`](crate::Ui::set_locale).
/// Application text is not translated.
///
/// # Examples
///
/// ```
/// use cpui::{Locale, Options};
///
/// let mut locale = Locale::zh_cn();
/// locale.ok = "好";
/// let options = Options::new("笔记").locale(locale);
/// assert_eq!(options.locale.cancel, "取消");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Locale {
    /// Alert dialog confirm button.
    pub ok: &'static str,
    /// Alert dialog cancel button.
    pub cancel: &'static str,
    /// Edit menu: cut.
    pub cut: &'static str,
    /// Edit menu: copy.
    pub copy: &'static str,
    /// Edit menu: paste.
    pub paste: &'static str,
    /// Edit menu: select all.
    pub select_all: &'static str,
    /// Number input step-down button.
    pub decrease: &'static str,
    /// Number input step-up button.
    pub increase: &'static str,
    /// Text input clear button.
    pub clear: &'static str,
    /// Toast close button.
    pub close: &'static str,
    /// Password input: the button that shows the password.
    pub show_password: &'static str,
    /// Password input: the button that hides it again.
    pub hide_password: &'static str,
    /// Combobox search placeholder.
    pub search: &'static str,
    /// Combobox without matches.
    pub no_results: &'static str,
    /// Combobox: the row that creates the typed text as a new option, with `{text}`.
    pub create: &'static str,
    /// Month names, January first.
    pub months: [&'static str; 12],
    /// Short weekday names, Monday first.
    pub weekdays: [&'static str; 7],
    /// Calendar heading with `{month}` and `{year}`.
    pub month_heading: &'static str,
    /// Whether calendar weeks start on Sunday, not Monday.
    pub week_starts_on_sunday: bool,
    /// Calendar previous-month button.
    pub previous_month: &'static str,
    /// Calendar next-month button.
    pub next_month: &'static str,
    /// Whether a time input counts to 12 with a morning and afternoon, not to 24.
    pub twelve_hour_clock: bool,
    /// Whether the morning or afternoon comes before the time, not after it.
    pub day_period_first: bool,
    /// Morning on the 12-hour clock.
    pub am: &'static str,
    /// Afternoon on the 12-hour clock.
    pub pm: &'static str,
    /// Name of a time input's hours.
    pub hour: &'static str,
    /// Name of a time input's minutes.
    pub minute: &'static str,
    /// Name of a time input's choice between morning and afternoon.
    pub day_period: &'static str,
    /// Pagination: the group's name.
    pub pagination: &'static str,
    /// Pagination: the previous page button.
    pub previous_page: &'static str,
    /// Pagination: the next page button.
    pub next_page: &'static str,
    /// Pagination: a page button's name, with `{page}`.
    pub page: &'static str,
    /// Pagination: the current page's button name, with `{page}`.
    pub current_page: &'static str,
    /// Breadcrumb: the path's name.
    pub breadcrumb: &'static str,
    /// Steps: the list's name.
    pub steps: &'static str,
    /// Steps: a step that is done, with `{step}` for its name.
    pub step_done: &'static str,
    /// Steps: a step that failed, with `{step}` for its name.
    pub step_failed: &'static str,
    /// Empty date picker placeholder.
    pub pick_date: &'static str,
    /// Empty date range picker placeholder.
    pub pick_date_range: &'static str,
    /// The low thumb of a range slider.
    pub minimum: &'static str,
    /// The high thumb of a range slider.
    pub maximum: &'static str,
    /// Color picker: the saturation and brightness area.
    pub saturation_brightness: &'static str,
    /// Color picker: the hue bar.
    pub hue: &'static str,
    /// Color picker: the opacity bar.
    pub opacity: &'static str,
    /// File dialog title for opening files, where the system gives none (Linux).
    pub open_file: &'static str,
    /// File dialog title for choosing a folder, where the system gives none (Linux).
    pub open_folder: &'static str,
    /// File dialog title for saving, where the system gives none (Linux).
    pub save_file: &'static str,
}

impl Locale {
    /// Returns English text (default).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    ///
    /// assert_eq!(Locale::en().ok, "OK");
    /// assert_eq!(Locale::default(), Locale::en());
    /// ```
    pub const fn en() -> Locale {
        Locale {
            ok: "OK",
            cancel: "Cancel",
            cut: "Cut",
            copy: "Copy",
            paste: "Paste",
            select_all: "Select All",
            decrease: "Decrease",
            increase: "Increase",
            clear: "Clear",
            close: "Close",
            show_password: "Show password",
            hide_password: "Hide password",
            search: "Search…",
            no_results: "No results",
            create: "Create “{text}”",
            months: [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ],
            weekdays: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
            month_heading: "{month} {year}",
            week_starts_on_sunday: true,
            previous_month: "Previous month",
            next_month: "Next month",
            twelve_hour_clock: true,
            day_period_first: false,
            am: "AM",
            pm: "PM",
            hour: "Hour",
            minute: "Minute",
            day_period: "AM/PM",
            pagination: "Pagination",
            previous_page: "Previous page",
            next_page: "Next page",
            page: "Page {page}",
            current_page: "Page {page}, current",
            breadcrumb: "Breadcrumb",
            steps: "Steps",
            step_done: "{step}, done",
            step_failed: "{step}, failed",
            pick_date: "Pick a date",
            pick_date_range: "Pick a date range",
            minimum: "Minimum",
            maximum: "Maximum",
            saturation_brightness: "Saturation and brightness",
            hue: "Hue",
            opacity: "Opacity",
            open_file: "Open File",
            open_folder: "Open Folder",
            save_file: "Save File",
        }
    }

    /// Returns Simplified Chinese text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    ///
    /// assert_eq!(Locale::zh_cn().select_all, "全选");
    /// ```
    pub const fn zh_cn() -> Locale {
        Locale {
            ok: "确定",
            cancel: "取消",
            cut: "剪切",
            copy: "拷贝",
            paste: "粘贴",
            select_all: "全选",
            decrease: "减少",
            increase: "增加",
            clear: "清除",
            close: "关闭",
            show_password: "显示密码",
            hide_password: "隐藏密码",
            search: "搜索…",
            no_results: "没有匹配的选项",
            create: "创建“{text}”",
            months: [
                "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                "12月",
            ],
            weekdays: ["一", "二", "三", "四", "五", "六", "日"],
            month_heading: "{year}年{month}",
            week_starts_on_sunday: false,
            previous_month: "上个月",
            next_month: "下个月",
            twelve_hour_clock: false,
            day_period_first: true,
            am: "上午",
            pm: "下午",
            hour: "小时",
            minute: "分钟",
            day_period: "上午/下午",
            pagination: "分页",
            previous_page: "上一页",
            next_page: "下一页",
            page: "第 {page} 页",
            current_page: "第 {page} 页，当前页",
            breadcrumb: "面包屑导航",
            steps: "步骤",
            step_done: "{step}，已完成",
            step_failed: "{step}，失败",
            pick_date: "选择日期",
            pick_date_range: "选择日期范围",
            minimum: "最小值",
            maximum: "最大值",
            saturation_brightness: "饱和度和亮度",
            hue: "色相",
            opacity: "不透明度",
            open_file: "打开文件",
            open_folder: "打开文件夹",
            save_file: "保存文件",
        }
    }
}

impl Locale {
    /// Returns Traditional Chinese text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    ///
    /// assert_eq!(Locale::zh_tw().select_all, "全選");
    /// ```
    pub const fn zh_tw() -> Locale {
        Locale {
            ok: "確定",
            cancel: "取消",
            cut: "剪下",
            copy: "拷貝",
            paste: "貼上",
            select_all: "全選",
            decrease: "減少",
            increase: "增加",
            clear: "清除",
            close: "關閉",
            show_password: "顯示密碼",
            hide_password: "隱藏密碼",
            search: "搜尋…",
            no_results: "沒有符合的選項",
            create: "建立「{text}」",
            months: [
                "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                "12月",
            ],
            weekdays: ["一", "二", "三", "四", "五", "六", "日"],
            month_heading: "{year}年{month}",
            week_starts_on_sunday: true,
            previous_month: "上個月",
            next_month: "下個月",
            twelve_hour_clock: true,
            day_period_first: true,
            am: "上午",
            pm: "下午",
            hour: "小時",
            minute: "分鐘",
            day_period: "上午/下午",
            pagination: "分頁",
            previous_page: "上一頁",
            next_page: "下一頁",
            page: "第 {page} 頁",
            current_page: "第 {page} 頁，目前頁",
            breadcrumb: "麵包屑導覽",
            steps: "步驟",
            step_done: "{step}，已完成",
            step_failed: "{step}，失敗",
            pick_date: "選擇日期",
            pick_date_range: "選擇日期範圍",
            minimum: "最小值",
            maximum: "最大值",
            saturation_brightness: "飽和度與亮度",
            hue: "色相",
            opacity: "不透明度",
            open_file: "開啟檔案",
            open_folder: "開啟資料夾",
            save_file: "儲存檔案",
        }
    }

    /// Returns Japanese text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    ///
    /// assert_eq!(Locale::ja().cancel, "キャンセル");
    /// ```
    pub const fn ja() -> Locale {
        Locale {
            ok: "OK",
            cancel: "キャンセル",
            cut: "カット",
            copy: "コピー",
            paste: "ペースト",
            select_all: "すべてを選択",
            decrease: "減らす",
            increase: "増やす",
            clear: "消去",
            close: "閉じる",
            show_password: "パスワードを表示",
            hide_password: "パスワードを隠す",
            search: "検索…",
            no_results: "一致する項目はありません",
            create: "「{text}」を作成",
            months: [
                "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                "12月",
            ],
            weekdays: ["月", "火", "水", "木", "金", "土", "日"],
            month_heading: "{year}年{month}",
            week_starts_on_sunday: true,
            previous_month: "前の月",
            next_month: "次の月",
            twelve_hour_clock: false,
            day_period_first: true,
            am: "午前",
            pm: "午後",
            hour: "時",
            minute: "分",
            day_period: "午前/午後",
            pagination: "ページネーション",
            previous_page: "前のページ",
            next_page: "次のページ",
            page: "{page} ページ",
            current_page: "{page} ページ（現在）",
            breadcrumb: "パンくずリスト",
            steps: "ステップ",
            step_done: "{step}（完了）",
            step_failed: "{step}（失敗）",
            pick_date: "日付を選択",
            pick_date_range: "期間を選択",
            minimum: "最小値",
            maximum: "最大値",
            saturation_brightness: "彩度と明度",
            hue: "色相",
            opacity: "不透明度",
            open_file: "ファイルを開く",
            open_folder: "フォルダを開く",
            save_file: "ファイルを保存",
        }
    }

    /// Returns Korean text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    ///
    /// assert_eq!(Locale::ko().cancel, "취소");
    /// ```
    pub const fn ko() -> Locale {
        Locale {
            ok: "확인",
            cancel: "취소",
            cut: "오려두기",
            copy: "복사하기",
            paste: "붙여넣기",
            select_all: "모두 선택",
            decrease: "줄이기",
            increase: "늘리기",
            clear: "지우기",
            close: "닫기",
            show_password: "암호 보기",
            hide_password: "암호 숨기기",
            search: "검색…",
            no_results: "일치하는 항목 없음",
            create: "“{text}” 만들기",
            months: [
                "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월",
                "12월",
            ],
            weekdays: ["월", "화", "수", "목", "금", "토", "일"],
            month_heading: "{year}년 {month}",
            week_starts_on_sunday: true,
            previous_month: "이전 달",
            next_month: "다음 달",
            twelve_hour_clock: true,
            day_period_first: true,
            am: "오전",
            pm: "오후",
            hour: "시",
            minute: "분",
            day_period: "오전/오후",
            pagination: "페이지네이션",
            previous_page: "이전 페이지",
            next_page: "다음 페이지",
            page: "{page} 페이지",
            current_page: "{page} 페이지(현재)",
            breadcrumb: "이동 경로",
            steps: "단계",
            step_done: "{step}(완료)",
            step_failed: "{step}(실패)",
            pick_date: "날짜 선택",
            pick_date_range: "기간 선택",
            minimum: "최솟값",
            maximum: "최댓값",
            saturation_brightness: "채도 및 밝기",
            hue: "색상",
            opacity: "불투명도",
            open_file: "파일 열기",
            open_folder: "폴더 열기",
            save_file: "파일 저장",
        }
    }

    /// Returns the built-in locale for a language tag such as `"en-US"`, `"zh-Hans-CN"` or
    /// `"ja"`, or `None` when there is none for that language. Chinese tags with `Hant`, `TW`,
    /// `HK` or `MO` get Traditional Chinese; other Chinese tags get Simplified Chinese.
    ///
    /// Case is ignored, and `_` separates as `-` does, so `"zh_TW.UTF-8"` also works.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Locale;
    ///
    /// assert_eq!(Locale::for_language("zh-Hant-HK"), Some(Locale::zh_tw()));
    /// assert_eq!(Locale::for_language("ko-KR"), Some(Locale::ko()));
    /// assert_eq!(Locale::for_language("fr-FR"), None);
    /// ```
    pub fn for_language(tag: &str) -> Option<Locale> {
        // The tag itself, without a POSIX encoding (`.UTF-8`) or modifier (`@euro`).
        let tag = tag.split(['.', '@']).next().unwrap_or_default();
        let mut parts = tag.split(['-', '_']).map(str::to_ascii_lowercase);
        let language = parts.next()?;
        match language.as_str() {
            "en" => Some(Locale::en()),
            "ja" => Some(Locale::ja()),
            "ko" => Some(Locale::ko()),
            "zh" => {
                let mut traditional = false;
                for part in parts {
                    match part.as_str() {
                        "hans" => return Some(Locale::zh_cn()),
                        "hant" | "tw" | "hk" | "mo" => traditional = true,
                        _ => {}
                    }
                }
                Some(if traditional {
                    Locale::zh_tw()
                } else {
                    Locale::zh_cn()
                })
            }
            _ => None,
        }
    }

    /// Returns the built-in locale for the first of the system's
    /// [preferred languages](crate::preferred_languages) that has one, or English.
    ///
    /// Use it when the application's own text also follows the system language. An application
    /// written in one language should pass that language's locale instead, so that its dialogs
    /// do not mix two languages.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Locale, Options};
    ///
    /// let options = Options::new("Notes").locale(Locale::system());
    /// ```
    pub fn system() -> Locale {
        preferred_languages()
            .iter()
            .find_map(|tag| Locale::for_language(tag))
            .unwrap_or_default()
    }
}

/// Returns the languages the user prefers, most preferred first, as tags such as `"en-US"` or
/// `"zh-Hans-CN"`. Empty when the system does not say.
///
/// Read from the system's language settings on the desktop and phones, and from the browser on
/// the web. Use it to choose the application's own translations;
/// [`Locale::for_language`] chooses the framework's.
///
/// # Examples
///
/// ```
/// let chinese = cpui::preferred_languages().first().is_some_and(|tag| tag.starts_with("zh"));
/// let title = if chinese { "笔记" } else { "Notes" };
/// ```
pub fn preferred_languages() -> Vec<String> {
    sys_locale::get_locales().collect()
}

impl Default for Locale {
    fn default() -> Locale {
        Locale::en()
    }
}
