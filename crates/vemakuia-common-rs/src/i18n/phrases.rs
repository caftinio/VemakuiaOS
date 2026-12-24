// @generated — Complete VemakuiaOS UI phrase catalog & multi-language translator.
//
// Total phrases: 3411 (built-in English + Arabic; all other languages load from `.vemakuialang` packs).

use std::borrow::Cow;

use super::{current_locale, locales};

pub(super) struct PhraseEntry {
    pub(super) en: &'static str,
    pub(super) ar: &'static str,
}

impl PhraseEntry {
    #[inline]
    pub(super) const fn for_canonical(&self, code: &str) -> Option<&'static str> {
        let s = match code.as_bytes() {
            b"ar" => self.ar,
            _ => "",
        };
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Total number of English UI phrases registered in the static phrase table.
pub const PHRASE_COUNT: usize = 3411;

#[inline]
const fn is_phrase_supported_code(code: &str) -> bool {
    matches!(code.as_bytes(), b"ar")
}

/// Normalize common punctuation variants (`…` -> `...`, curly quotes -> ASCII, en-dash -> `-`)
/// into a stack buffer with zero heap allocation.
pub(super) fn normalize_stack<'a>(s: &str, buf: &'a mut [u8; 512]) -> Option<&'a str> {
    let mut len = 0usize;
    for ch in s.chars() {
        match ch {
            '\u{2026}' => {
                if len + 3 > buf.len() {
                    return None;
                }
                buf[len..len + 3].copy_from_slice(b"...");
                len += 3;
            }
            '\u{2019}' | '\u{2018}' => {
                if len + 1 > buf.len() {
                    return None;
                }
                buf[len] = b'\'';
                len += 1;
            }
            '\u{2013}' => {
                if len + 1 > buf.len() {
                    return None;
                }
                buf[len] = b'-';
                len += 1;
            }
            _ => {
                let n = ch.len_utf8();
                if len + n > buf.len() {
                    return None;
                }
                ch.encode_utf8(&mut buf[len..len + n]);
                len += n;
            }
        }
    }
    std::str::from_utf8(&buf[..len]).ok()
}

#[inline]
fn bsearch_in(table: &'static [PhraseEntry], key: &str) -> Option<&'static PhraseEntry> {
    table
        .binary_search_by(|entry| entry.en.cmp(key))
        .ok()
        .map(|idx| &table[idx])
}

#[inline]
fn bsearch(key: &str) -> Option<&'static PhraseEntry> {
    bsearch_in(PHRASES, key).or_else(|| bsearch_in(super::phrases_ext::EXT_PHRASES, key))
}

fn lookup_entry(en: &str) -> Option<&'static PhraseEntry> {
    if let Some(hit) = bsearch(en) {
        return Some(hit);
    }
    let trimmed = en.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() != en.len() {
        if let Some(hit) = bsearch(trimmed) {
            return Some(hit);
        }
    }
    if trimmed.contains(['\u{2026}', '\u{2019}', '\u{2018}', '\u{2013}']) {
        let mut buf = [0u8; 512];
        if let Some(norm) = normalize_stack(trimmed, &mut buf) {
            if let Some(hit) = bsearch(norm) {
                return Some(hit);
            }
        }
    }
    if trimmed.ends_with("...") && trimmed.len() <= 509 {
        let mut buf = [0u8; 512];
        let stem = &trimmed[..trimmed.len() - 3];
        buf[..stem.len()].copy_from_slice(stem.as_bytes());
        let ell = "\u{2026}".as_bytes();
        buf[stem.len()..stem.len() + ell.len()].copy_from_slice(ell);
        if let Ok(alt) = std::str::from_utf8(&buf[..stem.len() + ell.len()]) {
            if let Some(hit) = bsearch(alt) {
                return Some(hit);
            }
        }
    }
    None
}

/// `true` when `locale_code` has 100% full UI translation (built-in English/Arabic
/// or via an installed external `.vemakuialang` pack).
pub fn has_full_translation(locale_code: &str) -> bool {
    let canon = locales::resolve_locale(locale_code).code;
    canon == "en" || is_phrase_supported_code(canon) || super::packs::has_external_pack(canon)
}

#[inline]
fn lookup_for_canonical(code: &str, en: &str) -> Option<&'static str> {
    if code == "en" {
        return None;
    }
    let key = match en {
        "Fast Access" => "Quick access",
        "Pin to Fast Access" => "Pin to Quick access",
        "Unpin from Fast Access" => "Unpin from Quick access",
        other => other,
    };
    if is_phrase_supported_code(code) {
        return lookup_entry(key)?.for_canonical(code);
    }
    super::packs::lookup(code, key)
}

/// Translate an English static UI phrase using the active runtime locale (`current_locale()`).
///
/// Zero allocations, lock-free O(1) for `en` and O(log N) binary search otherwise.
#[inline]
pub fn tr(en: &'static str) -> &'static str {
    lookup_for_canonical(current_locale(), en).unwrap_or(en)
}

/// Translate an English static UI phrase for an explicit BCP-47 or POSIX locale tag.
///
/// Blocked (`ru*`), unknown, or English locales cleanly return `en` with zero allocations.
#[inline]
pub fn tr_locale(locale_code: &str, en: &'static str) -> &'static str {
    lookup_for_canonical(locales::resolve_locale(locale_code).code, en).unwrap_or(en)
}

/// Translate a dynamic English `&str` label using the active runtime locale (`current_locale()`).
#[inline]
pub fn tr_dyn<'a>(en: &'a str) -> Cow<'a, str> {
    tr_dyn_locale(current_locale(), en)
}

/// Translate a dynamic English `&str` label for an explicit BCP-47 or POSIX locale tag.
#[inline]
pub fn tr_dyn_locale<'a>(locale_code: &str, en: &'a str) -> Cow<'a, str> {
    match lookup_for_canonical(locales::resolve_locale(locale_code).code, en) {
        Some(translated) => Cow::Borrowed(translated),
        None => Cow::Borrowed(en),
    }
}

pub(super) const PHRASES: &[PhraseEntry] = &[
    PhraseEntry {
        en: "  (calculating...)",
        ar: "  (جارٍ الحساب...)",
    },
    PhraseEntry {
        en: " Sample ",
        ar: " عينة ",
    },
    PhraseEntry {
        en: " · Secured",
        ar: " · مؤمّن",
    },
    PhraseEntry {
        en: "% Utilization",
        ar: "% الاستخدام",
    },
    PhraseEntry {
        en: "(Empty)",
        ar: "(فارغ)",
    },
    PhraseEntry {
        en: "(No saved icon layouts yet)",
        ar: "(لا توجد تخطيطات أيقونات محفوظة بعد)",
    },
    PhraseEntry {
        en: "(No title)",
        ar: "(بلا عنوان)",
    },
    PhraseEntry {
        en: "(Not set)",
        ar: "(غير معيّن)",
    },
    PhraseEntry {
        en: "(no name in EDID)",
        ar: "(لا يوجد اسم في EDID)",
    },
    PhraseEntry {
        en: "(none)",
        ar: "(بلا)",
    },
    PhraseEntry {
        en: "(not mounted)",
        ar: "(غير موصول)",
    },
    PhraseEntry {
        en: "+ Add",
        ar: "+ إضافة",
    },
    PhraseEntry {
        en: "+ Add layout…",
        ar: "+ إضافة تخطيط…",
    },
    PhraseEntry {
        en: "+ Create Theme",
        ar: "+ إنشاء سمة",
    },
    PhraseEntry {
        en: ", Turbo off",
        ar: "، Turbo متوقف",
    },
    PhraseEntry {
        en: ", Turbo on",
        ar: "، Turbo مفعّل",
    },
    PhraseEntry {
        en: ", at boot (AC only)",
        ar: "، عند الإقلاع (التيار المتصل فقط)",
    },
    PhraseEntry {
        en: "0 (Normal)",
        ar: "0 (عادي)",
    },
    PhraseEntry {
        en: "0 (Off)",
        ar: "0 (إيقاف)",
    },
    PhraseEntry {
        en: "0 = daylight colours (6500 K), 100 = the warmest (2000 K).",
        ar: "0 = ألوان ضوء النهار (6500 K)، 100 = الأكثر دفئاً (2000 K).",
    },
    PhraseEntry {
        en: "0 = never. Lock now: Win+L.",
        ar: "0 = أبداً. القفل الآن: Win+L.",
    },
    PhraseEntry {
        en: "0 errors",
        ar: "0 أخطاء",
    },
    PhraseEntry {
        en: "0 px = razor-sharp seamless flush tiles; increase for clean spacing between tiled windows.",
        ar: "0 px = تجانب متلاصق تماماً بلا فواصل؛ زد القيمة لإضافة تباعد بين النوافذ المتجانبة.",
    },
    PhraseEntry {
        en: "01:05 PM",
        ar: "01:05 م",
    },
    PhraseEntry {
        en: "1 GPU detected",
        ar: "تم اكتشاف GPU واحد",
    },
    PhraseEntry {
        en: "1 day",
        ar: "يوم واحد",
    },
    PhraseEntry {
        en: "1 hour",
        ar: "ساعة واحدة",
    },
    PhraseEntry {
        en: "1 minute",
        ar: "دقيقة واحدة",
    },
    PhraseEntry {
        en: "1-Click Full PC Checkup (USB, Display, CPU, RAM & GPU)",
        ar: "فحص شامل للكمبيوتر بنقرة واحدة (USB والشاشة وCPU وRAM وGPU)",
    },
    PhraseEntry {
        en: "1-click Code Mode (Plain / Code) with syntax highlighting, line numbers, JSON formatter, and split Markdown preview",
        ar: "وضع البرمجة بنقرة واحدة (عادي / برمجي) مع تمييز الصيغ وأرقام الأسطر ومنسّق JSON ومعاينة Markdown المنقسمة",
    },
    PhraseEntry {
        en: "1-click complete desktop themes",
        ar: "سمات سطح مكتب كاملة بنقرة واحدة",
    },
    PhraseEntry {
        en: "1.5 Mbps (USB Low-Speed) — capped at 125 Hz",
        ar: "1.5 Mbps (USB منخفض السرعة) — محدود عند 125 Hz",
    },
    PhraseEntry {
        en: "10 bpc",
        ar: "10 bpc",
    },
    PhraseEntry {
        en: "10 minutes",
        ar: "10 دقائق",
    },
    PhraseEntry {
        en: "100% (Recommended)",
        ar: "100% (موصى به)",
    },
    PhraseEntry {
        en: "100% (full)",
        ar: "100% (كامل)",
    },
    PhraseEntry {
        en: "12 Mbps (USB 1.1 Full-Speed) — capped at 1000 Hz",
        ar: "12 Mbps (USB 1.1 كامل السرعة) — محدود عند 1000 Hz",
    },
    PhraseEntry {
        en: "12-hour (AM / PM)",
        ar: "12 ساعة (ص / م)",
    },
    PhraseEntry {
        en: "12-hour (AM/PM)",
        ar: "12 ساعة (ص/م)",
    },
    PhraseEntry {
        en: "12-hour default (AM/PM)",
        ar: "افتراضي 12 ساعة (ص/م)",
    },
    PhraseEntry {
        en: "120 fps",
        ar: "120 fps",
    },
    PhraseEntry {
        en: "144 FPS",
        ar: "144 FPS",
    },
    PhraseEntry {
        en: "15 minutes",
        ar: "15 دقيقة",
    },
    PhraseEntry {
        en: "160 fps",
        ar: "160 fps",
    },
    PhraseEntry {
        en: "2 hours",
        ar: "ساعتان",
    },
    PhraseEntry {
        en: "2 minutes",
        ar: "دقيقتان",
    },
    PhraseEntry {
        en: "2 x 2 Quad Grid",
        ar: "شبكة رباعية 2 × 2",
    },
    PhraseEntry {
        en: "20 FPS",
        ar: "20 FPS",
    },
    PhraseEntry {
        en: "200% (Recommended)",
        ar: "200% (موصى به)",
    },
    PhraseEntry {
        en: "24 px (small)",
        ar: "24 px (صغير)",
    },
    PhraseEntry {
        en: "24-hour default",
        ar: "افتراضي 24 ساعة",
    },
    PhraseEntry {
        en: "24h / 12h clock",
        ar: "ساعة 24 س / 12 س",
    },
    PhraseEntry {
        en: "3 Columns (33 / 33 / 33)",
        ar: "3 أعمدة (33 / 33 / 33)",
    },
    PhraseEntry {
        en: "3 x 2 Six-Zone Grid",
        ar: "شبكة سداسية المناطق 3 × 2",
    },
    PhraseEntry {
        en: "30 FPS",
        ar: "30 FPS",
    },
    PhraseEntry {
        en: "30 minutes",
        ar: "30 دقيقة",
    },
    PhraseEntry {
        en: "32 px (standard)",
        ar: "32 px (قياسي)",
    },
    PhraseEntry {
        en: "48 px (large)",
        ar: "48 px (كبير)",
    },
    PhraseEntry {
        en: "480 Mbps (USB 2.0 High-Speed)",
        ar: "480 Mbps (USB 2.0 عالي السرعة)",
    },
    PhraseEntry {
        en: "5 minutes",
        ar: "5 دقائق",
    },
    PhraseEntry {
        en: "50 / 50 Split",
        ar: "تقسيم 50 / 50",
    },
    PhraseEntry {
        en: "6 bpc",
        ar: "6 bpc",
    },
    PhraseEntry {
        en: "6 hours",
        ar: "6 ساعات",
    },
    PhraseEntry {
        en: "60 FPS",
        ar: "60 FPS",
    },
    PhraseEntry {
        en: "60 fps",
        ar: "60 fps",
    },
    PhraseEntry {
        en: "60 seconds",
        ar: "60 ثانية",
    },
    PhraseEntry {
        en: "64 px (extra large)",
        ar: "64 بكسل (كبير جداً)",
    },
    PhraseEntry {
        en: "7-Zip Archive",
        ar: "أرشيف 7-Zip",
    },
    PhraseEntry {
        en: "7Z Archive",
        ar: "أرشيف 7Z",
    },
    PhraseEntry {
        en: "8 bpc",
        ar: "8 bpc",
    },
    PhraseEntry {
        en: "8 bpc (HDMI deep colour off)",
        ar: "8 bpc (إيقاف عمق ألوان HDMI)",
    },
    PhraseEntry {
        en: "96 px (huge)",
        ar: "96 بكسل (ضخم)",
    },
    PhraseEntry {
        en: "< Prev",
        ar: "< السابق",
    },
    PhraseEntry {
        en: "<All Processors>",
        ar: "<كل المعالجات>",
    },
    PhraseEntry {
        en: "A classic plain text editor that opens any text file without altering its bytes.",
        ar: "محرر نصوص عادي كلاسيكي يفتح أي ملف نصي دون تغيير بايتاته.",
    },
    PhraseEntry {
        en: "A new size applies to newly opened apps right away, and to everything after you sign out and back in.",
        ar: "ينطبق الحجم الجديد على التطبيقات المفتوحة حديثاً فوراً، وعلى كل شيء بعد تسجيل الخروج والدخول مجدداً.",
    },
    PhraseEntry {
        en: "A quicker tap switches without showing it; 0 = show at once.",
        ar: "النقرة الأسرع تبدّل دون إظهاره؛ 0 = إظهار فوراً.",
    },
    PhraseEntry {
        en: "A window that looks like the lock screen; it asks for no password.",
        ar: "نافذة تشبه شاشة القفل؛ لا تطلب كلمة مرور.",
    },
    PhraseEntry {
        en: "AT-SPI2 Accessibility Bridge",
        ar: "جسر إمكانية الوصول AT-SPI2",
    },
    PhraseEntry {
        en: "AV1",
        ar: "AV1",
    },
    PhraseEntry {
        en: "AVI File",
        ar: "ملف AVI",
    },
    PhraseEntry {
        en: "About",
        ar: "حول",
    },
    PhraseEntry {
        en: "About & System",
        ar: "حول والنظام",
    },
    PhraseEntry {
        en: "About (F1)",
        ar: "حول (F1)",
    },
    PhraseEntry {
        en: "About / Shortcuts (F1)",
        ar: "حول / الاختصارات (F1)",
    },
    PhraseEntry {
        en: "About 5 seconds",
        ar: "حوالي 5 ثوانٍ",
    },
    PhraseEntry {
        en: "About Notepad",
        ar: "حول المفكرة",
    },
    PhraseEntry {
        en: "About VEMAKUIA Settings",
        ar: "حول إعدادات VEMAKUIA",
    },
    PhraseEntry {
        en: "Above normal",
        ar: "أعلى من العادي",
    },
    PhraseEntry {
        en: "Above the taskbar clock",
        ar: "فوق ساعة شريط المهام",
    },
    PhraseEntry {
        en: "Accel",
        ar: "التسارع",
    },
    PhraseEntry {
        en: "Acceleration profile:",
        ar: "ملف تعريف التسارع:",
    },
    PhraseEntry {
        en: "Accent",
        ar: "لون التمييز",
    },
    PhraseEntry {
        en: "Accent colour",
        ar: "لون التمييز",
    },
    PhraseEntry {
        en: "Accent colour on taskbar and title bars",
        ar: "لون التمييز على شريط المهام وأشرطة العنوان",
    },
    PhraseEntry {
        en: "Accessed:",
        ar: "آخر وصول:",
    },
    PhraseEntry {
        en: "Accessibility",
        ar: "إمكانية الوصول",
    },
    PhraseEntry {
        en: "Accessories",
        ar: "البرامج الملحقة",
    },
    PhraseEntry {
        en: "Account",
        ar: "الحساب",
    },
    PhraseEntry {
        en: "Account picture",
        ar: "صورة الحساب",
    },
    PhraseEntry {
        en: "Account type",
        ar: "نوع الحساب",
    },
    PhraseEntry {
        en: "Accounts",
        ar: "الحسابات",
    },
    PhraseEntry {
        en: "Acres",
        ar: "فدان",
    },
    PhraseEntry {
        en: "Action Center",
        ar: "مركز الإجراءات",
    },
    PhraseEntry {
        en: "Actions",
        ar: "الإجراءات",
    },
    PhraseEntry {
        en: "Active",
        ar: "نشط",
    },
    PhraseEntry {
        en: "Active GPU sync target",
        ar: "هدف مزامنة معالج الرسوميات النشط",
    },
    PhraseEntry {
        en: "Active XKB layouts",
        ar: "تخطيطات XKB النشطة",
    },
    PhraseEntry {
        en: "Active buses",
        ar: "النواقل النشطة",
    },
    PhraseEntry {
        en: "Active keyboard layouts",
        ar: "تخطيطات لوحة المفاتيح النشطة",
    },
    PhraseEntry {
        en: "Active limit",
        ar: "الحد النشط",
    },
    PhraseEntry {
        en: "Active preset glow behind Start logo",
        ar: "توهج الإعداد المسبق النشط خلف شعار ابدأ",
    },
    PhraseEntry {
        en: "Active shell locale",
        ar: "اللغة المحلية النشطة للواجهة",
    },
    PhraseEntry {
        en: "Active system LANG",
        ar: "متغير LANG النشط للنظام",
    },
    PhraseEntry {
        en: "Active time",
        ar: "وقت النشاط",
    },
    PhraseEntry {
        en: "Active window accent border",
        ar: "حدود تمييز النافذة النشطة",
    },
    PhraseEntry {
        en: "Active: None shown",
        ar: "النشط: لا يوجد معروض",
    },
    PhraseEntry {
        en: "Adapter:",
        ar: "المحول:",
    },
    PhraseEntry {
        en: "Adapters",
        ar: "المحولات",
    },
    PhraseEntry {
        en: "Adaptive",
        ar: "تكيفي",
    },
    PhraseEntry {
        en: "Adaptive (0)",
        ar: "تكيفي (0)",
    },
    PhraseEntry {
        en: "Add",
        ar: "إضافة",
    },
    PhraseEntry {
        en: "Add or change layouts and the switch shortcut.",
        ar: "إضافة التخطيطات أو تغييرها واختصار التبديل.",
    },
    PhraseEntry {
        en: "Add printers, manage print queues, set default printer.",
        ar: "إضافة طابعات وإدارة قوائم انتظار الطباعة وتعيين الطابعة الافتراضية.",
    },
    PhraseEntry {
        en: "Add someone else",
        ar: "إضافة شخص آخر",
    },
    PhraseEntry {
        en: "Add someone else to this PC",
        ar: "إضافة شخص آخر إلى هذا الكمبيوتر",
    },
    PhraseEntry {
        en: "Add to folder",
        ar: "إضافة إلى مجلد",
    },
    PhraseEntry {
        en: "Additional mouse options (Mouse Properties)",
        ar: "خيارات الماوس الإضافية (خصائص الماوس)",
    },
    PhraseEntry {
        en: "Additional power settings",
        ar: "إعدادات الطاقة الإضافية",
    },
    PhraseEntry {
        en: "Additional taskbar options.",
        ar: "خيارات شريط المهام الإضافية.",
    },
    PhraseEntry {
        en: "Adds Fcitx5 Chinese input methods, GTK/Qt IME bridges, and Noto CJK fonts.",
        ar: "يضيف أساليب إدخال Fcitx5 الصينية، وجسور GTK/Qt IME، وخطوط Noto CJK.",
    },
    PhraseEntry {
        en: "Adds Fcitx5 Hangul Korean IME, GTK/Qt IME bridges, and Noto CJK fonts.",
        ar: "يضيف أسلوب إدخال Fcitx5 Hangul الكوري، وجسور GTK/Qt IME، وخطوط Noto CJK.",
    },
    PhraseEntry {
        en: "Adds Fcitx5 Mozc Japanese IME, GTK/Qt IME bridges, and Noto CJK fonts.",
        ar: "يضيف أسلوب إدخال Fcitx5 Mozc الياباني، وجسور GTK/Qt IME، وخطوط Noto CJK.",
    },
    PhraseEntry {
        en: "Adds Fcitx5 Unikey input method and GTK/Qt IME bridges.",
        ar: "يضيف أسلوب إدخال Fcitx5 Unikey وجسور GTK/Qt IME.",
    },
    PhraseEntry {
        en: "Adds Noto Core & Extra font families for full complex-script shaping and glyphs.",
        ar: "يضيف عائلات خطوط Noto Core و Extra لتشكيل النصوص المعقدة والرموز بالكامل.",
    },
    PhraseEntry {
        en: "Adjust UI scaling (100%–300%) and resolution.",
        ar: "ضبط مقياس واجهة المستخدم (100%–300%) والدقة.",
    },
    PhraseEntry {
        en: "Adjust date/time",
        ar: "ضبط التاريخ/الوقت",
    },
    PhraseEntry {
        en: "Adjust primary button, pointer speed, middle-click paste, and scroll wheel sensitivity.",
        ar: "ضبط الزر الأساسي، وسرعة المؤشر، واللصق بالزر الأوسط، وحساسية عجلة التمرير.",
    },
    PhraseEntry {
        en: "Adjusts how fast the mouse pointer moves across the screen.",
        ar: "يضبط سرعة تحرك مؤشر الماوس عبر الشاشة.",
    },
    PhraseEntry {
        en: "Administrative Tools",
        ar: "الأدوات الإدارية",
    },
    PhraseEntry {
        en: "Administrative task blocked",
        ar: "تم حظر المهمة الإدارية",
    },
    PhraseEntry {
        en: "Administrator",
        ar: "مسؤول",
    },
    PhraseEntry {
        en: "Advanced",
        ar: "خيارات متقدمة",
    },
    PhraseEntry {
        en: "Advanced Sharing...",
        ar: "مشاركة متقدمة...",
    },
    PhraseEntry {
        en: "Advanced display",
        ar: "عرض متقدم",
    },
    PhraseEntry {
        en: "Advanced display settings",
        ar: "إعدادات العرض المتقدمة",
    },
    PhraseEntry {
        en: "Advanced settings",
        ar: "إعدادات متقدمة",
    },
    PhraseEntry {
        en: "Advanced sharing settings",
        ar: "إعدادات المشاركة المتقدمة",
    },
    PhraseEntry {
        en: "Advanced sound options",
        ar: "خيارات الصوت المتقدمة",
    },
    PhraseEntry {
        en: "Advanced system settings",
        ar: "إعدادات النظام المتقدمة",
    },
    PhraseEntry {
        en: "Affinity:",
        ar: "الارتباط:",
    },
    PhraseEntry {
        en: "Airplane mode",
        ar: "وضع الطيران",
    },
    PhraseEntry {
        en: "Airy morning mist surfaces with deep slate text and soft periwinkle accents",
        ar: "أسطح ضباب الصباح الخفيف مع نص أردوازي داكن ولمسات بنفسجية ناعمة",
    },
    PhraseEntry {
        en: "Albania - Lek",
        ar: "ألبانيا - ليك",
    },
    PhraseEntry {
        en: "Algeria - Dinar",
        ar: "الجزائر - دينار",
    },
    PhraseEntry {
        en: "Alias",
        ar: "اسم مستعار",
    },
    PhraseEntry {
        en: "Align icons to grid",
        ar: "محاذاة الأيقونات مع الشبكة",
    },
    PhraseEntry {
        en: "Align to grid",
        ar: "محاذاة مع الشبكة",
    },
    PhraseEntry {
        en: "All (10)",
        ar: "الكل (10)",
    },
    PhraseEntry {
        en: "All Apps",
        ar: "كافة التطبيقات",
    },
    PhraseEntry {
        en: "All Files",
        ar: "كافة الملفات",
    },
    PhraseEntry {
        en: "All Programs",
        ar: "كافة البرامج",
    },
    PhraseEntry {
        en: "All Programs category icons",
        ar: "أيقونات فئات كافة البرامج",
    },
    PhraseEntry {
        en: "All apps",
        ar: "كافة التطبيقات",
    },
    PhraseEntry {
        en: "All day",
        ar: "طوال اليوم",
    },
    PhraseEntry {
        en: "All disk drives:",
        ar: "كافة محركات الأقراص:",
    },
    PhraseEntry {
        en: "All files",
        ar: "كافة الملفات",
    },
    PhraseEntry {
        en: "All files (*.*)",
        ar: "كافة الملفات (*.*)",
    },
    PhraseEntry {
        en: "All four corners of floating windows; maximized, snapped and full-screen windows stay square.",
        ar: "الزوايا الأربع للنوافذ العائمة؛ تبقى النوافذ المكبّرة والمثبّتة وملء الشاشة مربعة.",
    },
    PhraseEntry {
        en: "All processors",
        ar: "كافة المعالجات",
    },
    PhraseEntry {
        en: "All settings",
        ar: "كافة الإعدادات",
    },
    PhraseEntry {
        en: "Allow & Run AppImage",
        ar: "السماح وتشغيل AppImage",
    },
    PhraseEntry {
        en: "Allow Flipping",
        ar: "السماح بالقلب (Flipping)",
    },
    PhraseEntry {
        en: "Allow Flipping (driver)",
        ar: "السماح بالقلب (التعريف)",
    },
    PhraseEntry {
        en: "Allow Flipping is off: full-screen OpenGL frames are copied instead of page-flipped.",
        ar: "السماح بالقلب متوقف: يتم نسخ إطارات OpenGL بملء الشاشة بدلاً من قلب الصفحات.",
    },
    PhraseEntry {
        en: "Allow an app through firewall",
        ar: "السماح لتطبيق عبر جدار الحماية",
    },
    PhraseEntry {
        en: "Allowed Range",
        ar: "النطاق المسموح به",
    },
    PhraseEntry {
        en: "Allowed range",
        ar: "النطاق المسموح به",
    },
    PhraseEntry {
        en: "Alt + Shift (on release)",
        ar: "Alt + Shift (عند التحرير)",
    },
    PhraseEntry {
        en: "Alt+Tab switcher",
        ar: "مبدّل Alt+Tab",
    },
    PhraseEntry {
        en: "Alt+Tab switcher settings",
        ar: "إعدادات مبدّل Alt+Tab",
    },
    PhraseEntry {
        en: "Alternate Select",
        ar: "تحديد بديل",
    },
    PhraseEntry {
        en: "Always",
        ar: "دائماً",
    },
    PhraseEntry {
        en: "Always Awake",
        ar: "مستيقظ دائماً",
    },
    PhraseEntry {
        en: "Always Awake (on)",
        ar: "مستيقظ دائماً (مفعّل)",
    },
    PhraseEntry {
        en: "Always Show Keyboard Focus Rings",
        ar: "إظهار حلقات تركيز لوحة المفاتيح دائماً",
    },
    PhraseEntry {
        en: "Always ask before ending a task",
        ar: "السؤال دائماً قبل إنهاء مهمة",
    },
    PhraseEntry {
        en: "Always on top",
        ar: "دائماً في المقدمة",
    },
    PhraseEntry {
        en: "Always show all icons in the notification area",
        ar: "إظهار كافة الأيقونات في منطقة الإعلام دائماً",
    },
    PhraseEntry {
        en: "Always use this app to open files of this type",
        ar: "استخدام هذا التطبيق دائماً لفتح الملفات من هذا النوع",
    },
    PhraseEntry {
        en: "Always, hide labels",
        ar: "دائماً، مع إخفاء التسميات",
    },
    PhraseEntry {
        en: "Amber Dusk",
        ar: "غسق كهرماني",
    },
    PhraseEntry {
        en: "Ambient Hue-Shift",
        ar: "تدرّج لوني محيطي",
    },
    PhraseEntry {
        en: "Ambient hue shift",
        ar: "تدرّج لوني محيطي",
    },
    PhraseEntry {
        en: "Ambient wallpaper hue shift",
        ar: "تدرّج لوني محيطي للخلفية",
    },
    PhraseEntry {
        en: "Analyze wait chain",
        ar: "تحليل سلسلة الانتظار",
    },
    PhraseEntry {
        en: "Angle",
        ar: "الزاوية",
    },
    PhraseEntry {
        en: "Animation speed",
        ar: "سرعة الحركة",
    },
    PhraseEntry {
        en: "Answers",
        ar: "الردود",
    },
    PhraseEntry {
        en: "App Installer",
        ar: "مثبّت التطبيقات",
    },
    PhraseEntry {
        en: "App Store",
        ar: "متجر التطبيقات",
    },
    PhraseEntry {
        en: "App buttons",
        ar: "أزرار التطبيقات",
    },
    PhraseEntry {
        en: "App history",
        ar: "محفوظات التطبيقات",
    },
    PhraseEntry {
        en: "App options",
        ar: "خيارات التطبيق",
    },
    PhraseEntry {
        en: "App volume and device preferences",
        ar: "تفضيلات مستوى صوت التطبيق والأجهزة",
    },
    PhraseEntry {
        en: "Appearance",
        ar: "المظهر",
    },
    PhraseEntry {
        en: "Appearance & Preview",
        ar: "المظهر والمعاينة",
    },
    PhraseEntry {
        en: "Appearance Studio",
        ar: "استوديو المظهر",
    },
    PhraseEntry {
        en: "Application",
        ar: "التطبيق",
    },
    PhraseEntry {
        en: "Application Shortcut",
        ar: "اختصار تطبيق",
    },
    PhraseEntry {
        en: "Application default (wheel scaling off)",
        ar: "الافتراضي للتطبيق (إيقاف تحجيم العجلة)",
    },
    PhraseEntry {
        en: "Applies in Modern grid layout. Turn off for full-grid mode (Pinned apps fill 100% of the card).",
        ar: "يُطبّق في تخطيط الشبكة الحديثة. أوقفه لوضع الشبكة الكاملة (تملأ التطبيقات المثبتة 100% من البطاقة).",
    },
    PhraseEntry {
        en: "Apply",
        ar: "تطبيق",
    },
    PhraseEntry {
        en: "Apply CPU Clocks",
        ar: "تطبيق ترددات المعالج",
    },
    PhraseEntry {
        en: "Apply Clocks",
        ar: "تطبيق الترددات",
    },
    PhraseEntry {
        en: "Apply at boot (AC power only — skips automatically on laptop battery)",
        ar: "التطبيق عند الإقلاع (التيار الكهربائي فقط — يُتخطى تلقائيًا على بطارية المحمول)",
    },
    PhraseEntry {
        en: "Apply change",
        ar: "تطبيق التغيير",
    },
    PhraseEntry {
        en: "Apply the current folder view to all folders, or reset saved views.",
        ar: "تطبيق عرض المجلد الحالي على جميع المجلدات، أو إعادة تعيين طرق العرض المحفوظة.",
    },
    PhraseEntry {
        en: "Apply to Folders",
        ar: "تطبيق على المجلدات",
    },
    PhraseEntry {
        en: "Applying CPU clocks… confirm the password prompt (Polkit) if one appears.",
        ar: "جارٍ تطبيق ترددات المعالج… أكّد موجه كلمة المرور (Polkit) إذا ظهر.",
    },
    PhraseEntry {
        en: "Applying GPU settings… confirm the password prompt (Polkit) if one appears.",
        ar: "جارٍ تطبيق إعدادات معالج الرسوميات… أكّد موجه كلمة المرور (Polkit) إذا ظهر.",
    },
    PhraseEntry {
        en: "Apps",
        ar: "التطبيقات",
    },
    PhraseEntry {
        en: "Apps & features",
        ar: "التطبيقات والميزات",
    },
    PhraseEntry {
        en: "Apps and Features",
        ar: "التطبيقات والميزات",
    },
    PhraseEntry {
        en: "Apps appear here once they send a notification.",
        ar: "تظهر التطبيقات هنا بمجرد إرسالها إشعارًا.",
    },
    PhraseEntry {
        en: "Apps with a switch of their own",
        ar: "تطبيقات لها مفتاح تبديل خاص بها",
    },
    PhraseEntry {
        en: "Apr",
        ar: "أبريل",
    },
    PhraseEntry {
        en: "April",
        ar: "أبريل",
    },
    PhraseEntry {
        en: "Archive",
        ar: "الأرشيف",
    },
    PhraseEntry {
        en: "Archive entry",
        ar: "مدخل الأرشيف",
    },
    PhraseEntry {
        en: "Archive:",
        ar: "الأرشيف:",
    },
    PhraseEntry {
        en: "Area",
        ar: "المساحة",
    },
    PhraseEntry {
        en: "Argentina - Peso",
        ar: "الأرجنتين - بيزو",
    },
    PhraseEntry {
        en: "Arithmetic\nshift",
        ar: "إزاحة\nحسابية",
    },
    PhraseEntry {
        en: "Arithmetic shift",
        ar: "إزاحة حسابية",
    },
    PhraseEntry {
        en: "Armenia - Dram",
        ar: "أرمينيا - درام",
    },
    PhraseEntry {
        en: "Arrange",
        ar: "ترتيب",
    },
    PhraseEntry {
        en: "Arrange Desktop item right-click menu",
        ar: "ترتيب قائمة النقر بزر الفأرة الأيمن لعنصر سطح المكتب",
    },
    PhraseEntry {
        en: "Arrange Desktop right-click menu",
        ar: "ترتيب قائمة النقر بزر الفأرة الأيمن لسطح المكتب",
    },
    PhraseEntry {
        en: "Arrange menu — Desktop",
        ar: "ترتيب القائمة — سطح المكتب",
    },
    PhraseEntry {
        en: "Arrange menu — Desktop Items",
        ar: "ترتيب القائمة — عناصر سطح المكتب",
    },
    PhraseEntry {
        en: "Arrange right-click menu",
        ar: "ترتيب قائمة النقر الأيمن",
    },
    PhraseEntry {
        en: "Arrange this menu...",
        ar: "ترتيب هذه القائمة...",
    },
    PhraseEntry {
        en: "Ascending",
        ar: "تصاعدي",
    },
    PhraseEntry {
        en: "Ask before moving to the Recycle Bin",
        ar: "اسأل قبل النقل إلى سلة المحذوفات",
    },
    PhraseEntry {
        en: "Ask me",
        ar: "اسألني",
    },
    PhraseEntry {
        en: "Ask me every time",
        ar: "اسألني في كل مرة",
    },
    PhraseEntry {
        en: "Ask what to do",
        ar: "اسأل عما يجب فعله",
    },
    PhraseEntry {
        en: "Asleep",
        ar: "في وضع السكون",
    },
    PhraseEntry {
        en: "Assess CPU, RAM, GPU & storage",
        ar: "تقييم المعالج والذاكرة ومعالج الرسوميات والتخزين",
    },
    PhraseEntry {
        en: "At the mouse pointer",
        ar: "عند مؤشر الفأرة",
    },
    PhraseEntry {
        en: "Atmospheres",
        ar: "ضغط جوي",
    },
    PhraseEntry {
        en: "Atomic saves with external-change checks and crash-safe unsaved session restore",
        ar: "حفظ ذري مع فحوصات التغيير الخارجي واستعادة آمنة من الأعطال للجلسات غير المحفوظة",
    },
    PhraseEntry {
        en: "Attributes:",
        ar: "السمات:",
    },
    PhraseEntry {
        en: "Audio",
        ar: "الصوت",
    },
    PhraseEntry {
        en: "Audio & Game Controllers",
        ar: "أجهزة التحكم بالصوت والألعاب",
    },
    PhraseEntry {
        en: "Audio Center / Open Sound settings",
        ar: "مركز الصوت / فتح إعدادات الصوت",
    },
    PhraseEntry {
        en: "Audio devices & master volume",
        ar: "أجهزة الصوت ومستوى الصوت الرئيسي",
    },
    PhraseEntry {
        en: "Audio server",
        ar: "خادم الصوت",
    },
    PhraseEntry {
        en: "Audio-Only PCM fix (Fast, lossless video copy)",
        ar: "إصلاح صوت PCM فقط (نسخ فيديو سريع دون فقدان)",
    },
    PhraseEntry {
        en: "Audit monitor cable & Hz, USB port cleanliness, mouse flatness, CPU/RAM/GPU stability, and network jitter in one click.",
        ar: "فحص كابل الشاشة والتردد (Hz)، ونقاء منافذ USB، واستواء الفأرة، واستقرار المعالج والذاكرة والرسوميات، وتذبذب الشبكة بنقرة واحدة.",
    },
    PhraseEntry {
        en: "Aug",
        ar: "أغسطس",
    },
    PhraseEntry {
        en: "August",
        ar: "أغسطس",
    },
    PhraseEntry {
        en: "Aurora Silk",
        ar: "حرير الشفق",
    },
    PhraseEntry {
        en: "Aurora Silk, Starfield, Polyhedra and video wallpapers; they pause on their own in games.",
        ar: "حرير الشفق، وحقل النجوم، ومتعددات السطوح، وخلفيات الفيديو؛ تتوقف تلقائيًا في الألعاب.",
    },
    PhraseEntry {
        en: "Aurora Silk: ribbons of light; Northern Lights theme hangs real auroral curtains.",
        ar: "حرير الشفق: أشرطة من الضوء؛ سمة الأضواء الشمالية تعلق ستائر شفق حقيقية.",
    },
    PhraseEntry {
        en: "Australia - Dollar",
        ar: "أستراليا - دولار",
    },
    PhraseEntry {
        en: "Authentication Agent",
        ar: "وكيل المصادقة",
    },
    PhraseEntry {
        en: "Auto",
        ar: "تلقائي",
    },
    PhraseEntry {
        en: "Auto (2)",
        ar: "تلقائي (2)",
    },
    PhraseEntry {
        en: "Auto (8/10 bpc)",
        ar: "تلقائي (8/10 bpc)",
    },
    PhraseEntry {
        en: "Auto (by CPU topology)",
        ar: "تلقائي (حسب بنية المعالج)",
    },
    PhraseEntry {
        en: "Auto (from system timezone)",
        ar: "تلقائي (من المنطقة الزمنية للنظام)",
    },
    PhraseEntry {
        en: "Auto arrange",
        ar: "ترتيب تلقائي",
    },
    PhraseEntry {
        en: "Auto arrange icons",
        ar: "ترتيب الأيقونات تلقائياً",
    },
    PhraseEntry {
        en: "Auto-Fix Ink",
        ar: "إصلاح الحبر تلقائياً",
    },
    PhraseEntry {
        en: "Auto-fit all columns",
        ar: "ملاءمة جميع الأعمدة تلقائياً",
    },
    PhraseEntry {
        en: "Auto-fit this column",
        ar: "ملاءمة هذا العمود تلقائياً",
    },
    PhraseEntry {
        en: "Auto-pauses at 0.00% CPU in fullscreen, Game Mode, Lock Screen, or covered windows.",
        ar: "يتوقف مؤقتاً عند 0.00% من المعالج في ملء الشاشة أو وضع الألعاب أو شاشة القفل أو النوافذ المغطاة.",
    },
    PhraseEntry {
        en: "Auto-stretch full height on top or bottom edge resize",
        ar: "تمديد الارتفاع الكامل تلقائياً عند تغيير حجم الحافة العلوية أو السفلية",
    },
    PhraseEntry {
        en: "Auto-sync game FPS cap to display refresh rate (Hz - 3)",
        ar: "مزامنة حد FPS للعبة تلقائياً مع معدل تحديث الشاشة (Hz - 3)",
    },
    PhraseEntry {
        en: "AutoPlay",
        ar: "التشغيل التلقائي",
    },
    PhraseEntry {
        en: "AutoPlay & removable drives",
        ar: "التشغيل التلقائي ومحركات الأقراص القابلة للإزالة",
    },
    PhraseEntry {
        en: "AutoPlay and drives",
        ar: "التشغيل التلقائي ومحركات الأقراص",
    },
    PhraseEntry {
        en: "Automatic",
        ar: "تلقائي",
    },
    PhraseEntry {
        en: "Automatic (Compact on a small screen, else Full)",
        ar: "تلقائي (مضغوط على الشاشة الصغيرة، وإلا كامل)",
    },
    PhraseEntry {
        en: "Automatic (GPU when ready)",
        ar: "تلقائي (GPU عند الجاهزية)",
    },
    PhraseEntry {
        en: "Automatic (by width)",
        ar: "تلقائي (حسب العرض)",
    },
    PhraseEntry {
        en: "Automatic sign-in",
        ar: "تسجيل الدخول التلقائي",
    },
    PhraseEntry {
        en: "Automatic sign-in turned off.",
        ar: "تم إيقاف تسجيل الدخول التلقائي.",
    },
    PhraseEntry {
        en: "Automatic updates",
        ar: "التحديثات التلقائية",
    },
    PhraseEntry {
        en: "Automatic updates schedule & options",
        ar: "جدول التحديثات التلقائية وخياراتها",
    },
    PhraseEntry {
        en: "Automatically hide the taskbar",
        ar: "إخفاء شريط المهام تلقائياً",
    },
    PhraseEntry {
        en: "Autosuspend",
        ar: "التعليق التلقائي",
    },
    PhraseEntry {
        en: "Available",
        ar: "متاح",
    },
    PhraseEntry {
        en: "Average response time",
        ar: "متوسط زمن الاستجابة",
    },
    PhraseEntry {
        en: "Avg interval",
        ar: "فاصل المتوسط",
    },
    PhraseEntry {
        en: "Awake",
        ar: "يقظ",
    },
    PhraseEntry {
        en: "Azerbaijan - Manat",
        ar: "أذربيجان - مانات",
    },
    PhraseEntry {
        en: "BMP Image",
        ar: "صورة BMP",
    },
    PhraseEntry {
        en: "BTUs/minute",
        ar: "BTU/دقيقة",
    },
    PhraseEntry {
        en: "Back",
        ar: "رجوع",
    },
    PhraseEntry {
        en: "Back / forward (also Backspace)",
        ar: "رجوع / للأمام (وأيضاً Backspace)",
    },
    PhraseEntry {
        en: "Back to full view (Alt+Down)",
        ar: "العودة إلى العرض الكامل (Alt+Down)",
    },
    PhraseEntry {
        en: "Back up files or restore them",
        ar: "نسخ الملفات احتياطياً أو استعادتها",
    },
    PhraseEntry {
        en: "Back up using Backup and Restore",
        ar: "النسخ الاحتياطي باستخدام النسخ الاحتياطي والاستعادة",
    },
    PhraseEntry {
        en: "Background",
        ar: "الخلفية",
    },
    PhraseEntry {
        en: "Background & Source",
        ar: "الخلفية والمصدر",
    },
    PhraseEntry {
        en: "Background mode",
        ar: "وضع الخلفية",
    },
    PhraseEntry {
        en: "Background picture, clock, and sign-in screen.",
        ar: "صورة الخلفية والساعة وشاشة تسجيل الدخول.",
    },
    PhraseEntry {
        en: "Background, taskbar, Start, colours",
        ar: "الخلفية، شريط المهام، البدء، الألوان",
    },
    PhraseEntry {
        en: "Backspace",
        ar: "Backspace",
    },
    PhraseEntry {
        en: "Backup",
        ar: "النسخ الاحتياطي",
    },
    PhraseEntry {
        en: "Backup and Restore",
        ar: "النسخ الاحتياطي والاستعادة",
    },
    PhraseEntry {
        en: "Bahrain - Dinar",
        ar: "البحرين - دينار",
    },
    PhraseEntry {
        en: "Balanced",
        ar: "متوازن",
    },
    PhraseEntry {
        en: "Balanced (35 Mbit/s)",
        ar: "متوازن (35 Mbit/s)",
    },
    PhraseEntry {
        en: "Balanced Snappy",
        ar: "متوازن سريع الاستجابة",
    },
    PhraseEntry {
        en: "Balanced Snappy (auto)",
        ar: "متوازن سريع الاستجابة (تلقائي)",
    },
    PhraseEntry {
        en: "Balanced Snappy (~45% floor)",
        ar: "متوازن سريع الاستجابة (حد أدنى ~45%)",
    },
    PhraseEntry {
        en: "Bangladesh - Taka",
        ar: "بنغلاديش - تاكا",
    },
    PhraseEntry {
        en: "Bars",
        ar: "أشرطة",
    },
    PhraseEntry {
        en: "Base",
        ar: "الأساس",
    },
    PhraseEntry {
        en: "Base speed:",
        ar: "السرعة الأساسية:",
    },
    PhraseEntry {
        en: "Batch File",
        ar: "ملف دفعي",
    },
    PhraseEntry {
        en: "Batch Rename",
        ar: "إعادة تسمية دفعية",
    },
    PhraseEntry {
        en: "Batch rename...",
        ar: "إعادة تسمية دفعية...",
    },
    PhraseEntry {
        en: "Battery",
        ar: "البطارية",
    },
    PhraseEntry {
        en: "Battery Pause: Off",
        ar: "إيقاف البطارية مؤقتًا: متوقف",
    },
    PhraseEntry {
        en: "Battery Pause: On",
        ar: "إيقاف البطارية مؤقتًا: قيد التشغيل",
    },
    PhraseEntry {
        en: "Battery charge limit",
        ar: "حد شحن البطارية",
    },
    PhraseEntry {
        en: "Battery health",
        ar: "حالة البطارية",
    },
    PhraseEntry {
        en: "Battery level, health, and battery saver.",
        ar: "مستوى البطارية، وحالتها، وموفر البطارية.",
    },
    PhraseEntry {
        en: "Battery level, health, battery saver, and charge limit.",
        ar: "مستوى البطارية، وحالتها، وموفر البطارية، وحد الشحن.",
    },
    PhraseEntry {
        en: "Battery saver",
        ar: "موفر البطارية",
    },
    PhraseEntry {
        en: "Battery settings",
        ar: "إعدادات البطارية",
    },
    PhraseEntry {
        en: "Battery status & controls",
        ar: "حالة البطارية وعناصر التحكم",
    },
    PhraseEntry {
        en: "Behaviour",
        ar: "السلوك",
    },
    PhraseEntry {
        en: "Below normal",
        ar: "أقل من العادي",
    },
    PhraseEntry {
        en: "Benchmark processor, memory, storage, and graphics performance.",
        ar: "اختبار أداء المعالج والذاكرة والتخزين والرسوميات.",
    },
    PhraseEntry {
        en: "Benchmarks & tools",
        ar: "اختبارات الأداء والأدوات",
    },
    PhraseEntry {
        en: "Berlin",
        ar: "برلين",
    },
    PhraseEntry {
        en: "Beside: a row per category with its icon on the left. Above: big icons with the name under them.",
        ar: "بجانب: صف لكل فئة مع أيقونتها على اليسار. أعلى: أيقونات كبيرة مع الاسم تحتها.",
    },
    PhraseEntry {
        en: "Binary content — preview omitted",
        ar: "محتوى ثنائي — تم تخطي المعاينة",
    },
    PhraseEntry {
        en: "Bioluminescent",
        ar: "تألّق حيوي",
    },
    PhraseEntry {
        en: "Bioluminescent: deep ocean caustic rays and luminous plankton reacting to pointer motion.",
        ar: "تألّق حيوي: أشعة ضوئية في أعماق المحيط وعوالق مضيئة تتفاعل مع حركة المؤشر.",
    },
    PhraseEntry {
        en: "Bit depth & dithering",
        ar: "عمق البت والتنعيم (Dithering)",
    },
    PhraseEntry {
        en: "Bit shift",
        ar: "إزاحة البتات",
    },
    PhraseEntry {
        en: "Bitmap image",
        ar: "صورة نقطية",
    },
    PhraseEntry {
        en: "Bitrate",
        ar: "معدل البت",
    },
    PhraseEntry {
        en: "Bits",
        ar: "بتات",
    },
    PhraseEntry {
        en: "Bitwise",
        ar: "على مستوى البت",
    },
    PhraseEntry {
        en: "Black",
        ar: "أسود",
    },
    PhraseEntry {
        en: "Blue",
        ar: "أزرق",
    },
    PhraseEntry {
        en: "Blue (built in)",
        ar: "أزرق (مدمج)",
    },
    PhraseEntry {
        en: "Bluetooth",
        ar: "Bluetooth",
    },
    PhraseEntry {
        en: "Bluetooth & other devices",
        ar: "Bluetooth والأجهزة الأخرى",
    },
    PhraseEntry {
        en: "Bluetooth Device",
        ar: "جهاز Bluetooth",
    },
    PhraseEntry {
        en: "Bluetooth adapters",
        ar: "محولات Bluetooth",
    },
    PhraseEntry {
        en: "Bluetooth is off",
        ar: "Bluetooth متوقف",
    },
    PhraseEntry {
        en: "Bold",
        ar: "عريض",
    },
    PhraseEntry {
        en: "Bold Italic",
        ar: "عريض مائل",
    },
    PhraseEntry {
        en: "Boot & Recovery tools",
        ar: "أدوات الإقلاع والاسترداد",
    },
    PhraseEntry {
        en: "Boot Persistence",
        ar: "الاستمرار عبر الإقلاع",
    },
    PhraseEntry {
        en: "Boot enabled (AC only)",
        ar: "تمكين عند الإقلاع (على التيار الكهربائي فقط)",
    },
    PhraseEntry {
        en: "Boot persistence",
        ar: "الاستمرار عبر الإقلاع",
    },
    PhraseEntry {
        en: "Bosnia - Mark",
        ar: "البوسنة - مارك",
    },
    PhraseEntry {
        en: "Bottlenecks",
        ar: "عوائق الأداء",
    },
    PhraseEntry {
        en: "Bottom:",
        ar: "أسفل:",
    },
    PhraseEntry {
        en: "Bounce Keys",
        ar: "تصفية ارتداد المفاتيح",
    },
    PhraseEntry {
        en: "Brazil - Real",
        ar: "البرازيل - ريال",
    },
    PhraseEntry {
        en: "Bridge Active",
        ar: "الجسر نشط",
    },
    PhraseEntry {
        en: "Brightness",
        ar: "السطوع",
    },
    PhraseEntry {
        en: "Brightness and colour",
        ar: "السطوع والألوان",
    },
    PhraseEntry {
        en: "Bring back",
        ar: "استعادة",
    },
    PhraseEntry {
        en: "Bring to front",
        ar: "إحضار إلى المقدمة",
    },
    PhraseEntry {
        en: "British thermal units",
        ar: "وحدات حرارية بريطانية",
    },
    PhraseEntry {
        en: "Browse & search all 111 languages",
        ar: "تصفح وابحث في جميع اللغات الـ 111",
    },
    PhraseEntry {
        en: "Browse / custom command...",
        ar: "استعراض / أمر مخصص...",
    },
    PhraseEntry {
        en: "Browse Folders",
        ar: "استعراض المجلدات",
    },
    PhraseEntry {
        en: "Browse For Folder",
        ar: "استعراض بحثًا عن مجلد",
    },
    PhraseEntry {
        en: "Browse folder...",
        ar: "استعراض المجلد...",
    },
    PhraseEntry {
        en: "Browse folders",
        ar: "استعراض المجلدات",
    },
    PhraseEntry {
        en: "Browse for one",
        ar: "استعراض لاختيار واحد",
    },
    PhraseEntry {
        en: "Browse...",
        ar: "استعراض...",
    },
    PhraseEntry {
        en: "Bulgaria - Lev",
        ar: "بلغاريا - ليف",
    },
    PhraseEntry {
        en: "Button",
        ar: "زر",
    },
    PhraseEntry {
        en: "Button configuration",
        ar: "تكوين الأزرار",
    },
    PhraseEntry {
        en: "Buttons",
        ar: "الأزرار",
    },
    PhraseEntry {
        en: "Bytes",
        ar: "بايت",
    },
    PhraseEntry {
        en: "C Header File",
        ar: "ملف ترويسة C",
    },
    PhraseEntry {
        en: "C Source File",
        ar: "ملف مصدر C",
    },
    PhraseEntry {
        en: "C++ Source File",
        ar: "ملف مصدر C++",
    },
    PhraseEntry {
        en: "CD / DVD Drive",
        ar: "محرك CD / DVD",
    },
    PhraseEntry {
        en: "CLEAN DIRECT",
        ar: "مباشر نظيف",
    },
    PhraseEntry {
        en: "CP1125 (DOS Ukrainian)",
        ar: "CP1125 (DOS الأوكرانية)",
    },
    PhraseEntry {
        en: "CP1250 (Central European)",
        ar: "CP1250 (أوروبا الوسطى)",
    },
    PhraseEntry {
        en: "CP1251 (Cyrillic ANSI)",
        ar: "CP1251 (السيريلية ANSI)",
    },
    PhraseEntry {
        en: "CP1252 (Western ANSI)",
        ar: "CP1252 (الغربية ANSI)",
    },
    PhraseEntry {
        en: "CP866 (DOS Cyrillic)",
        ar: "CP866 (DOS السيريلية)",
    },
    PhraseEntry {
        en: "CPU",
        ar: "المعالج",
    },
    PhraseEntry {
        en: "CPU Clocks & Downclock Control",
        ar: "ترددات المعالج والتحكم في الخفض",
    },
    PhraseEntry {
        en: "CPU Downclock Presets",
        ar: "إعدادات خفض تردد المعالج",
    },
    PhraseEntry {
        en: "CPU Model",
        ar: "طراز المعالج",
    },
    PhraseEntry {
        en: "CPU Security Mitigations",
        ar: "تخفيفات أمان المعالج",
    },
    PhraseEntry {
        en: "CPU core assignment",
        ar: "تعيين أنوية المعالج",
    },
    PhraseEntry {
        en: "CPU only",
        ar: "المعالج فقط",
    },
    PhraseEntry {
        en: "CPU power limit (max performance)",
        ar: "حد طاقة المعالج (الأداء الأقصى)",
    },
    PhraseEntry {
        en: "CPU time:",
        ar: "وقت المعالج:",
    },
    PhraseEntry {
        en: "CPU vulnerabilities",
        ar: "ثغرات المعالج",
    },
    PhraseEntry {
        en: "CPU-Direct",
        ar: "مباشر للمعالج",
    },
    PhraseEntry {
        en: "CSV File",
        ar: "ملف CSV",
    },
    PhraseEntry {
        en: "Cable & link health",
        ar: "صحة الكبل والرابط",
    },
    PhraseEntry {
        en: "Cable unplugged",
        ar: "الكبل مفصول",
    },
    PhraseEntry {
        en: "Cached",
        ar: "مخبأ",
    },
    PhraseEntry {
        en: "Cached run",
        ar: "تشغيل مخبأ",
    },
    PhraseEntry {
        en: "Calc MD5",
        ar: "حساب MD5",
    },
    PhraseEntry {
        en: "Calc SHA-256",
        ar: "حساب SHA-256",
    },
    PhraseEntry {
        en: "Calculating...",
        ar: "جارٍ الحساب...",
    },
    PhraseEntry {
        en: "Calculator",
        ar: "الحاسبة",
    },
    PhraseEntry {
        en: "Calendar added (click Save or Sync now)",
        ar: "تمت إضافة التقويم (انقر حفظ أو مزامنة الآن)",
    },
    PhraseEntry {
        en: "Calendar file too large",
        ar: "ملف التقويم كبير جداً",
    },
    PhraseEntry {
        en: "Calendar removed (click Save to apply)",
        ar: "تمت إزالة التقويم (انقر حفظ للتطبيق)",
    },
    PhraseEntry {
        en: "Calendars",
        ar: "التقويمات",
    },
    PhraseEntry {
        en: "Calendars...",
        ar: "التقويمات...",
    },
    PhraseEntry {
        en: "Calm (0.5×)",
        ar: "هادئ (0.5×)",
    },
    PhraseEntry {
        en: "Calm Nordic blue-grey dark surfaces with frost cyan and Northern Lights",
        ar: "أسطح داكنة رمادية مزرقة هادئة مع سماوي جليدي وأضواء الشفق القطبي",
    },
    PhraseEntry {
        en: "Camera",
        ar: "الكاميرا",
    },
    PhraseEntry {
        en: "Camera in use",
        ar: "الكاميرا قيد الاستخدام",
    },
    PhraseEntry {
        en: "Can't reach calendar server",
        ar: "تعذر الوصول إلى خادم التقويم",
    },
    PhraseEntry {
        en: "Canada",
        ar: "كندا",
    },
    PhraseEntry {
        en: "Canada - Dollar",
        ar: "كندا - دولار",
    },
    PhraseEntry {
        en: "Cancel",
        ar: "إلغاء",
    },
    PhraseEntry {
        en: "Cannot divide by zero",
        ar: "لا يمكن القسمة على صفر",
    },
    PhraseEntry {
        en: "Cannot read local calendar",
        ar: "تعذر قراءة التقويم المحلي",
    },
    PhraseEntry {
        en: "Canvas",
        ar: "لوحة الرسم",
    },
    PhraseEntry {
        en: "Cap Max Core",
        ar: "تقييد الحد الأقصى للنواة",
    },
    PhraseEntry {
        en: "Capacity:",
        ar: "السعة:",
    },
    PhraseEntry {
        en: "Caps Lock key",
        ar: "مفتاح Caps Lock",
    },
    PhraseEntry {
        en: "Capture desktop audio",
        ar: "التقاط صوت سطح المكتب",
    },
    PhraseEntry {
        en: "Capture frame rate",
        ar: "معدل إطارات الالتقاط",
    },
    PhraseEntry {
        en: "Capture microphone",
        ar: "التقاط الميكروفون",
    },
    PhraseEntry {
        en: "Capture mouse cursor",
        ar: "التقاط مؤشر الفأرة",
    },
    PhraseEntry {
        en: "Captured desktop theme setup",
        ar: "تم التقاط إعداد سمة سطح المكتب",
    },
    PhraseEntry {
        en: "Carats",
        ar: "قيراط",
    },
    PhraseEntry {
        en: "Carbon Pitch",
        ar: "أسود كربوني",
    },
    PhraseEntry {
        en: "Card",
        ar: "بطاقة",
    },
    PhraseEntry {
        en: "Cascade windows",
        ar: "تتالي النوافذ",
    },
    PhraseEntry {
        en: "Cascading Style Sheet",
        ar: "ورقة أنماط متتالية",
    },
    PhraseEntry {
        en: "Case-sensitive",
        ar: "حساس لحالة الأحرف",
    },
    PhraseEntry {
        en: "Celsius",
        ar: "مئوية",
    },
    PhraseEntry {
        en: "Center",
        ar: "توسيط",
    },
    PhraseEntry {
        en: "Centered",
        ar: "موسّط",
    },
    PhraseEntry {
        en: "Centigrams",
        ar: "سنتيغرام",
    },
    PhraseEntry {
        en: "Centimeters",
        ar: "سنتيمتر",
    },
    PhraseEntry {
        en: "Centimeters per second",
        ar: "سنتيمتر في الثانية",
    },
    PhraseEntry {
        en: "Centre",
        ar: "توسيط",
    },
    PhraseEntry {
        en: "Centre of the active window",
        ar: "وسط النافذة النشطة",
    },
    PhraseEntry {
        en: "Centre of the screen",
        ar: "وسط الشاشة",
    },
    PhraseEntry {
        en: "Change",
        ar: "تغيير",
    },
    PhraseEntry {
        en: "Change Drive Letter",
        ar: "تغيير حرف محرك الأقراص",
    },
    PhraseEntry {
        en: "Change adapter options",
        ar: "تغيير خيارات المحوّل",
    },
    PhraseEntry {
        en: "Change advanced sharing settings",
        ar: "تغيير إعدادات المشاركة المتقدمة",
    },
    PhraseEntry {
        en: "Change brightness",
        ar: "تغيير السطوع",
    },
    PhraseEntry {
        en: "Change data formats",
        ar: "تغيير تنسيقات البيانات",
    },
    PhraseEntry {
        en: "Change default app",
        ar: "تغيير التطبيق الافتراضي",
    },
    PhraseEntry {
        en: "Change drive letter...",
        ar: "تغيير حرف محرك الأقراص...",
    },
    PhraseEntry {
        en: "Change graph to",
        ar: "تغيير الرسم البياني إلى",
    },
    PhraseEntry {
        en: "Change icons… (VEMAKUIA Studio)",
        ar: "تغيير الأيقونات… (VEMAKUIA Studio)",
    },
    PhraseEntry {
        en: "Change settings",
        ar: "تغيير الإعدادات",
    },
    PhraseEntry {
        en: "Change the icons of every app, one by one or as a pack.",
        ar: "غيّر أيقونات كل تطبيق على حدة أو كحزمة.",
    },
    PhraseEntry {
        en: "Change the size of text, apps, and other items",
        ar: "تغيير حجم النص والتطبيقات والعناصر الأخرى",
    },
    PhraseEntry {
        en: "Change your account password",
        ar: "تغيير كلمة مرور حسابك",
    },
    PhraseEntry {
        en: "Change your network settings",
        ar: "تغيير إعدادات شبكتك",
    },
    PhraseEntry {
        en: "Change...",
        ar: "تغيير...",
    },
    PhraseEntry {
        en: "Changed:",
        ar: "تم تغييره:",
    },
    PhraseEntry {
        en: "Changes apply immediately across every window — decorated or frameless.",
        ar: "تُطبّق التغييرات فوراً على كل نافذة — مزخرفة أو بلا إطار.",
    },
    PhraseEntry {
        en: "Changes apply immediately to window frames.",
        ar: "تُطبّق التغييرات فوراً على إطارات النوافذ.",
    },
    PhraseEntry {
        en: "Changing this makes the index re-check every location.",
        ar: "تغيير هذا يجعل الفهرس يعيد فحص كل موقع.",
    },
    PhraseEntry {
        en: "Charge",
        ar: "الشحن",
    },
    PhraseEntry {
        en: "Charges to 100% (no limit)",
        ar: "يشحن حتى 100% (بلا حد)",
    },
    PhraseEntry {
        en: "Charging",
        ar: "جارٍ الشحن",
    },
    PhraseEntry {
        en: "Check",
        ar: "تحقق",
    },
    PhraseEntry {
        en: "Check connected webcams with a compact live preview (only active while testing).",
        ar: "افحص كاميرات الويب المتصلة بمعاينة حية مدمجة (نشطة أثناء الاختبار فقط).",
    },
    PhraseEntry {
        en: "Check for updates",
        ar: "التحقق من التحديثات",
    },
    PhraseEntry {
        en: "Checking Steam config.vdf…",
        ar: "جارٍ فحص config.vdf لـ Steam…",
    },
    PhraseEntry {
        en: "Checksums (SHA-256 / MD5)...",
        ar: "المجاميع الاختبارية (SHA-256 / MD5)...",
    },
    PhraseEntry {
        en: "Checksums:",
        ar: "المجاميع الاختبارية:",
    },
    PhraseEntry {
        en: "Chile - Peso",
        ar: "تشيلي - بيزو",
    },
    PhraseEntry {
        en: "China - Yuan",
        ar: "الصين - يوان",
    },
    PhraseEntry {
        en: "Chinese",
        ar: "الصينية",
    },
    PhraseEntry {
        en: "Chinese (Simplified) input (Fcitx5) & Noto CJK fonts",
        ar: "إدخال الصينية (المبسطة) (Fcitx5) وخطوط Noto CJK",
    },
    PhraseEntry {
        en: "Chinese (Traditional) input (Fcitx5) & Noto CJK fonts",
        ar: "إدخال الصينية (التقليدية) (Fcitx5) وخطوط Noto CJK",
    },
    PhraseEntry {
        en: "Chipset",
        ar: "مجموعة الشرائح",
    },
    PhraseEntry {
        en: "Choose a dark surface palette for Modern UI apps & shell menus, or fine-tune individual color slots in VEMAKUIA Studio.",
        ar: "اختر لوحة أسطح داكنة لتطبيقات الواجهة الحديثة وقوائم النظام، أو اضبط خانات الألوان الفردية بدقة في VEMAKUIA Studio.",
    },
    PhraseEntry {
        en: "Choose a drive letter and enter a network share or local folder path:",
        ar: "اختر حرف محرك أقراص وأدخل مسار مشاركة شبكة أو مجلد محلي:",
    },
    PhraseEntry {
        en: "Choose a fit",
        ar: "اختر الملاءمة",
    },
    PhraseEntry {
        en: "Choose a folder.",
        ar: "اختر مجلداً.",
    },
    PhraseEntry {
        en: "Choose an account picture via User Accounts.",
        ar: "اختر صورة حساب عبر «حسابات المستخدمين».",
    },
    PhraseEntry {
        en: "Choose another app...",
        ar: "اختيار تطبيق آخر...",
    },
    PhraseEntry {
        en: "Choose default apps",
        ar: "اختيار التطبيقات الافتراضية",
    },
    PhraseEntry {
        en: "Choose folder...",
        ar: "اختيار مجلد...",
    },
    PhraseEntry {
        en: "Choose from 50 global display languages, manage keyboard layouts and switching shortcuts, and preview regional formats.",
        ar: "اختر من بين 50 لغة عرض عالمية، وأدر تخطيطات لوحة المفاتيح واختصارات التبديل، وعاين التنسيقات الإقليمية.",
    },
    PhraseEntry {
        en: "Choose how many lines to scroll each time",
        ar: "اختر عدد الأسطر للتمرير في كل مرة",
    },
    PhraseEntry {
        en: "Choose location...",
        ar: "اختيار الموقع...",
    },
    PhraseEntry {
        en: "Choose the picture or the colour in the desktop's own Personalise window.",
        ar: "اختر الصورة أو اللون في نافذة التخصيص الخاصة بسطح المكتب.",
    },
    PhraseEntry {
        en: "Choose the screen zone grid revealed when holding Shift while dragging.",
        ar: "اختر شبكة مناطق الشاشة التي تظهر عند الضغط على Shift أثناء السحب.",
    },
    PhraseEntry {
        en: "Choose the shell accent colour, active window titlebar colour, or taskbar tint.",
        ar: "اختر لون تمييز الواجهة أو لون شريط عنوان النافذة النشطة أو صبغة شريط المهام.",
    },
    PhraseEntry {
        en: "Choose whether each app shows pop-ups, stays quiet in the Notification Center, or is turned off.",
        ar: "اختر ما إذا كان كل تطبيق يعرض نوافذ منبثقة، أو يبقى صامتاً في مركز الإشعارات، أو يتم إيقافه.",
    },
    PhraseEntry {
        en: "Choose which system icons sit on the desktop",
        ar: "اختر أيقونات النظام التي تظهر على سطح المكتب",
    },
    PhraseEntry {
        en: "Choose your background color",
        ar: "اختر لون الخلفية",
    },
    PhraseEntry {
        en: "Choose your colour",
        ar: "اختر لونك",
    },
    PhraseEntry {
        en: "Choose your colour palette",
        ar: "اختر لوحة ألوانك",
    },
    PhraseEntry {
        en: "Choose your default app mode",
        ar: "اختر وضع التطبيقات الافتراضي",
    },
    PhraseEntry {
        en: "Choose your default shell mode",
        ar: "اختر وضع الواجهة الافتراضي",
    },
    PhraseEntry {
        en: "Choose your input device",
        ar: "اختر جهاز الإدخال",
    },
    PhraseEntry {
        en: "Choose your output device",
        ar: "اختر جهاز الإخراج",
    },
    PhraseEntry {
        en: "Choose your picture",
        ar: "اختر صورتك",
    },
    PhraseEntry {
        en: "Classic",
        ar: "كلاسيكي",
    },
    PhraseEntry {
        en: "Classic (2-column)",
        ar: "كلاسيكي (عمودان)",
    },
    PhraseEntry {
        en: "Classic (Sharp corners)",
        ar: "كلاسيكي (زوايا حادة)",
    },
    PhraseEntry {
        en: "Classic / Rounded",
        ar: "كلاسيكي / مستدير",
    },
    PhraseEntry {
        en: "Classic 2-column",
        ar: "كلاسيكي بعمودين",
    },
    PhraseEntry {
        en: "Classic Control Panel > System",
        ar: "لوحة التحكم الكلاسيكية > النظام",
    },
    PhraseEntry {
        en: "Classic Crisp",
        ar: "كلاسيكي نقي",
    },
    PhraseEntry {
        en: "Classic Sharp",
        ar: "كلاسيكي حاد",
    },
    PhraseEntry {
        en: "Classic Sound Dialog",
        ar: "مربع حوار الصوت الكلاسيكي",
    },
    PhraseEntry {
        en: "Classic square buttons, rounded pills that light up under the pointer, or small colour dots.",
        ar: "أزرار مربعة كلاسيكية، أو أزرار كبسولية مستديرة تضيء تحت المؤشر، أو نقاط ملونة صغيرة.",
    },
    PhraseEntry {
        en: "Classic two-column layout: pinned & most-used programs on the left, folders & power on the right.",
        ar: "تخطيط كلاسيكي بعمودين: البرامج المثبتة والأكثر استخداماً على اليسار، والمجلدات والطاقة على اليمين.",
    },
    PhraseEntry {
        en: "Clean Direct",
        ar: "نقي مباشر",
    },
    PhraseEntry {
        en: "Clean and Format...",
        ar: "تنظيف وتهيئة...",
    },
    PhraseEntry {
        en: "Clear",
        ar: "مسح",
    },
    PhraseEntry {
        en: "Clear / Clear Entry / Backspace",
        ar: "مسح / مسح الإدخال / مسافة للخلف",
    },
    PhraseEntry {
        en: "Clear all",
        ar: "مسح الكل",
    },
    PhraseEntry {
        en: "Clear rating",
        ar: "مسح التقييم",
    },
    PhraseEntry {
        en: "Clear recent files",
        ar: "مسح الملفات الأخيرة",
    },
    PhraseEntry {
        en: "Clear recent files and address bar history",
        ar: "مسح الملفات الأخيرة وسجل شريط العناوين",
    },
    PhraseEntry {
        en: "Cleared",
        ar: "تم المسح",
    },
    PhraseEntry {
        en: "Clipboard",
        ar: "الحافظة",
    },
    PhraseEntry {
        en: "Clipboard history",
        ar: "سجل الحافظة",
    },
    PhraseEntry {
        en: "Clipboard is empty",
        ar: "الحافظة فارغة",
    },
    PhraseEntry {
        en: "Clock",
        ar: "الساعة",
    },
    PhraseEntry {
        en: "Clock and calendar",
        ar: "الساعة والتقويم",
    },
    PhraseEntry {
        en: "Clock and calendar format shown on the taskbar.",
        ar: "تنسيق الساعة والتقويم المعروض على شريط المهام.",
    },
    PhraseEntry {
        en: "Clock speeds",
        ar: "سرعات الساعة",
    },
    PhraseEntry {
        en: "Clock synchronisation",
        ar: "مزامنة الساعة",
    },
    PhraseEntry {
        en: "Clock timer running",
        ar: "مؤقت الساعة قيد التشغيل",
    },
    PhraseEntry {
        en: "Clock, region, languages, keyboards",
        ar: "الساعة، المنطقة، اللغات، لوحات المفاتيح",
    },
    PhraseEntry {
        en: "Clock: time is up",
        ar: "الساعة: انتهى الوقت",
    },
    PhraseEntry {
        en: "Close",
        ar: "إغلاق",
    },
    PhraseEntry {
        en: "Close all windows",
        ar: "إغلاق جميع النوافذ",
    },
    PhraseEntry {
        en: "Close it",
        ar: "إغلاقه",
    },
    PhraseEntry {
        en: "Close search / Exit",
        ar: "إغلاق البحث / خروج",
    },
    PhraseEntry {
        en: "Close tab",
        ar: "إغلاق علامة التبويب",
    },
    PhraseEntry {
        en: "Close window",
        ar: "إغلاق النافذة",
    },
    PhraseEntry {
        en: "Closes all apps and restarts the PC.",
        ar: "يغلق جميع التطبيقات ويعيد تشغيل الكمبيوتر.",
    },
    PhraseEntry {
        en: "Closes all apps and returns to the sign-in screen.",
        ar: "يغلق جميع التطبيقات ويعود إلى شاشة تسجيل الدخول.",
    },
    PhraseEntry {
        en: "Closes all apps and turns off the PC.",
        ar: "يغلق جميع التطبيقات ويوقف تشغيل الكمبيوتر.",
    },
    PhraseEntry {
        en: "Closes this box and keeps everything running.",
        ar: "يغلق هذا المربع ويبقي كل شيء قيد التشغيل.",
    },
    PhraseEntry {
        en: "Code",
        ar: "الكود",
    },
    PhraseEntry {
        en: "Code Mode",
        ar: "وضع الكود",
    },
    PhraseEntry {
        en: "Collapse",
        ar: "طي",
    },
    PhraseEntry {
        en: "Collapse all",
        ar: "طي الكل",
    },
    PhraseEntry {
        en: "Colombia - Peso",
        ar: "كولومبيا - بيزو",
    },
    PhraseEntry {
        en: "Color",
        ar: "اللون",
    },
    PhraseEntry {
        en: "Color & Palette",
        ar: "اللون ولوحة الألوان",
    },
    PhraseEntry {
        en: "Color Dots",
        ar: "نقاط ملونة",
    },
    PhraseEntry {
        en: "Color Filters (Color Vision)",
        ar: "مرشحات الألوان (رؤية الألوان)",
    },
    PhraseEntry {
        en: "Color Filters, Screen Reader & Visual Aids",
        ar: "مرشحات الألوان وقارئ الشاشة والمساعدات البصرية",
    },
    PhraseEntry {
        en: "Color filter mode",
        ar: "وضع مرشح الألوان",
    },
    PhraseEntry {
        en: "Color filters, screen reader, vision, voice & keyboard ease",
        ar: "مرشحات الألوان، قارئ الشاشة، الرؤية، الصوت وتسهيل لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Color theme",
        ar: "سمة الألوان",
    },
    PhraseEntry {
        en: "Colors",
        ar: "الألوان",
    },
    PhraseEntry {
        en: "Colour & Bit Depth",
        ar: "اللون وعمق البت",
    },
    PhraseEntry {
        en: "Colour format",
        ar: "تنسيق الألوان",
    },
    PhraseEntry {
        en: "Colour palette target",
        ar: "هدف لوحة الألوان",
    },
    PhraseEntry {
        en: "Colour range",
        ar: "نطاق الألوان",
    },
    PhraseEntry {
        en: "Colour space",
        ar: "مساحة الألوان",
    },
    PhraseEntry {
        en: "Colours",
        ar: "الألوان",
    },
    PhraseEntry {
        en: "Colours & theme mode",
        ar: "الألوان ووضع السمة",
    },
    PhraseEntry {
        en: "Colours and dark / light mode",
        ar: "الألوان والوضع الداكن / الفاتح",
    },
    PhraseEntry {
        en: "Colours: Light or Dark mode",
        ar: "الألوان: الوضع الفاتح أو الداكن",
    },
    PhraseEntry {
        en: "Combine taskbar buttons",
        ar: "دمج أزرار شريط المهام",
    },
    PhraseEntry {
        en: "Command",
        ar: "الأمر",
    },
    PhraseEntry {
        en: "Command Script",
        ar: "برنامج نصي للأمر",
    },
    PhraseEntry {
        en: "Command alias",
        ar: "اسم مستعار للأمر",
    },
    PhraseEntry {
        en: "Command line",
        ar: "سطر الأوامر",
    },
    PhraseEntry {
        en: "Command line:",
        ar: "سطر الأوامر:",
    },
    PhraseEntry {
        en: "Command on PATH",
        ar: "أمر في PATH",
    },
    PhraseEntry {
        en: "Command:",
        ar: "الأمر:",
    },
    PhraseEntry {
        en: "Commands",
        ar: "الأوامر",
    },
    PhraseEntry {
        en: "Comment:",
        ar: "تعليق:",
    },
    PhraseEntry {
        en: "Committed",
        ar: "ملتزَم بها",
    },
    PhraseEntry {
        en: "Community",
        ar: "المجتمع",
    },
    PhraseEntry {
        en: "Community & Support",
        ar: "المجتمع والدعم",
    },
    PhraseEntry {
        en: "Community Themes ↗",
        ar: "سمات المجتمع ↗",
    },
    PhraseEntry {
        en: "Compact",
        ar: "مضغوط",
    },
    PhraseEntry {
        en: "Compact (one narrow list)",
        ar: "مضغوط (قائمة ضيقة واحدة)",
    },
    PhraseEntry {
        en: "Compact Keep-on-Top / Normal",
        ar: "مضغوط في المقدمة / عادي",
    },
    PhraseEntry {
        en: "Compatibility & Storage",
        ar: "التوافق والتخزين",
    },
    PhraseEntry {
        en: "Compatibility Frame Cap",
        ar: "حد الإطارات للتوافق",
    },
    PhraseEntry {
        en: "Compositor",
        ar: "المُركِّب",
    },
    PhraseEntry {
        en: "Compress to 7z",
        ar: "ضغط إلى 7z",
    },
    PhraseEntry {
        en: "Compress to ZIP",
        ar: "ضغط إلى ZIP",
    },
    PhraseEntry {
        en: "Compress to tar.gz",
        ar: "ضغط إلى tar.gz",
    },
    PhraseEntry {
        en: "Compressed (zipped) Folder",
        ar: "مجلد مضغوط (ZIP)",
    },
    PhraseEntry {
        en: "Compressed (zipped) folder",
        ar: "مجلد مضغوط (ZIP)",
    },
    PhraseEntry {
        en: "Compressed (zram):",
        ar: "مضغوط (zram):",
    },
    PhraseEntry {
        en: "Compressing",
        ar: "جارٍ الضغط",
    },
    PhraseEntry {
        en: "Compression failed",
        ar: "فشل الضغط",
    },
    PhraseEntry {
        en: "Compute",
        ar: "الحوسبة",
    },
    PhraseEntry {
        en: "Computer",
        ar: "الكمبيوتر",
    },
    PhraseEntry {
        en: "Computer (My PC)",
        ar: "الكمبيوتر (جهازي)",
    },
    PhraseEntry {
        en: "Computer Management",
        ar: "إدارة الكمبيوتر",
    },
    PhraseEntry {
        en: "Computer description:",
        ar: "وصف الكمبيوتر:",
    },
    PhraseEntry {
        en: "Computer name, domain, and workgroup settings",
        ar: "إعدادات اسم الكمبيوتر والنطاق ومجموعة العمل",
    },
    PhraseEntry {
        en: "Computer name:",
        ar: "اسم الكمبيوتر:",
    },
    PhraseEntry {
        en: "Config file",
        ar: "ملف الإعدادات",
    },
    PhraseEntry {
        en: "Configuration File",
        ar: "ملف التهيئة",
    },
    PhraseEntry {
        en: "Configuration Settings",
        ar: "إعدادات التهيئة",
    },
    PhraseEntry {
        en: "Configuration settings",
        ar: "إعدادات التهيئة",
    },
    PhraseEntry {
        en: "Configure CPU mitigations & ZRAM in System → Performance",
        ar: "هيّئ تخفيفات المعالج و ZRAM في النظام → الأداء",
    },
    PhraseEntry {
        en: "Configure Samba network shares and permissions via Folder Sharing.",
        ar: "هيّئ مشاركات شبكة Samba والأذونات عبر مشاركة المجلدات.",
    },
    PhraseEntry {
        en: "Configure touchpad gestures, tap-to-click, natural scrolling, and palm rejection.",
        ar: "هيّئ إيماءات لوحة اللمس والنقر باللمس والتمرير الطبيعي ومنع اللمس العرضي براحة اليد.",
    },
    PhraseEntry {
        en: "Confirm",
        ar: "تأكيد",
    },
    PhraseEntry {
        en: "Confirm Save As",
        ar: "تأكيد الحفظ باسم",
    },
    PhraseEntry {
        en: "Confirm before moving items to Recycle Bin",
        ar: "التأكيد قبل نقل العناصر إلى سلة المحذوفات",
    },
    PhraseEntry {
        en: "Connect",
        ar: "اتصال",
    },
    PhraseEntry {
        en: "Connect an online calendar (iCal)",
        ar: "ربط تقويم عبر الإنترنت (iCal)",
    },
    PhraseEntry {
        en: "Connect using different credentials",
        ar: "الاتصال باستخدام بيانات اعتماد مختلفة",
    },
    PhraseEntry {
        en: "Connected",
        ar: "متصل",
    },
    PhraseEntry {
        en: "Connected to a network",
        ar: "متصل بشبكة",
    },
    PhraseEntry {
        en: "Connected to local network (no Internet)",
        ar: "متصل بشبكة محلية (لا يوجد إنترنت)",
    },
    PhraseEntry {
        en: "Connection",
        ar: "الاتصال",
    },
    PhraseEntry {
        en: "Connection type:",
        ar: "نوع الاتصال:",
    },
    PhraseEntry {
        en: "Constellation",
        ar: "كوكبة",
    },
    PhraseEntry {
        en: "Constellation: cursor-reactive neon star web with distance-faded threads and light ripple rings.",
        ar: "كوكبة: شبكة نجوم نيون تتفاعل مع المؤشر بخيوط تتلاشى مع المسافة وحلقات تموّج ضوئية.",
    },
    PhraseEntry {
        en: "Contains:",
        ar: "يحتوي على:",
    },
    PhraseEntry {
        en: "Continue",
        ar: "متابعة",
    },
    PhraseEntry {
        en: "Control Panel",
        ar: "لوحة التحكم",
    },
    PhraseEntry {
        en: "Control Panel Home",
        ar: "الصفحة الرئيسية للوحة التحكم",
    },
    PhraseEntry {
        en: "Control speculative-execution protections (takes effect at next reboot).",
        ar: "التحكم في حمايات التنفيذ التخميني (يسري مفعولها عند إعادة التشغيل التالية).",
    },
    PhraseEntry {
        en: "Controllers",
        ar: "وحدات التحكم",
    },
    PhraseEntry {
        en: "Controllers & Audio",
        ar: "وحدات التحكم والصوت",
    },
    PhraseEntry {
        en: "Convert",
        ar: "تحويل",
    },
    PhraseEntry {
        en: "Convert / Resize Image",
        ar: "تحويل / تغيير حجم الصورة",
    },
    PhraseEntry {
        en: "Convert / Resize image...",
        ar: "تحويل / تغيير حجم الصورة...",
    },
    PhraseEntry {
        en: "Convert for DaVinci Resolve",
        ar: "تحويل لـ DaVinci Resolve",
    },
    PhraseEntry {
        en: "Convert for DaVinci Resolve...",
        ar: "تحويل لـ DaVinci Resolve...",
    },
    PhraseEntry {
        en: "Converter",
        ar: "المحوِّل",
    },
    PhraseEntry {
        en: "Cool navy slate · high focus",
        ar: "أردواز كحلي بارد · تركيز عالٍ",
    },
    PhraseEntry {
        en: "Cooling & fan profile",
        ar: "ملف التبريد والمروحة",
    },
    PhraseEntry {
        en: "Cooling, CPU power, battery care, display fixes, and the laptop's own switches, detected from its drivers.",
        ar: "التبريد وطاقة المعالج والعناية بالبطارية وإصلاحات الشاشة ومفاتيح المحمول الخاصة به، المكتشفة من برامج تشغيله.",
    },
    PhraseEntry {
        en: "Copied",
        ar: "تم النسخ",
    },
    PhraseEntry {
        en: "Copied specs to clipboard.",
        ar: "تم نسخ المواصفات إلى الحافظة.",
    },
    PhraseEntry {
        en: "Copies:",
        ar: "النُسخ:",
    },
    PhraseEntry {
        en: "Copy",
        ar: "نسخ",
    },
    PhraseEntry {
        en: "Copy / Paste number",
        ar: "نسخ / لصق الرقم",
    },
    PhraseEntry {
        en: "Copy / cut / paste (Ctrl+Shift+C: copy path)",
        ar: "نسخ / قص / لصق (Ctrl+Shift+C: نسخ المسار)",
    },
    PhraseEntry {
        en: "Copy MD5",
        ar: "نسخ MD5",
    },
    PhraseEntry {
        en: "Copy SHA-256",
        ar: "نسخ SHA-256",
    },
    PhraseEntry {
        en: "Copy and move window",
        ar: "نسخ النافذة ونقلها",
    },
    PhraseEntry {
        en: "Copy as path",
        ar: "نسخ كمسار",
    },
    PhraseEntry {
        en: "Copy command line",
        ar: "نسخ سطر الأوامر",
    },
    PhraseEntry {
        en: "Copy name",
        ar: "نسخ الاسم",
    },
    PhraseEntry {
        en: "Copy path",
        ar: "نسخ المسار",
    },
    PhraseEntry {
        en: "Copy path/command",
        ar: "نسخ المسار/الأمر",
    },
    PhraseEntry {
        en: "Copy result",
        ar: "نسخ النتيجة",
    },
    PhraseEntry {
        en: "Copy specs",
        ar: "نسخ المواصفات",
    },
    PhraseEntry {
        en: "Copy text",
        ar: "نسخ النص",
    },
    PhraseEntry {
        en: "Copy to",
        ar: "نسخ إلى",
    },
    PhraseEntry {
        en: "Copy to...",
        ar: "نسخ إلى...",
    },
    PhraseEntry {
        en: "Copying",
        ar: "جارٍ النسخ",
    },
    PhraseEntry {
        en: "Core Clock",
        ar: "تردد النواة",
    },
    PhraseEntry {
        en: "Core Clock Cap (Optional Efficiency / Cool & Quiet)",
        ar: "حدّ تردد النواة (اختياري للكفاءة / التبريد والهدوء)",
    },
    PhraseEntry {
        en: "Cores:",
        ar: "الأنوية:",
    },
    PhraseEntry {
        en: "Corners",
        ar: "الزوايا",
    },
    PhraseEntry {
        en: "Corrected",
        ar: "مُصحَّح",
    },
    PhraseEntry {
        en: "Could not decode image preview",
        ar: "تعذّر فك ترميز معاينة الصورة",
    },
    PhraseEntry {
        en: "Could not open task",
        ar: "تعذّر فتح المهمة",
    },
    PhraseEntry {
        en: "Could not start task with administrative privileges",
        ar: "تعذّر بدء المهمة بامتيازات إدارية",
    },
    PhraseEntry {
        en: "Couldn't update rates. Check your connection and try again.",
        ar: "تعذّر تحديث الأسعار. تحقق من اتصالك وأعد المحاولة.",
    },
    PhraseEntry {
        en: "Country or region",
        ar: "البلد أو المنطقة",
    },
    PhraseEntry {
        en: "Cozy Embers",
        ar: "جمر دافئ",
    },
    PhraseEntry {
        en: "Cozy Embers: warm hearth glow, rising sparks, and soft bokeh that swirl gently around your cursor.",
        ar: "جمر دافئ: وهج مدفأة دافئ وشرر متصاعد وبوكيه ناعم يدور بلطف حول المؤشر.",
    },
    PhraseEntry {
        en: "Cozy Warm",
        ar: "دفء مريح",
    },
    PhraseEntry {
        en: "Cozy dark roast charcoal warmed by golden amber and twilight comets",
        ar: "فحمي داكن دافئ يتوهج بالعنبر الذهبي ومذنّبات الغسق",
    },
    PhraseEntry {
        en: "Cozy sunlit paper surfaces, warm espresso ink, terracotta accent, and sandstone bar",
        ar: "أسطح ورقية دافئة بنور الشمس، وحبر إسبرسو دافئ، ولمسة تيراكوتا، وشريط من الحجر الرملي",
    },
    PhraseEntry {
        en: "Create",
        ar: "إنشاء",
    },
    PhraseEntry {
        en: "Create Desktop Shortcut",
        ar: "إنشاء اختصار على سطح المكتب",
    },
    PhraseEntry {
        en: "Create Shortcut",
        ar: "إنشاء اختصار",
    },
    PhraseEntry {
        en: "Create link in...",
        ar: "إنشاء رابط في...",
    },
    PhraseEntry {
        en: "Create new task",
        ar: "إنشاء مهمة جديدة",
    },
    PhraseEntry {
        en: "Create or roll back system restore snapshots.",
        ar: "إنشاء لقطات استعادة النظام أو التراجع إليها.",
    },
    PhraseEntry {
        en: "Create shortcut",
        ar: "إنشاء اختصار",
    },
    PhraseEntry {
        en: "Create this task with administrative privileges.",
        ar: "إنشاء هذه المهمة بامتيازات إدارية.",
    },
    PhraseEntry {
        en: "Create your picture",
        ar: "إنشاء صورتك",
    },
    PhraseEntry {
        en: "Creative",
        ar: "إبداعي",
    },
    PhraseEntry {
        en: "Crimson",
        ar: "قرمزي",
    },
    PhraseEntry {
        en: "Crisp Springs",
        ar: "نوابض حادة",
    },
    PhraseEntry {
        en: "Crisp hard pixels or smooth anti-aliased text.",
        ar: "بكسلات صلبة حادة أو نص ناعم مضاد للتعرج.",
    },
    PhraseEntry {
        en: "Ctrl + Shift (on release)",
        ar: "Ctrl + Shift (عند الإفلات)",
    },
    PhraseEntry {
        en: "Ctrl+Alt+Tab keeps the panel open until Enter, Esc or a click",
        ar: "يُبقي Ctrl+Alt+Tab اللوحة مفتوحة حتى الضغط على Enter أو Esc أو النقر",
    },
    PhraseEntry {
        en: "Ctrl+Shift+Esc (Task Manager) · Print (Snip) · Ctrl+Alt+Del (CAD)",
        ar: "Ctrl+Shift+Esc (مدير المهام) · Print (لقطة) · Ctrl+Alt+Del (شاشة الأمان)",
    },
    PhraseEntry {
        en: "Cubic centimeters",
        ar: "سنتيمتر مكعب",
    },
    PhraseEntry {
        en: "Cubic feet",
        ar: "قدم مكعب",
    },
    PhraseEntry {
        en: "Cubic inches",
        ar: "بوصة مكعبة",
    },
    PhraseEntry {
        en: "Cubic meters",
        ar: "متر مكعب",
    },
    PhraseEntry {
        en: "Cubic yards",
        ar: "ياردة مكعبة",
    },
    PhraseEntry {
        en: "Cups (US)",
        ar: "أكواب (أمريكية)",
    },
    PhraseEntry {
        en: "Currency",
        ar: "العملة",
    },
    PhraseEntry {
        en: "Current",
        ar: "الحالي",
    },
    PhraseEntry {
        en: "Current XKB layout",
        ar: "تخطيط XKB الحالي",
    },
    PhraseEntry {
        en: "Current boot",
        ar: "الإقلاع الحالي",
    },
    PhraseEntry {
        en: "Current date & time",
        ar: "التاريخ والوقت الحاليان",
    },
    PhraseEntry {
        en: "Current limit: unknown",
        ar: "الحد الحالي: غير معروف",
    },
    PhraseEntry {
        en: "Current name",
        ar: "الاسم الحالي",
    },
    PhraseEntry {
        en: "Current user details unavailable",
        ar: "تفاصيل المستخدم الحالي غير متوفرة",
    },
    PhraseEntry {
        en: "Cursor size",
        ar: "حجم المؤشر",
    },
    PhraseEntry {
        en: "Cursor speed",
        ar: "سرعة المؤشر",
    },
    PhraseEntry {
        en: "Cursor theme",
        ar: "سمة المؤشر",
    },
    PhraseEntry {
        en: "Cursor theme & size",
        ar: "سمة المؤشر وحجمه",
    },
    PhraseEntry {
        en: "Custom",
        ar: "مخصص",
    },
    PhraseEntry {
        en: "Custom Theme Creator",
        ar: "منشئ السمات المخصصة",
    },
    PhraseEntry {
        en: "Custom color...",
        ar: "لون مخصص...",
    },
    PhraseEntry {
        en: "Custom colour...",
        ar: "لون مخصص...",
    },
    PhraseEntry {
        en: "Custom floor",
        ar: "حد أدنى مخصص",
    },
    PhraseEntry {
        en: "Custom max size (MB):",
        ar: "الحجم الأقصى المخصص (MB):",
    },
    PhraseEntry {
        en: "Custom picture set",
        ar: "تم تعيين صورة مخصصة",
    },
    PhraseEntry {
        en: "Custom size — Maximum size (MB):",
        ar: "حجم مخصص — الحجم الأقصى (MB):",
    },
    PhraseEntry {
        en: "Custom theme designed in Personalization Studio",
        ar: "سمة مخصصة مصممة في استوديو التخصيص",
    },
    PhraseEntry {
        en: "Customize notification area icons...",
        ar: "تخصيص أيقونات منطقة الإعلام...",
    },
    PhraseEntry {
        en: "Customize palette colors in VEMAKUIA Studio →",
        ar: "تخصيص ألوان اللوحة في VEMAKUIA Studio →",
    },
    PhraseEntry {
        en: "Customize the Start button…",
        ar: "تخصيص زر ابدأ…",
    },
    PhraseEntry {
        en: "Customize:",
        ar: "تخصيص:",
    },
    PhraseEntry {
        en: "Cut",
        ar: "قص",
    },
    PhraseEntry {
        en: "Cyan",
        ar: "سماوي",
    },
    PhraseEntry {
        en: "Czech Republic - Koruna",
        ar: "التشيك - الكرونة",
    },
    PhraseEntry {
        en: "DNS servers",
        ar: "خوادم DNS",
    },
    PhraseEntry {
        en: "DPM Performance Level",
        ar: "مستوى أداء DPM",
    },
    PhraseEntry {
        en: "DPM Performance Mode",
        ar: "وضع أداء DPM",
    },
    PhraseEntry {
        en: "DSC Active",
        ar: "DSC نشط",
    },
    PhraseEntry {
        en: "DSC Likely",
        ar: "DSC محتمل",
    },
    PhraseEntry {
        en: "Daltonization color filters with live preview, Orca AT-SPI2 screen reader, high contrast, focus rings, and reduce motion.",
        ar: "مرشحات ألوان عمى الألوان مع معاينة فورية، وقارئ الشاشة Orca AT-SPI2، والتباين العالي، وحلقات التركيز، وتقليل الحركة.",
    },
    PhraseEntry {
        en: "Dark",
        ar: "داكن",
    },
    PhraseEntry {
        en: "Data",
        ar: "البيانات",
    },
    PhraseEntry {
        en: "Date",
        ar: "التاريخ",
    },
    PhraseEntry {
        en: "Date & time",
        ar: "التاريخ والوقت",
    },
    PhraseEntry {
        en: "Date & time settings",
        ar: "إعدادات التاريخ والوقت",
    },
    PhraseEntry {
        en: "Date and Time",
        ar: "التاريخ والوقت",
    },
    PhraseEntry {
        en: "Date format",
        ar: "تنسيق التاريخ",
    },
    PhraseEntry {
        en: "Date modified",
        ar: "تاريخ التعديل",
    },
    PhraseEntry {
        en: "Day (weekly)",
        ar: "اليوم (أسبوعياً)",
    },
    PhraseEntry {
        en: "Daylight",
        ar: "ضوء النهار",
    },
    PhraseEntry {
        en: "Days",
        ar: "أيام",
    },
    PhraseEntry {
        en: "Dec",
        ar: "ديسمبر",
    },
    PhraseEntry {
        en: "December",
        ar: "ديسمبر",
    },
    PhraseEntry {
        en: "Decigrams",
        ar: "ديسيغرام",
    },
    PhraseEntry {
        en: "Decimal degrees, east positive.",
        ar: "درجات عشرية، الشرق موجب.",
    },
    PhraseEntry {
        en: "Decimal degrees, north positive. Filled by Location; typing here switches it to Manual.",
        ar: "درجات عشرية، الشمال موجب. يُملأ عبر الموقع؛ الكتابة هنا تحوّله إلى يدوي.",
    },
    PhraseEntry {
        en: "Dedicated GPU memory",
        ar: "ذاكرة GPU المخصصة",
    },
    PhraseEntry {
        en: "Dedicated GPU memory usage",
        ar: "استخدام ذاكرة GPU المخصصة",
    },
    PhraseEntry {
        en: "Deep OLED dark · balanced",
        ar: "داكن OLED عميق · متوازن",
    },
    PhraseEntry {
        en: "Deep indigo-black canvas paired with vivid cyan aurora ribbons",
        ar: "خلفية نيلية سوداء عميقة مع أشرطة شفق سماوية زاهية",
    },
    PhraseEntry {
        en: "Default",
        ar: "افتراضي",
    },
    PhraseEntry {
        en: "Default (driver auto)",
        ar: "افتراضي (تلقائي من التعريف)",
    },
    PhraseEntry {
        en: "Default (no active outputs)",
        ar: "افتراضي (لا توجد مخارج نشطة)",
    },
    PhraseEntry {
        en: "Default Programs",
        ar: "البرامج الافتراضية",
    },
    PhraseEntry {
        en: "Default applications",
        ar: "التطبيقات الافتراضية",
    },
    PhraseEntry {
        en: "Default apps",
        ar: "التطبيقات الافتراضية",
    },
    PhraseEntry {
        en: "Default apps by file type",
        ar: "التطبيقات الافتراضية حسب نوع الملف",
    },
    PhraseEntry {
        en: "Default apps by protocol",
        ar: "التطبيقات الافتراضية حسب البروتوكول",
    },
    PhraseEntry {
        en: "Default apps, startup, app options",
        ar: "التطبيقات الافتراضية، بدء التشغيل، خيارات التطبيقات",
    },
    PhraseEntry {
        en: "Default avatar",
        ar: "الصورة الرمزية الافتراضية",
    },
    PhraseEntry {
        en: "Default gateway",
        ar: "البوابة الافتراضية",
    },
    PhraseEntry {
        en: "Default view",
        ar: "العرض الافتراضي",
    },
    PhraseEntry {
        en: "Degrees",
        ar: "درجات",
    },
    PhraseEntry {
        en: "Dekagrams",
        ar: "ديكاغرام",
    },
    PhraseEntry {
        en: "Delete",
        ar: "حذف",
    },
    PhraseEntry {
        en: "Delete File",
        ar: "حذف الملف",
    },
    PhraseEntry {
        en: "Delete Permanently",
        ar: "حذف نهائي",
    },
    PhraseEntry {
        en: "Delete permanently",
        ar: "حذف نهائياً",
    },
    PhraseEntry {
        en: "Delete usage history",
        ar: "حذف سجل الاستخدام",
    },
    PhraseEntry {
        en: "Delete word left / right",
        ar: "حذف كلمة يساراً / يميناً",
    },
    PhraseEntry {
        en: "Deleted items can be restored from the Recycle Bin.",
        ar: "يمكن استعادة العناصر المحذوفة من سلة المحذوفات.",
    },
    PhraseEntry {
        en: "Deleting",
        ar: "جارٍ الحذف",
    },
    PhraseEntry {
        en: "Denmark - Krone",
        ar: "الدنمارك - كرونة",
    },
    PhraseEntry {
        en: "Descending",
        ar: "تنازلي",
    },
    PhraseEntry {
        en: "Description",
        ar: "الوصف",
    },
    PhraseEntry {
        en: "Design your palette, check WCAG AA contrast, save & apply, or export",
        ar: "صمّم لوحة الألوان، وتحقق من تباين WCAG AA، واحفظ وطبّق أو صدّر",
    },
    PhraseEntry {
        en: "Desktop",
        ar: "سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop & Icons",
        ar: "سطح المكتب والأيقونات",
    },
    PhraseEntry {
        en: "Desktop (AC)",
        ar: "سطح المكتب (AC)",
    },
    PhraseEntry {
        en: "Desktop (create shortcut)",
        ar: "سطح المكتب (إنشاء اختصار)",
    },
    PhraseEntry {
        en: "Desktop Icon Settings",
        ar: "إعدادات أيقونات سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop Icons",
        ar: "أيقونات سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop Snappiness — VRAM Idle Floor (Anti-Jelly)",
        ar: "سلاسة سطح المكتب — الحد الأدنى لخمول VRAM (Anti-Jelly)",
    },
    PhraseEntry {
        en: "Desktop System Icons",
        ar: "أيقونات نظام سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop icon settings",
        ar: "إعدادات أيقونات سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop icons",
        ar: "أيقونات سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop resolution",
        ar: "دقة سطح المكتب",
    },
    PhraseEntry {
        en: "Desktop wallpaper",
        ar: "خلفية سطح المكتب",
    },
    PhraseEntry {
        en: "Destination folder:",
        ar: "مجلد الوجهة:",
    },
    PhraseEntry {
        en: "Details",
        ar: "التفاصيل",
    },
    PhraseEntry {
        en: "Details pane",
        ar: "جزء التفاصيل",
    },
    PhraseEntry {
        en: "Detected controls",
        ar: "عناصر التحكم المكتشفة",
    },
    PhraseEntry {
        en: "Detected graphics",
        ar: "الرسوميات المكتشفة",
    },
    PhraseEntry {
        en: "Detected pointer(s)",
        ar: "المؤشرات المكتشفة",
    },
    PhraseEntry {
        en: "Detecting graphics cards (sysfs, no card is woken up)…",
        ar: "جارٍ اكتشاف بطاقات الرسوميات (sysfs، دون إيقاظ أي بطاقة)…",
    },
    PhraseEntry {
        en: "Detecting…",
        ar: "جارٍ الاكتشاف…",
    },
    PhraseEntry {
        en: "Deuteranopia",
        ar: "عمى الأخضر",
    },
    PhraseEntry {
        en: "Deuteranopia (Green-Weak)",
        ar: "عمى الأخضر (ضعف تمييز الأخضر)",
    },
    PhraseEntry {
        en: "Development",
        ar: "التطوير",
    },
    PhraseEntry {
        en: "Device Manager",
        ar: "إدارة الأجهزة",
    },
    PhraseEntry {
        en: "Device Properties",
        ar: "خصائص الجهاز",
    },
    PhraseEntry {
        en: "Device Watcher",
        ar: "مراقب الأجهزة",
    },
    PhraseEntry {
        en: "Device encryption",
        ar: "تشفير الجهاز",
    },
    PhraseEntry {
        en: "Device name",
        ar: "اسم الجهاز",
    },
    PhraseEntry {
        en: "Device specifications",
        ar: "مواصفات الجهاز",
    },
    PhraseEntry {
        en: "Device status:",
        ar: "حالة الجهاز:",
    },
    PhraseEntry {
        en: "Device status: This device is working properly.",
        ar: "حالة الجهاز: يعمل هذا الجهاز بشكل صحيح.",
    },
    PhraseEntry {
        en: "Device:",
        ar: "الجهاز:",
    },
    PhraseEntry {
        en: "Devices",
        ar: "الأجهزة",
    },
    PhraseEntry {
        en: "Devices and Printers",
        ar: "الأجهزة والطابعات",
    },
    PhraseEntry {
        en: "Devices and drives",
        ar: "الأجهزة ومحركات الأقراص",
    },
    PhraseEntry {
        en: "Devices:",
        ar: "الأجهزة:",
    },
    PhraseEntry {
        en: "Diagnostics, Stability & Benchmark",
        ar: "التشخيص والاستقرار واختبار الأداء",
    },
    PhraseEntry {
        en: "Diagonal Resize 1",
        ar: "تغيير الحجم قطرياً 1",
    },
    PhraseEntry {
        en: "Diagonal Resize 2",
        ar: "تغيير الحجم قطرياً 2",
    },
    PhraseEntry {
        en: "Dictation",
        ar: "الإملاء الصوتي",
    },
    PhraseEntry {
        en: "Dictation (Scroll Lock)",
        ar: "الإملاء الصوتي (Scroll Lock)",
    },
    PhraseEntry {
        en: "Dictation model",
        ar: "نموذج الإملاء",
    },
    PhraseEntry {
        en: "Did you mean…?",
        ar: "هل تقصد…؟",
    },
    PhraseEntry {
        en: "Digital Rain",
        ar: "المطر الرقمي",
    },
    PhraseEntry {
        en: "Digital Rain: ultra-crisp 4K cascading cipher glyphs with glowing heads and fading trails.",
        ar: "المطر الرقمي: رموز تشفير متساقطة بدقة 4K فائقة الوضوح برؤوس متوهجة وذيول متلاشية.",
    },
    PhraseEntry {
        en: "Digits:",
        ar: "الأرقام:",
    },
    PhraseEntry {
        en: "Direct",
        ar: "مباشر",
    },
    PhraseEntry {
        en: "Disable",
        ar: "تعطيل",
    },
    PhraseEntry {
        en: "Disable / Enable",
        ar: "تعطيل / تمكين",
    },
    PhraseEntry {
        en: "Disabled",
        ar: "معطّل",
    },
    PhraseEntry {
        en: "Disc Image File",
        ar: "ملف صورة قرص",
    },
    PhraseEntry {
        en: "Discard Kept Unsaved Text...",
        ar: "تجاهل النص غير المحفوظ المحتفظ به...",
    },
    PhraseEntry {
        en: "Discharging",
        ar: "جاري التفريغ",
    },
    PhraseEntry {
        en: "Disconnect",
        ar: "قطع الاتصال",
    },
    PhraseEntry {
        en: "Disconnect Network Drives",
        ar: "قطع اتصال محركات أقراص الشبكة",
    },
    PhraseEntry {
        en: "Disconnect network drive...",
        ar: "قطع اتصال محرك أقراص الشبكة...",
    },
    PhraseEntry {
        en: "Disconnected",
        ar: "غير متصل",
    },
    PhraseEntry {
        en: "Discord",
        ar: "Discord",
    },
    PhraseEntry {
        en: "Discrete",
        ar: "منفصل",
    },
    PhraseEntry {
        en: "Discrete / Display",
        ar: "منفصل / عرض",
    },
    PhraseEntry {
        en: "Disk",
        ar: "القرص",
    },
    PhraseEntry {
        en: "Disk Cleanup",
        ar: "تنظيف القرص",
    },
    PhraseEntry {
        en: "Disk Management",
        ar: "إدارة الأقراص",
    },
    PhraseEntry {
        en: "Disk space for the recent items",
        ar: "مساحة القرص للعناصر الأخيرة",
    },
    PhraseEntry {
        en: "Disk transfer rate",
        ar: "معدل نقل القرص",
    },
    PhraseEntry {
        en: "Dismiss",
        ar: "تجاهل",
    },
    PhraseEntry {
        en: "Display",
        ar: "العرض",
    },
    PhraseEntry {
        en: "Display & Frame Pacing",
        ar: "العرض وتنظيم الإطارات",
    },
    PhraseEntry {
        en: "Display & Visual Clarity",
        ar: "العرض والوضوح البصري",
    },
    PhraseEntry {
        en: "Display & graphics fixes",
        ar: "إصلاحات العرض والرسوميات",
    },
    PhraseEntry {
        en: "Display delete confirmation dialog",
        ar: "إظهار مربع حوار تأكيد الحذف",
    },
    PhraseEntry {
        en: "Display information",
        ar: "معلومات العرض",
    },
    PhraseEntry {
        en: "Display language (111 global languages)",
        ar: "لغة العرض (111 لغة عالمية)",
    },
    PhraseEntry {
        en: "Display language (50 global languages)",
        ar: "لغة العرض (50 لغة عالمية)",
    },
    PhraseEntry {
        en: "Display language, keyboard layouts & region formats",
        ar: "لغة العرض وتخطيطات لوحة المفاتيح وتنسيقات المنطقة",
    },
    PhraseEntry {
        en: "Display name (optional)",
        ar: "اسم العرض (اختياري)",
    },
    PhraseEntry {
        en: "Display resolution",
        ar: "دقة العرض",
    },
    PhraseEntry {
        en: "Display resolution and refresh rate",
        ar: "دقة العرض ومعدل التحديث",
    },
    PhraseEntry {
        en: "Display settings",
        ar: "إعدادات العرض",
    },
    PhraseEntry {
        en: "Display settings saved",
        ar: "تم حفظ إعدادات العرض",
    },
    PhraseEntry {
        en: "Display, notifications, clipboard, performance",
        ar: "العرض، الإشعارات، الحافظة، الأداء",
    },
    PhraseEntry {
        en: "DisplayPort",
        ar: "DisplayPort",
    },
    PhraseEntry {
        en: "Dnipro",
        ar: "دنيبرو",
    },
    PhraseEntry {
        en: "Do Not Disturb",
        ar: "عدم الإزعاج",
    },
    PhraseEntry {
        en: "Do nothing",
        ar: "عدم القيام بأي إجراء",
    },
    PhraseEntry {
        en: "Do you want to replace it?",
        ar: "هل تريد استبداله؟",
    },
    PhraseEntry {
        en: "Do you want to replace them?",
        ar: "هل تريد استبدالها؟",
    },
    PhraseEntry {
        en: "Document",
        ar: "مستند",
    },
    PhraseEntry {
        en: "Documents",
        ar: "المستندات",
    },
    PhraseEntry {
        en: "Domain:",
        ar: "النطاق:",
    },
    PhraseEntry {
        en: "Don't Save",
        ar: "عدم الحفظ",
    },
    PhraseEntry {
        en: "Don't move files to Recycle Bin (delete immediately)",
        ar: "عدم نقل الملفات إلى سلة المحذوفات (حذف فوري)",
    },
    PhraseEntry {
        en: "Don't move files to the Recycle Bin.",
        ar: "عدم نقل الملفات إلى سلة المحذوفات.",
    },
    PhraseEntry {
        en: "Don't show hidden files, folders, or drives",
        ar: "عدم إظهار الملفات أو المجلدات أو محركات الأقراص المخفية",
    },
    PhraseEntry {
        en: "Done",
        ar: "تم",
    },
    PhraseEntry {
        en: "Done editing",
        ar: "انتهى التحرير",
    },
    PhraseEntry {
        en: "Double-click empty space to go up (..)",
        ar: "انقر نقراً مزدوجاً على المساحة الفارغة للصعود (..)",
    },
    PhraseEntry {
        en: "Double-click empty space to go up a folder",
        ar: "انقر نقراً مزدوجاً على المساحة الفارغة للصعود مجلداً",
    },
    PhraseEntry {
        en: "Double-click speed",
        ar: "سرعة النقر المزدوج",
    },
    PhraseEntry {
        en: "Double-click the folder to test your setting. If the folder does not open or close, try using a slower setting.",
        ar: "انقر نقراً مزدوجاً على المجلد لاختبار إعدادك. إذا لم يُفتح المجلد أو يُغلق، فجرّب إعداداً أبطأ.",
    },
    PhraseEntry {
        en: "Downloads",
        ar: "التنزيلات",
    },
    PhraseEntry {
        en: "Drag a window to the left/right edge for halves, corners for quarters, or top edge to maximize.",
        ar: "اسحب النافذة إلى الحافة اليسرى/اليمنى للنصفين، أو الزوايا للأرباع، أو الحافة العلوية للتكبير.",
    },
    PhraseEntry {
        en: "Drag rows to reorder or toggle switches to hide. Shift+right-click shows all.",
        ar: "اسحب الصفوف لإعادة الترتيب أو بدّل المفاتيح للإخفاء. Shift+نقر أيمن يُظهر الكل.",
    },
    PhraseEntry {
        en: "Drag the shared border between glued windows to resize both in lockstep (hold Alt to resize one alone).",
        ar: "اسحب الحد المشترك بين النوافذ الملتصقة لتغيير حجم كلتيهما معاً (اضغط مع الاستمرار على Alt لتغيير حجم واحدة فقط).",
    },
    PhraseEntry {
        en: "Drive:",
        ar: "محرك الأقراص:",
    },
    PhraseEntry {
        en: "Driver",
        ar: "برنامج التشغيل",
    },
    PhraseEntry {
        en: "Driver Layout",
        ar: "تخطيط برنامج التشغيل",
    },
    PhraseEntry {
        en: "Driver version:",
        ar: "إصدار برنامج التشغيل:",
    },
    PhraseEntry {
        en: "Driver · Cores",
        ar: "برنامج التشغيل · الأنوية",
    },
    PhraseEntry {
        en: "Drives and their backup rows",
        ar: "محركات الأقراص وصفوف نسخها الاحتياطي",
    },
    PhraseEntry {
        en: "Drop icon here to hide",
        ar: "أفلت الأيقونة هنا لإخفائها",
    },
    PhraseEntry {
        en: "Drops down 6 curated layouts (50/50, 67/33, 3 Columns, 25/50/25, Main + 2, 2x2 Grid) at the top center.",
        ar: "ينسدل بـ 6 تخطيطات مختارة (50/50، 67/33، 3 أعمدة، 25/50/25، رئيسي + 2، شبكة 2×2) في أعلى المنتصف.",
    },
    PhraseEntry {
        en: "Dual pane",
        ar: "لوحة مزدوجة",
    },
    PhraseEntry {
        en: "Duplicate",
        ar: "تكرار",
    },
    PhraseEntry {
        en: "Duplicating",
        ar: "جارٍ التكرار",
    },
    PhraseEntry {
        en: "Dutch",
        ar: "الهولندية",
    },
    PhraseEntry {
        en: "Each choice applies at once and changes nothing else",
        ar: "يُطبَّق كل خيار فوراً ولا يغيّر شيئاً آخر",
    },
    PhraseEntry {
        en: "Each follows the choice above unless a look is pinned for it here (or in its own menu).",
        ar: "يتبع كلٌّ منها الخيار أعلاه ما لم يُثبَّت له مظهر هنا (أو في قائمته الخاصة).",
    },
    PhraseEntry {
        en: "Ease of Access Center",
        ar: "مركز سهولة الوصول",
    },
    PhraseEntry {
        en: "Edge Snap",
        ar: "التقاط الحواف",
    },
    PhraseEntry {
        en: "Edit",
        ar: "تحرير",
    },
    PhraseEntry {
        en: "Edit address bar",
        ar: "تحرير شريط العناوين",
    },
    PhraseEntry {
        en: "Edit quick actions",
        ar: "تحرير الإجراءات السريعة",
    },
    PhraseEntry {
        en: "Edit this menu",
        ar: "تحرير هذه القائمة",
    },
    PhraseEntry {
        en: "Edit with Notepad",
        ar: "تحرير باستخدام المفكرة",
    },
    PhraseEntry {
        en: "Edit with Paint",
        ar: "تحرير باستخدام الرسام",
    },
    PhraseEntry {
        en: "Editing & Selection",
        ar: "التحرير والتحديد",
    },
    PhraseEntry {
        en: "Edition",
        ar: "الإصدار",
    },
    PhraseEntry {
        en: "Education",
        ar: "التعليم",
    },
    PhraseEntry {
        en: "Egypt - Pound",
        ar: "مصر - جنيه",
    },
    PhraseEntry {
        en: "Eject",
        ar: "إخراج",
    },
    PhraseEntry {
        en: "Elastic",
        ar: "مرن",
    },
    PhraseEntry {
        en: "Electron volts",
        ar: "إلكترون فولت",
    },
    PhraseEntry {
        en: "Elevated cards · max contrast",
        ar: "بطاقات بارزة · أقصى تباين",
    },
    PhraseEntry {
        en: "Emerald",
        ar: "زمردي",
    },
    PhraseEntry {
        en: "Empty",
        ar: "فارغ",
    },
    PhraseEntry {
        en: "Empty Recycle Bin",
        ar: "إفراغ سلة المحذوفات",
    },
    PhraseEntry {
        en: "Empty archive (0 entries)",
        ar: "أرشيف فارغ (0 عناصر)",
    },
    PhraseEntry {
        en: "Empty folder",
        ar: "مجلد فارغ",
    },
    PhraseEntry {
        en: "Emptying",
        ar: "جارٍ الإفراغ",
    },
    PhraseEntry {
        en: "Emptying the Recycle Bin",
        ar: "جارٍ إفراغ سلة المحذوفات",
    },
    PhraseEntry {
        en: "Emptying the Recycle Bin...",
        ar: "جارٍ إفراغ سلة المحذوفات...",
    },
    PhraseEntry {
        en: "Emptying...",
        ar: "جارٍ الإفراغ...",
    },
    PhraseEntry {
        en: "Enable",
        ar: "تمكين",
    },
    PhraseEntry {
        en: "Enable Shift-drag Power Zones overlay",
        ar: "تمكين تراكب مناطق الطاقة بالسحب مع Shift",
    },
    PhraseEntry {
        en: "Enable Win+1..9 taskbar app shortcuts",
        ar: "تمكين اختصارات تطبيقات شريط المهام Win+1..9",
    },
    PhraseEntry {
        en: "Enable custom wheel scroll scaling",
        ar: "تمكين تحجيم تمرير العجلة المخصص",
    },
    PhraseEntry {
        en: "Enable event sounds",
        ar: "تمكين أصوات الأحداث",
    },
    PhraseEntry {
        en: "Enable middle-click paste (primary selection)",
        ar: "تمكين اللصق بالزر الأوسط (التحديد الأساسي)",
    },
    PhraseEntry {
        en: "Enabled",
        ar: "مُمكّن",
    },
    PhraseEntry {
        en: "End process",
        ar: "إنهاء العملية",
    },
    PhraseEntry {
        en: "End process tree",
        ar: "إنهاء شجرة العمليات",
    },
    PhraseEntry {
        en: "End task",
        ar: "إنهاء المهمة",
    },
    PhraseEntry {
        en: "Energy",
        ar: "الطاقة",
    },
    PhraseEntry {
        en: "Energy Performance Preference (EPP)",
        ar: "تفضيل أداء الطاقة (EPP)",
    },
    PhraseEntry {
        en: "English (UK)",
        ar: "الإنجليزية (المملكة المتحدة)",
    },
    PhraseEntry {
        en: "English (US)",
        ar: "الإنجليزية (الولايات المتحدة)",
    },
    PhraseEntry {
        en: "Enhance pointer precision",
        ar: "تحسين دقة المؤشر",
    },
    PhraseEntry {
        en: "Enter a hex color (#rrggbb)",
        ar: "أدخل لوناً سداسي عشري (#rrggbb)",
    },
    PhraseEntry {
        en: "Enter network credentials",
        ar: "أدخل بيانات اعتماد الشبكة",
    },
    PhraseEntry {
        en: "Enter the name of a program, folder, document or web address, and it opens.",
        ar: "أدخل اسم برنامج أو مجلد أو مستند أو عنوان ويب وسيتم فتحه.",
    },
    PhraseEntry {
        en: "Enter theme name...",
        ar: "أدخل اسم السمة...",
    },
    PhraseEntry {
        en: "Enter your 48-digit BitLocker recovery key (hyphens optional):",
        ar: "أدخل مفتاح استرداد BitLocker المكون من 48 رقماً (الواصلات اختيارية):",
    },
    PhraseEntry {
        en: "Enter your LUKS passphrase:",
        ar: "أدخل عبارة مرور LUKS:",
    },
    PhraseEntry {
        en: "Enter: Confirm · S/R/Z/L/K: Instant · Esc: Cancel",
        ar: "Enter: تأكيد · S/R/Z/L/K: فوري · Esc: إلغاء",
    },
    PhraseEntry {
        en: "Enter: Run · Ctrl+Enter: Admin · Tab: Complete",
        ar: "Enter: تشغيل · Ctrl+Enter: مسؤول · Tab: إكمال",
    },
    PhraseEntry {
        en: "Entry file contents:",
        ar: "محتويات ملف الإدخال:",
    },
    PhraseEntry {
        en: "Environment",
        ar: "البيئة",
    },
    PhraseEntry {
        en: "Environment-level FPS limiters used by compatibility translation layers.",
        ar: "محددات FPS على مستوى البيئة المستخدمة من طبقات ترجمة التوافق.",
    },
    PhraseEntry {
        en: "Error",
        ar: "خطأ",
    },
    PhraseEntry {
        en: "Error checking",
        ar: "خطأ أثناء الفحص",
    },
    PhraseEntry {
        en: "Escape",
        ar: "Escape",
    },
    PhraseEntry {
        en: "Esports",
        ar: "الرياضات الإلكترونية",
    },
    PhraseEntry {
        en: "Esports Dark",
        ar: "الرياضات الإلكترونية الداكن",
    },
    PhraseEntry {
        en: "Esports Input Profile",
        ar: "ملف تعريف إدخال الرياضات الإلكترونية",
    },
    PhraseEntry {
        en: "Esports PC",
        ar: "حاسوب الرياضات الإلكترونية",
    },
    PhraseEntry {
        en: "Esports Pro Mouse Lab (Polling Rate, Flatness & Accel Spotter)",
        ar: "مختبر فأرة الرياضات الإلكترونية الاحترافي (معدل الاقتراع، التسطيح وكاشف التسارع)",
    },
    PhraseEntry {
        en: "Esports Stealth",
        ar: "الرياضات الإلكترونية الخفي",
    },
    PhraseEntry {
        en: "Ethernet",
        ar: "إيثرنت",
    },
    PhraseEntry {
        en: "Ethernet: Connected",
        ar: "إيثرنت: متصل",
    },
    PhraseEntry {
        en: "Ethiopia - Birr",
        ar: "إثيوبيا - بر",
    },
    PhraseEntry {
        en: "Europe - Euro",
        ar: "أوروبا - يورو",
    },
    PhraseEntry {
        en: "Event Viewer",
        ar: "عارض الأحداث",
    },
    PhraseEntry {
        en: "Event Viewer tray watcher",
        ar: "مراقب عارض الأحداث في الصينية",
    },
    PhraseEntry {
        en: "Event Watcher",
        ar: "مراقب الأحداث",
    },
    PhraseEntry {
        en: "Event notifications",
        ar: "إشعارات الأحداث",
    },
    PhraseEntry {
        en: "Event sounds",
        ar: "أصوات الأحداث",
    },
    PhraseEntry {
        en: "Every USB controller, what shares it, and how fast each device can report. Read-only, no root needed.",
        ar: "كل متحكم USB، وما يشاركه، وسرعة استجابة كل جهاز. للقراءة فقط، دون صلاحيات root.",
    },
    PhraseEntry {
        en: "Every day",
        ar: "كل يوم",
    },
    PhraseEntry {
        en: "Every drive letter is in use.",
        ar: "جميع أحرف الأقراص قيد الاستخدام.",
    },
    PhraseEntry {
        en: "Every icon of the system in one place: change, reset, icon packs.",
        ar: "جميع أيقونات النظام في مكان واحد: تغيير، إعادة تعيين، حزم أيقونات.",
    },
    PhraseEntry {
        en: "Every icon of the system in one place: change, reset, import and export icons and icon packs.",
        ar: "جميع أيقونات النظام في مكان واحد: تغيير، إعادة تعيين، استيراد وتصدير الأيقونات وحزمها.",
    },
    PhraseEntry {
        en: "Exabits",
        ar: "إكسابت",
    },
    PhraseEntry {
        en: "Exabytes",
        ar: "إكسابايت",
    },
    PhraseEntry {
        en: "Exact pixel dimensions and hover delay.",
        ar: "الأبعاد الدقيقة بالبكسل وتأخير التحويم.",
    },
    PhraseEntry {
        en: "Exbibits",
        ar: "إكسبيبت",
    },
    PhraseEntry {
        en: "Exbibytes",
        ar: "إكسبيبايت",
    },
    PhraseEntry {
        en: "Executable",
        ar: "ملف تنفيذي",
    },
    PhraseEntry {
        en: "Executable file",
        ar: "ملف تنفيذي",
    },
    PhraseEntry {
        en: "Execute",
        ar: "تنفيذ",
    },
    PhraseEntry {
        en: "Execution device",
        ar: "جهاز التنفيذ",
    },
    PhraseEntry {
        en: "Existing: (unknown)",
        ar: "الحالي: (غير معروف)",
    },
    PhraseEntry {
        en: "Exit",
        ar: "خروج",
    },
    PhraseEntry {
        en: "Expand",
        ar: "توسيع",
    },
    PhraseEntry {
        en: "Expand all",
        ar: "توسيع الكل",
    },
    PhraseEntry {
        en: "Explorer Options",
        ar: "خيارات المستكشف",
    },
    PhraseEntry {
        en: "Export PDF",
        ar: "تصدير PDF",
    },
    PhraseEntry {
        en: "Export Theme",
        ar: "تصدير السمة",
    },
    PhraseEntry {
        en: "Export VEMAKUIA Theme",
        ar: "تصدير سمة VEMAKUIA",
    },
    PhraseEntry {
        en: "Extended Noto script fonts pack",
        ar: "حزمة خطوط Noto الموسّعة للنصوص",
    },
    PhraseEntry {
        en: "External GRUB override",
        ar: "تجاوز GRUB خارجي",
    },
    PhraseEntry {
        en: "Extra large icons",
        ar: "أيقونات كبيرة جداً",
    },
    PhraseEntry {
        en: "Extra large icons (256)",
        ar: "أيقونات كبيرة جداً (256)",
    },
    PhraseEntry {
        en: "Extract",
        ar: "استخراج",
    },
    PhraseEntry {
        en: "Extract All",
        ar: "استخراج الكل",
    },
    PhraseEntry {
        en: "Extract All...",
        ar: "استخراج الكل...",
    },
    PhraseEntry {
        en: "Extract all here...",
        ar: "استخراج الكل هنا...",
    },
    PhraseEntry {
        en: "Extract each to its own folder",
        ar: "استخراج كلٍّ إلى مجلده الخاص",
    },
    PhraseEntry {
        en: "Extract failed",
        ar: "فشل الاستخراج",
    },
    PhraseEntry {
        en: "Extract here",
        ar: "استخراج هنا",
    },
    PhraseEntry {
        en: "Extract selected...",
        ar: "استخراج المحدد...",
    },
    PhraseEntry {
        en: "Extract to folder",
        ar: "استخراج إلى مجلد",
    },
    PhraseEntry {
        en: "Extracting",
        ar: "جارٍ الاستخراج",
    },
    PhraseEntry {
        en: "Fade",
        ar: "تلاشي",
    },
    PhraseEntry {
        en: "Fahrenheit",
        ar: "فهرنهايت",
    },
    PhraseEntry {
        en: "Family & other users",
        ar: "العائلة والمستخدمون الآخرون",
    },
    PhraseEntry {
        en: "Fan n/a",
        ar: "المروحة غير متوفرة",
    },
    PhraseEntry {
        en: "Fan speed",
        ar: "سرعة المروحة",
    },
    PhraseEntry {
        en: "Fast",
        ar: "سريع",
    },
    PhraseEntry {
        en: "Fast (2×)",
        ar: "سريع (2×)",
    },
    PhraseEntry {
        en: "Fast native X11 Settings Hub & Classic Control Panel > System.",
        ar: "مركز إعدادات X11 أصيل وسريع ولوحة التحكم الكلاسيكية > النظام.",
    },
    PhraseEntry {
        en: "Fast, native tabbed file manager for VemakuiaOS with archive, search, and media tools.",
        ar: "مدير ملفات أصيل وسريع بألسنة تبويب لنظام VemakuiaOS مع أدوات الأرشفة والبحث والوسائط.",
    },
    PhraseEntry {
        en: "Fast/Slow",
        ar: "سريع/بطيء",
    },
    PhraseEntry {
        en: "Fastest active display",
        ar: "أسرع شاشة نشطة",
    },
    PhraseEntry {
        en: "Fastest-display GPU sync pinning disabled.",
        ar: "تم تعطيل تثبيت مزامنة GPU بأسرع شاشة.",
    },
    PhraseEntry {
        en: "Fastest-display GPU sync pinning enabled.",
        ar: "تم تفعيل تثبيت مزامنة GPU بأسرع شاشة.",
    },
    PhraseEntry {
        en: "Feb",
        ar: "فبراير",
    },
    PhraseEntry {
        en: "February",
        ar: "فبراير",
    },
    PhraseEntry {
        en: "Feet",
        ar: "قدم",
    },
    PhraseEntry {
        en: "Feet per second",
        ar: "قدم في الثانية",
    },
    PhraseEntry {
        en: "Fewer details",
        ar: "تفاصيل أقل",
    },
    PhraseEntry {
        en: "File",
        ar: "ملف",
    },
    PhraseEntry {
        en: "File Explorer",
        ar: "مستكشف الملفات",
    },
    PhraseEntry {
        en: "File Explorer options",
        ar: "خيارات مستكشف الملفات",
    },
    PhraseEntry {
        en: "File Manager Proxy",
        ar: "وكيل مدير الملفات",
    },
    PhraseEntry {
        en: "File Operation Error",
        ar: "خطأ في عملية الملف",
    },
    PhraseEntry {
        en: "File Operations",
        ar: "عمليات الملفات",
    },
    PhraseEntry {
        en: "File System",
        ar: "نظام الملفات",
    },
    PhraseEntry {
        en: "File an issue or track bug reports",
        ar: "الإبلاغ عن مشكلة أو تتبع تقارير الأخطاء",
    },
    PhraseEntry {
        en: "File folder",
        ar: "مجلد ملفات",
    },
    PhraseEntry {
        en: "File manager",
        ar: "مدير الملفات",
    },
    PhraseEntry {
        en: "File name extensions",
        ar: "ملحقات أسماء الملفات",
    },
    PhraseEntry {
        en: "File name:",
        ar: "اسم الملف:",
    },
    PhraseEntry {
        en: "File path:",
        ar: "مسار الملف:",
    },
    PhraseEntry {
        en: "File size:",
        ar: "حجم الملف:",
    },
    PhraseEntry {
        en: "File system:",
        ar: "نظام الملفات:",
    },
    PhraseEntry {
        en: "Files",
        ar: "الملفات",
    },
    PhraseEntry {
        en: "Files will be extracted to this folder:",
        ar: "سيتم استخراج الملفات إلى هذا المجلد:",
    },
    PhraseEntry {
        en: "Files, Encodings & Line Endings",
        ar: "الملفات والترميزات ونهايات الأسطر",
    },
    PhraseEntry {
        en: "Fill",
        ar: "تعبئة",
    },
    PhraseEntry {
        en: "Filter strength",
        ar: "قوة المرشّح",
    },
    PhraseEntry {
        en: "Filter:",
        ar: "تصفية:",
    },
    PhraseEntry {
        en: "Find & Replace",
        ar: "بحث واستبدال",
    },
    PhraseEntry {
        en: "Find / find next / find previous",
        ar: "بحث / بحث عن التالي / بحث عن السابق",
    },
    PhraseEntry {
        en: "Find Next",
        ar: "بحث عن التالي",
    },
    PhraseEntry {
        en: "Find Previous",
        ar: "بحث عن السابق",
    },
    PhraseEntry {
        en: "Find a CPU-direct, unshared controller for a 4K / 8K receiver.",
        ar: "ابحث عن متحكّم متصل مباشرة بالمعالج وغير مشارك لمستقبل 4K / 8K.",
    },
    PhraseEntry {
        en: "Find a setting",
        ar: "البحث عن إعداد",
    },
    PhraseEntry {
        en: "Find what:",
        ar: "البحث عن:",
    },
    PhraseEntry {
        en: "Find, Replace, Go To, word wrap, zoom, printing, and clickable status bar controls",
        ar: "بحث، استبدال، انتقال إلى، التفاف الكلمات، التكبير، الطباعة، وعناصر شريط الحالة القابلة للنقر",
    },
    PhraseEntry {
        en: "Find...",
        ar: "بحث...",
    },
    PhraseEntry {
        en: "Find:",
        ar: "بحث:",
    },
    PhraseEntry {
        en: "Finish",
        ar: "إنهاء",
    },
    PhraseEntry {
        en: "Finished",
        ar: "مكتمل",
    },
    PhraseEntry {
        en: "Firewall",
        ar: "جدار الحماية",
    },
    PhraseEntry {
        en: "Firewall & network protection",
        ar: "جدار الحماية وحماية الشبكة",
    },
    PhraseEntry {
        en: "Firewall active (UFW)",
        ar: "جدار الحماية نشط (UFW)",
    },
    PhraseEntry {
        en: "Firewall off (manual user control)",
        ar: "جدار الحماية متوقف (تحكم يدوي من المستخدم)",
    },
    PhraseEntry {
        en: "Firewall settings",
        ar: "إعدادات جدار الحماية",
    },
    PhraseEntry {
        en: "First day of the week (shell-wide)",
        ar: "أول يوم في الأسبوع (على مستوى الواجهة)",
    },
    PhraseEntry {
        en: "First day of the week in the calendar",
        ar: "أول يوم في الأسبوع بالتقويم",
    },
    PhraseEntry {
        en: "First day of week",
        ar: "أول يوم في الأسبوع",
    },
    PhraseEntry {
        en: "First quarter",
        ar: "الربع الأول",
    },
    PhraseEntry {
        en: "Fit",
        ar: "ملاءمة",
    },
    PhraseEntry {
        en: "Flat",
        ar: "مسطّح",
    },
    PhraseEntry {
        en: "Flat 1:1 (zero acceleration)",
        ar: "مسطّح 1:1 (دون تسارع)",
    },
    PhraseEntry {
        en: "Flat profile (no pointer acceleration)",
        ar: "وضع مسطّح (دون تسارع للمؤشر)",
    },
    PhraseEntry {
        en: "Floating pointer",
        ar: "مؤشر عائم",
    },
    PhraseEntry {
        en: "Floating windows get rounded corners; maximized, snapped and full-screen windows stay square.",
        ar: "تحصل النوافذ العائمة على زوايا دائرية؛ وتبقى النوافذ المكبّرة والمحاذية وملء الشاشة بزوايا قائمة.",
    },
    PhraseEntry {
        en: "Fluid ounces (UK)",
        ar: "أونصة سائلة (بريطانية)",
    },
    PhraseEntry {
        en: "Fluid ounces (US)",
        ar: "أونصة سائلة (أمريكية)",
    },
    PhraseEntry {
        en: "Focus",
        ar: "التركيز",
    },
    PhraseEntry {
        en: "Focus Assist (Do Not Disturb)",
        ar: "مساعد التركيز (عدم الإزعاج)",
    },
    PhraseEntry {
        en: "Focus Mode",
        ar: "وضع التركيز",
    },
    PhraseEntry {
        en: "Focus Mode active",
        ar: "وضع التركيز نشط",
    },
    PhraseEntry {
        en: "Focus Split (67 / 33)",
        ar: "تقسيم التركيز (67 / 33)",
    },
    PhraseEntry {
        en: "Focus assist",
        ar: "مساعد التركيز",
    },
    PhraseEntry {
        en: "Focus live search box",
        ar: "التركيز على مربع البحث الفوري",
    },
    PhraseEntry {
        en: "Folder",
        ar: "مجلد",
    },
    PhraseEntry {
        en: "Folder Options",
        ar: "خيارات المجلد",
    },
    PhraseEntry {
        en: "Folder Sharing",
        ar: "مشاركة المجلدات",
    },
    PhraseEntry {
        en: "Folder artwork, icon sizing, and grid behaviour",
        ar: "رسوم المجلدات وحجم الأيقونات وسلوك الشبكة",
    },
    PhraseEntry {
        en: "Folder icons",
        ar: "أيقونات المجلدات",
    },
    PhraseEntry {
        en: "Folder path:",
        ar: "مسار المجلد:",
    },
    PhraseEntry {
        en: "Folder previews",
        ar: "معاينات المجلدات",
    },
    PhraseEntry {
        en: "Folder previews on folder icons",
        ar: "معاينات المجلدات على أيقونات المجلدات",
    },
    PhraseEntry {
        en: "Folder views",
        ar: "طرق عرض المجلد",
    },
    PhraseEntry {
        en: "Folder:",
        ar: "المجلد:",
    },
    PhraseEntry {
        en: "Folders",
        ar: "المجلدات",
    },
    PhraseEntry {
        en: "Folders first",
        ar: "المجلدات أولًا",
    },
    PhraseEntry {
        en: "Follow Accent",
        ar: "اتباع لون التمييز",
    },
    PhraseEntry {
        en: "Follow Power Plan automatically",
        ar: "اتباع خطة الطاقة تلقائيًا",
    },
    PhraseEntry {
        en: "Follow accent",
        ar: "اتباع لون التمييز",
    },
    PhraseEntry {
        en: "Follow shell",
        ar: "اتباع الواجهة",
    },
    PhraseEntry {
        en: "Follow the Shell",
        ar: "اتباع الواجهة",
    },
    PhraseEntry {
        en: "Follow the shell",
        ar: "اتباع الواجهة",
    },
    PhraseEntry {
        en: "Follow the shell (default)",
        ar: "اتباع الواجهة (افتراضي)",
    },
    PhraseEntry {
        en: "Follow the shell keeps the white pane in both modes.",
        ar: "خيار اتباع الواجهة يُبقي الجزء الأبيض في كلا الوضعين.",
    },
    PhraseEntry {
        en: "Follows Power Plan",
        ar: "يتبع خطة الطاقة",
    },
    PhraseEntry {
        en: "Font",
        ar: "الخط",
    },
    PhraseEntry {
        en: "Font Configuration",
        ar: "تكوين الخطوط",
    },
    PhraseEntry {
        en: "Font Viewer",
        ar: "عارض الخطوط",
    },
    PhraseEntry {
        en: "Font file",
        ar: "ملف الخط",
    },
    PhraseEntry {
        en: "Font size",
        ar: "حجم الخط",
    },
    PhraseEntry {
        en: "Font smoothing",
        ar: "تنعيم الخطوط",
    },
    PhraseEntry {
        en: "Font style:",
        ar: "نمط الخط:",
    },
    PhraseEntry {
        en: "Font...",
        ar: "الخط...",
    },
    PhraseEntry {
        en: "Font:",
        ar: "الخط:",
    },
    PhraseEntry {
        en: "Fonts",
        ar: "الخطوط",
    },
    PhraseEntry {
        en: "Fonts & text smoothing",
        ar: "الخطوط وتنعيم النص",
    },
    PhraseEntry {
        en: "Fonts folder",
        ar: "مجلد الخطوط",
    },
    PhraseEntry {
        en: "Fonts, Themes & Code Mode",
        ar: "الخطوط والسمات ووضع البرمجة",
    },
    PhraseEntry {
        en: "Food calories",
        ar: "سعرات غذائية",
    },
    PhraseEntry {
        en: "Foot-pounds",
        ar: "قدم-رطل",
    },
    PhraseEntry {
        en: "Foot-pounds/minute",
        ar: "قدم-رطل/دقيقة",
    },
    PhraseEntry {
        en: "Footer:",
        ar: "التذييل:",
    },
    PhraseEntry {
        en: "For 1 hour",
        ar: "لمدة ساعة واحدة",
    },
    PhraseEntry {
        en: "For 2 hours",
        ar: "لمدة ساعتين",
    },
    PhraseEntry {
        en: "For 30 minutes",
        ar: "لمدة 30 دقيقة",
    },
    PhraseEntry {
        en: "For folders that have no view of their own.",
        ar: "للمجلدات التي ليس لها طريقة عرض خاصة بها.",
    },
    PhraseEntry {
        en: "For games run through Proton (DXVK and VKD3D); native Linux games are not affected. 0 = no cap; otherwise 30 to 1000.",
        ar: "للألعاب التي تعمل عبر Proton (DXVK وVKD3D)؛ لا تتأثر ألعاب Linux الأصلية. 0 = دون حد؛ وإلا من 30 إلى 1000.",
    },
    PhraseEntry {
        en: "Force Pure Flat 1:1",
        ar: "فرض مسطّح خالص 1:1",
    },
    PhraseEntry {
        en: "Force close",
        ar: "فرض الإغلاق",
    },
    PhraseEntry {
        en: "Force kill",
        ar: "فرض الإنهاء",
    },
    PhraseEntry {
        en: "Force kill (SIGKILL)",
        ar: "فرض الإنهاء (SIGKILL)",
    },
    PhraseEntry {
        en: "Form factor:",
        ar: "عامل الشكل:",
    },
    PhraseEntry {
        en: "Format",
        ar: "تنسيق",
    },
    PhraseEntry {
        en: "Format JSON",
        ar: "تنسيق JSON",
    },
    PhraseEntry {
        en: "Format...",
        ar: "تهيئة...",
    },
    PhraseEntry {
        en: "Format:",
        ar: "التنسيق:",
    },
    PhraseEntry {
        en: "Formatted JSON (2-space indent)",
        ar: "JSON منسّق (مسافة بادئة بمسافتين)",
    },
    PhraseEntry {
        en: "Fr",
        ar: "جم",
    },
    PhraseEntry {
        en: "Frame cap for games (Proton)",
        ar: "حد الإطارات للألعاب (Proton)",
    },
    PhraseEntry {
        en: "Frame rate cap",
        ar: "حد معدل الإطارات",
    },
    PhraseEntry {
        en: "France",
        ar: "فرنسا",
    },
    PhraseEntry {
        en: "Free font packages in App Installer.",
        ar: "حزم خطوط مجانية في مثبّت التطبيقات.",
    },
    PhraseEntry {
        en: "Free space:",
        ar: "المساحة المتاحة:",
    },
    PhraseEntry {
        en: "Free to use, change and share: the code under the Unlicense, the art under CC0 1.0. No licence key, nothing to activate.",
        ar: "حر الاستخدام والتعديل والمشاركة: الشيفرة تحت رخصة Unlicense، والأعمال الفنية تحت CC0 1.0. لا مفتاح ترخيص، ولا شيء للتنشيط.",
    },
    PhraseEntry {
        en: "Frees CPU cores for the active game and freezes selected background apps (Win+G).",
        ar: "يُفرّغ أنوية المعالج للعبة النشطة ويُجمّد تطبيقات الخلفية المحددة (Win+G).",
    },
    PhraseEntry {
        en: "French",
        ar: "الفرنسية",
    },
    PhraseEntry {
        en: "Frequent folders",
        ar: "المجلدات المتكررة",
    },
    PhraseEntry {
        en: "Fri",
        ar: "الجمعة",
    },
    PhraseEntry {
        en: "Friday",
        ar: "الجمعة",
    },
    PhraseEntry {
        en: "Full",
        ar: "كامل",
    },
    PhraseEntry {
        en: "Full (0–255)",
        ar: "كامل (0–255)",
    },
    PhraseEntry {
        en: "Full (the preview pane beside the results)",
        ar: "كامل (جزء المعاينة بجانب النتائج)",
    },
    PhraseEntry {
        en: "Full DNxHR SQ + PCM (Best Resolve compatibility)",
        ar: "DNxHR SQ + PCM كامل (أفضل توافق مع Resolve)",
    },
    PhraseEntry {
        en: "Full computer name:",
        ar: "الاسم الكامل للحاسوب:",
    },
    PhraseEntry {
        en: "Full grid",
        ar: "شبكة كاملة",
    },
    PhraseEntry {
        en: "Full moon",
        ar: "بدر",
    },
    PhraseEntry {
        en: "Full range",
        ar: "نطاق كامل",
    },
    PhraseEntry {
        en: "Function",
        ar: "الوظيفة",
    },
    PhraseEntry {
        en: "GIF File",
        ar: "ملف GIF",
    },
    PhraseEntry {
        en: "GIF Image",
        ar: "صورة GIF",
    },
    PhraseEntry {
        en: "GPU",
        ar: "GPU",
    },
    PhraseEntry {
        en: "GPU & P-State",
        ar: "GPU وحالة الطاقة (P-State)",
    },
    PhraseEntry {
        en: "GPU (CUDA)",
        ar: "GPU (CUDA)",
    },
    PhraseEntry {
        en: "GPU Temperature",
        ar: "درجة حرارة GPU",
    },
    PhraseEntry {
        en: "GPU Tuning",
        ar: "ضبط GPU",
    },
    PhraseEntry {
        en: "GPU clocks applied.",
        ar: "تم تطبيق ترددات GPU.",
    },
    PhraseEntry {
        en: "GPU engine",
        ar: "محرك GPU",
    },
    PhraseEntry {
        en: "GPU power cap",
        ar: "سقف طاقة GPU",
    },
    PhraseEntry {
        en: "GPU power plan applied.",
        ar: "تم تطبيق خطة طاقة GPU.",
    },
    PhraseEntry {
        en: "GPU time",
        ar: "زمن GPU",
    },
    PhraseEntry {
        en: "GT Clock",
        ar: "تردد GT",
    },
    PhraseEntry {
        en: "Gain",
        ar: "الكسب",
    },
    PhraseEntry {
        en: "Gallons (UK)",
        ar: "غالونات (بريطانية)",
    },
    PhraseEntry {
        en: "Gallons (US)",
        ar: "غالونات (أمريكية)",
    },
    PhraseEntry {
        en: "Game Library",
        ar: "مكتبة الألعاب",
    },
    PhraseEntry {
        en: "Game Mode",
        ar: "وضع الألعاب",
    },
    PhraseEntry {
        en: "Game Mode, latency, overlay, presets, controllers",
        ar: "وضع الألعاب، الكمون، الطبقة العلوية، الإعدادات المسبقة، وحدات التحكم",
    },
    PhraseEntry {
        en: "Game Overlay",
        ar: "الطبقة العلوية للألعاب",
    },
    PhraseEntry {
        en: "Games",
        ar: "الألعاب",
    },
    PhraseEntry {
        en: "Gaming",
        ar: "الألعاب",
    },
    PhraseEntry {
        en: "Gaming PC",
        ar: "حاسوب الألعاب",
    },
    PhraseEntry {
        en: "Gap between tiled windows",
        ar: "الفجوة بين النوافذ المتجانبة",
    },
    PhraseEntry {
        en: "General",
        ar: "عام",
    },
    PhraseEntry {
        en: "Georgia - Lari",
        ar: "جورجيا - لاري",
    },
    PhraseEntry {
        en: "German",
        ar: "الألمانية",
    },
    PhraseEntry {
        en: "Germany",
        ar: "ألمانيا",
    },
    PhraseEntry {
        en: "Get more fonts (App Installer)",
        ar: "الحصول على مزيد من الخطوط (مثبّت التطبيقات)",
    },
    PhraseEntry {
        en: "Get notifications from these senders",
        ar: "تلقي الإشعارات من هؤلاء المرسلين",
    },
    PhraseEntry {
        en: "Get started",
        ar: "ابدأ",
    },
    PhraseEntry {
        en: "Ghana - Cedi",
        ar: "غانا - سيدي",
    },
    PhraseEntry {
        en: "Gibibits",
        ar: "غيبي بت",
    },
    PhraseEntry {
        en: "Gibibytes",
        ar: "غيبي بايت",
    },
    PhraseEntry {
        en: "Gigabits",
        ar: "غيغابت",
    },
    PhraseEntry {
        en: "Gigabytes",
        ar: "غيغابايت",
    },
    PhraseEntry {
        en: "GitHub",
        ar: "GitHub",
    },
    PhraseEntry {
        en: "Give access to / Share",
        ar: "منح الوصول إلى / مشاركة",
    },
    PhraseEntry {
        en: "Give access to...",
        ar: "منح الوصول إلى...",
    },
    PhraseEntry {
        en: "Global compatibility frame cap",
        ar: "حد الإطارات الشامل للتوافق",
    },
    PhraseEntry {
        en: "Global desktop hotkeys and shell commands.",
        ar: "اختصارات سطح المكتب العامة وأوامر الصدفة.",
    },
    PhraseEntry {
        en: "Global overlay hotkeys",
        ar: "الاختصارات العامة للطبقة العلوية",
    },
    PhraseEntry {
        en: "Glow",
        ar: "توهّج",
    },
    PhraseEntry {
        en: "Go Source File",
        ar: "ملف مصدر Go",
    },
    PhraseEntry {
        en: "Go To",
        ar: "الانتقال إلى",
    },
    PhraseEntry {
        en: "Go To...",
        ar: "الانتقال إلى...",
    },
    PhraseEntry {
        en: "Go back",
        ar: "العودة",
    },
    PhraseEntry {
        en: "Go to Settings",
        ar: "الانتقال إلى الإعدادات",
    },
    PhraseEntry {
        en: "Go to details",
        ar: "الانتقال إلى التفاصيل",
    },
    PhraseEntry {
        en: "Go to service(s)",
        ar: "الانتقال إلى الخدمة (الخدمات)",
    },
    PhraseEntry {
        en: "Governor",
        ar: "منظّم التردد",
    },
    PhraseEntry {
        en: "Governor · EPP · Turbo",
        ar: "منظّم التردد · EPP · Turbo",
    },
    PhraseEntry {
        en: "Gradians",
        ar: "غراديان",
    },
    PhraseEntry {
        en: "Grams",
        ar: "غرام",
    },
    PhraseEntry {
        en: "Graph summary view",
        ar: "عرض ملخص الرسم البياني",
    },
    PhraseEntry {
        en: "Graph time span",
        ar: "المدى الزمني للرسم البياني",
    },
    PhraseEntry {
        en: "Graphics",
        ar: "الرسوميات",
    },
    PhraseEntry {
        en: "Graphics Driver Settings",
        ar: "إعدادات برنامج تشغيل الرسوميات",
    },
    PhraseEntry {
        en: "Graphics card",
        ar: "بطاقة الرسوميات",
    },
    PhraseEntry {
        en: "Graphics clock",
        ar: "تردد الرسوميات",
    },
    PhraseEntry {
        en: "Graphics driver settings",
        ar: "إعدادات برنامج تشغيل الرسوميات",
    },
    PhraseEntry {
        en: "Graphics:",
        ar: "الرسوميات:",
    },
    PhraseEntry {
        en: "Grayscale",
        ar: "تدرج الرمادي",
    },
    PhraseEntry {
        en: "Grayscale (Monochrome)",
        ar: "تدرج الرمادي (أحادي اللون)",
    },
    PhraseEntry {
        en: "Green",
        ar: "أخضر",
    },
    PhraseEntry {
        en: "Grid",
        ar: "شبكة",
    },
    PhraseEntry {
        en: "Group",
        ar: "مجموعة",
    },
    PhraseEntry {
        en: "Group by type",
        ar: "تجميع حسب النوع",
    },
    PhraseEntry {
        en: "Group:",
        ar: "المجموعة:",
    },
    PhraseEntry {
        en: "H.264",
        ar: "H.264",
    },
    PhraseEntry {
        en: "HEVC (H.265)",
        ar: "HEVC (H.265)",
    },
    PhraseEntry {
        en: "HID Keyboard",
        ar: "لوحة مفاتيح HID",
    },
    PhraseEntry {
        en: "HID Mouse/Dongle",
        ar: "فأرة/دونغل HID",
    },
    PhraseEntry {
        en: "HID access",
        ar: "وصول HID",
    },
    PhraseEntry {
        en: "HTML Document",
        ar: "مستند HTML",
    },
    PhraseEntry {
        en: "Handles",
        ar: "المقابض",
    },
    PhraseEntry {
        en: "Handles:",
        ar: "المقابض:",
    },
    PhraseEntry {
        en: "Handwriting",
        ar: "الكتابة اليدوية",
    },
    PhraseEntry {
        en: "Hard crisp pixels vs anti-aliasing.",
        ar: "بكسلات حادة واضحة مقابل تنعيم الحواف.",
    },
    PhraseEntry {
        en: "Hard pixels",
        ar: "بكسلات حادة",
    },
    PhraseEntry {
        en: "Hardware",
        ar: "الأجهزة",
    },
    PhraseEntry {
        en: "Hardware & Kernel Esport Spotter",
        ar: "فاحص العتاد والنواة للرياضات الإلكترونية",
    },
    PhraseEntry {
        en: "Hardware Accelerated GPU",
        ar: "معالج رسوميات مسرّع بالعتاد",
    },
    PhraseEntry {
        en: "Hardware Checkup & Stability",
        ar: "فحص الأجهزة والاستقرار",
    },
    PhraseEntry {
        en: "Hardware Range",
        ar: "نطاق العتاد",
    },
    PhraseEntry {
        en: "Hardware Setup",
        ar: "إعداد الأجهزة",
    },
    PhraseEntry {
        en: "Hardware Stress & Stability Lab (CPU, RAM & GPU Burn)",
        ar: "مختبر إجهاد واستقرار الأجهزة (CPU وRAM وGPU)",
    },
    PhraseEntry {
        en: "Hardware extras",
        ar: "ملحقات الأجهزة",
    },
    PhraseEntry {
        en: "Header:",
        ar: "الترويسة:",
    },
    PhraseEntry {
        en: "Hectares",
        ar: "هكتار",
    },
    PhraseEntry {
        en: "Hectograms",
        ar: "هكتوغرام",
    },
    PhraseEntry {
        en: "Help",
        ar: "مساعدة",
    },
    PhraseEntry {
        en: "Help Select",
        ar: "تحديد للمساعدة",
    },
    PhraseEntry {
        en: "Hibernate",
        ar: "إسبات",
    },
    PhraseEntry {
        en: "Hidden",
        ar: "مخفي",
    },
    PhraseEntry {
        en: "Hidden built-in desktop icon?",
        ar: "أيقونة سطح مكتب مدمجة مخفية؟",
    },
    PhraseEntry {
        en: "Hidden items",
        ar: "العناصر المخفية",
    },
    PhraseEntry {
        en: "Hide",
        ar: "إخفاء",
    },
    PhraseEntry {
        en: "Hide Folders",
        ar: "إخفاء المجلدات",
    },
    PhraseEntry {
        en: "Hide Task Manager",
        ar: "إخفاء مدير المهام",
    },
    PhraseEntry {
        en: "Hide built-in desktop icon?",
        ar: "إخفاء أيقونة سطح المكتب المدمجة؟",
    },
    PhraseEntry {
        en: "Hide empty drives",
        ar: "إخفاء محركات الأقراص الفارغة",
    },
    PhraseEntry {
        en: "Hide graphs",
        ar: "إخفاء الرسوم البيانية",
    },
    PhraseEntry {
        en: "Hide launcher files matching system icons",
        ar: "إخفاء ملفات المشغّلات المطابقة لأيقونات النظام",
    },
    PhraseEntry {
        en: "Hide sidebar graphs",
        ar: "إخفاء رسوم الشريط الجانبي",
    },
    PhraseEntry {
        en: "Hide when minimized",
        ar: "إخفاء عند التصغير",
    },
    PhraseEntry {
        en: "High",
        ar: "مرتفع",
    },
    PhraseEntry {
        en: "High (0.5 s)",
        ar: "مرتفع (0.5 ث)",
    },
    PhraseEntry {
        en: "High (0.5s)",
        ar: "مرتفع (0.5ث)",
    },
    PhraseEntry {
        en: "High (2x / 0.5s)",
        ar: "مرتفع (2x / 0.5ث)",
    },
    PhraseEntry {
        en: "High (60 Mbit/s)",
        ar: "مرتفع (60 ميجابت/ث)",
    },
    PhraseEntry {
        en: "High Contrast Mode",
        ar: "وضع التباين العالي",
    },
    PhraseEntry {
        en: "High Perf",
        ar: "أداء عالٍ",
    },
    PhraseEntry {
        en: "High Perf (~65% floor)",
        ar: "أداء عالٍ (حد أدنى ~65%)",
    },
    PhraseEntry {
        en: "High Performance (profile_standard)",
        ar: "أداء عالٍ (profile_standard)",
    },
    PhraseEntry {
        en: "High-Sep Graphite",
        ar: "جرافيت عالي الفصل",
    },
    PhraseEntry {
        en: "Highest volume",
        ar: "أعلى مستوى صوت",
    },
    PhraseEntry {
        en: "History",
        ar: "السجل",
    },
    PhraseEntry {
        en: "History (Ctrl+H)",
        ar: "السجل (Ctrl+H)",
    },
    PhraseEntry {
        en: "Hold Shift while dragging any window to drop into custom numbered zones; add Ctrl to span multiple zones.",
        ar: "اضغط مع الاستمرار على Shift أثناء سحب أي نافذة لإفلاتها في مناطق مرقمة مخصصة؛ أضف Ctrl للامتداد عبر عدة مناطق.",
    },
    PhraseEntry {
        en: "Home",
        ar: "الرئيسية",
    },
    PhraseEntry {
        en: "Hong Kong SAR - Dollar",
        ar: "هونغ كونغ الصينية - دولار",
    },
    PhraseEntry {
        en: "Horizontal Resize",
        ar: "تغيير الحجم أفقياً",
    },
    PhraseEntry {
        en: "Horizontal Scrolling",
        ar: "التمرير الأفقي",
    },
    PhraseEntry {
        en: "Horizontal wheel tilt is passed straight through to each application; the wheel helper only scales vertical scrolling.",
        ar: "يُمرَّر إمالة العجلة الأفقي مباشرة إلى كل تطبيق؛ يقوم مساعد العجلة بتحجيم التمرير العمودي فقط.",
    },
    PhraseEntry {
        en: "Horsepower (US)",
        ar: "حصان ميكانيكي (أمريكي)",
    },
    PhraseEntry {
        en: "Hours",
        ar: "ساعات",
    },
    PhraseEntry {
        en: "Hover Maximize for 350 ms or press Super+Z on any window (including frameless apps) to pick a layout slot.",
        ar: "مرر المؤشر فوق زر التكبير لمدة 350 مللي ثانية أو اضغط Super+Z على أي نافذة (بما في ذلك التطبيقات بلا إطار) لاختيار موضع تخطيط.",
    },
    PhraseEntry {
        en: "Hover delay for All Programs, Back and submenus",
        ar: "تأخير التمرير لكل البرامج والعودة والقوائم الفرعية",
    },
    PhraseEntry {
        en: "How do you want to open files of this type from now on?",
        ar: "كيف تريد فتح الملفات من هذا النوع من الآن فصاعداً؟",
    },
    PhraseEntry {
        en: "How do you want to open this file?",
        ar: "كيف تريد فتح هذا الملف؟",
    },
    PhraseEntry {
        en: "How fast Aurora Silk, Starfield and Polyhedra move. Same setting as Personalise.",
        ar: "سرعة حركة Aurora Silk وStarfield وPolyhedra. نفس إعداد التخصيص.",
    },
    PhraseEntry {
        en: "How fast a held key repeats. Applied at once by the session.",
        ar: "سرعة تكرار المفتاح المضغوط باستمرار. يُطبَّق فوراً في الجلسة.",
    },
    PhraseEntry {
        en: "How long a key is held before it starts repeating. Applied at once by the session.",
        ar: "مدة الضغط المستمر على المفتاح قبل بدء التكرار. يُطبَّق فوراً في الجلسة.",
    },
    PhraseEntry {
        en: "How often",
        ar: "التكرار",
    },
    PhraseEntry {
        en: "How to search",
        ar: "كيفية البحث",
    },
    PhraseEntry {
        en: "How windows look and move. Every effect here is drawn directly by the VEMAKUIA window manager, so it stays fast and adds no input lag.",
        ar: "مظهر النوافذ وحركتها. كل تأثير هنا يُرسَم مباشرة بواسطة مدير نوافذ VEMAKUIA، لذا يبقى سريعاً ولا يضيف أي تأخير في الإدخال.",
    },
    PhraseEntry {
        en: "Hub",
        ar: "موزّع",
    },
    PhraseEntry {
        en: "Hue Shift",
        ar: "إزاحة تدرج اللون",
    },
    PhraseEntry {
        en: "Hue-Shift",
        ar: "إزاحة تدرج اللون",
    },
    PhraseEntry {
        en: "Hungary - Forint",
        ar: "المجر - فورنت",
    },
    PhraseEntry {
        en: "Hybrid graphics · RTD3-safe",
        ar: "رسوميات هجينة · متوافق مع RTD3",
    },
    PhraseEntry {
        en: "IMF - Special Drawing Rights",
        ar: "صندوق النقد الدولي - حقوق السحب الخاصة",
    },
    PhraseEntry {
        en: "IPv4 address",
        ar: "عنوان IPv4",
    },
    PhraseEntry {
        en: "IPv4 address:",
        ar: "عنوان IPv4:",
    },
    PhraseEntry {
        en: "ISO-8859-1 (Latin-1)",
        ar: "ISO-8859-1 (اللاتينية-1)",
    },
    PhraseEntry {
        en: "ISO-8859-5 (Cyrillic)",
        ar: "ISO-8859-5 (السيريلية)",
    },
    PhraseEntry {
        en: "Iceland - Krona",
        ar: "آيسلندا - كرونا",
    },
    PhraseEntry {
        en: "Icon & folder style",
        ar: "نمط الأيقونات والمجلدات",
    },
    PhraseEntry {
        en: "Icon above the name",
        ar: "الأيقونة فوق الاسم",
    },
    PhraseEntry {
        en: "Icon beside the name",
        ar: "الأيقونة بجانب الاسم",
    },
    PhraseEntry {
        en: "Icon layouts",
        ar: "تخطيطات الأيقونات",
    },
    PhraseEntry {
        en: "Icon position",
        ar: "موضع الأيقونة",
    },
    PhraseEntry {
        en: "Icon size",
        ar: "حجم الأيقونة",
    },
    PhraseEntry {
        en: "Icon:",
        ar: "الأيقونة:",
    },
    PhraseEntry {
        en: "Icons & Folders",
        ar: "الأيقونات والمجلدات",
    },
    PhraseEntry {
        en: "Icons (VEMAKUIA Studio)",
        ar: "الأيقونات (VEMAKUIA Studio)",
    },
    PhraseEntry {
        en: "Icons next to the clock; each icon that is off waits behind the ^ arrow.",
        ar: "الأيقونات بجانب الساعة؛ كل أيقونة متوقفة تنتظر خلف السهم ^.",
    },
    PhraseEntry {
        en: "Identity (No filter)",
        ar: "الهوية (بدون تصفية)",
    },
    PhraseEntry {
        en: "Idle",
        ar: "خامل",
    },
    PhraseEntry {
        en: "If you've been away, lock the PC after",
        ar: "إذا كنت بعيداً، اقفل الحاسوب بعد",
    },
    PhraseEntry {
        en: "Image",
        ar: "صورة",
    },
    PhraseEntry {
        en: "Immediate",
        ar: "فوري",
    },
    PhraseEntry {
        en: "Import Theme",
        ar: "استيراد السمة",
    },
    PhraseEntry {
        en: "Import VEMAKUIA Theme",
        ar: "استيراد سمة VEMAKUIA",
    },
    PhraseEntry {
        en: "Import photos and videos",
        ar: "استيراد الصور ومقاطع الفيديو",
    },
    PhraseEntry {
        en: "In 1 hour",
        ar: "خلال ساعة واحدة",
    },
    PhraseEntry {
        en: "In 10 minutes",
        ar: "خلال 10 دقائق",
    },
    PhraseEntry {
        en: "In folder",
        ar: "في المجلد",
    },
    PhraseEntry {
        en: "In use (Compressed)",
        ar: "قيد الاستخدام (مضغوط)",
    },
    PhraseEntry {
        en: "In your calendar's web settings, find its private iCal address:",
        ar: "في إعدادات الويب الخاصة بالتقويم، ابحث عن عنوان iCal الخاص به:",
    },
    PhraseEntry {
        en: "Inches",
        ar: "بوصة",
    },
    PhraseEntry {
        en: "Index hidden files and folders",
        ar: "فهرسة الملفات والمجلدات المخفية",
    },
    PhraseEntry {
        en: "Index locations, permissions",
        ar: "مواقع الفهرسة والأذونات",
    },
    PhraseEntry {
        en: "Indexer performance",
        ar: "أداء المفهرِس",
    },
    PhraseEntry {
        en: "Indexing Options",
        ar: "خيارات الفهرسة",
    },
    PhraseEntry {
        en: "India - Rupee",
        ar: "الهند - روبية",
    },
    PhraseEntry {
        en: "Indonesia - Rupiah",
        ar: "إندونيسيا - روبية",
    },
    PhraseEntry {
        en: "Info panel",
        ar: "لوحة المعلومات",
    },
    PhraseEntry {
        en: "Input",
        ar: "الإدخال",
    },
    PhraseEntry {
        en: "Input Indicator",
        ar: "مؤشر الإدخال",
    },
    PhraseEntry {
        en: "Input indicator",
        ar: "مؤشر الإدخال",
    },
    PhraseEntry {
        en: "Input layouts",
        ar: "تخطيطات الإدخال",
    },
    PhraseEntry {
        en: "Input volume",
        ar: "مستوى صوت الإدخال",
    },
    PhraseEntry {
        en: "Inspect live CPU, disk, memory, and network activity.",
        ar: "فحص نشاط المعالج والقرص والذاكرة والشبكة الفوري.",
    },
    PhraseEntry {
        en: "Install Input & Fonts Pack…",
        ar: "تثبيت حزمة الإدخال والخطوط…",
    },
    PhraseEntry {
        en: "Install Orca Screen Reader…",
        ar: "تثبيت قارئ الشاشة Orca…",
    },
    PhraseEntry {
        en: "Install now",
        ar: "تثبيت الآن",
    },
    PhraseEntry {
        en: "Installed",
        ar: "مثبّت",
    },
    PhraseEntry {
        en: "Installed Packages",
        ar: "الحزم المثبّتة",
    },
    PhraseEntry {
        en: "Installed Programs",
        ar: "البرامج المثبّتة",
    },
    PhraseEntry {
        en: "Installed RAM",
        ar: "ذاكرة RAM المثبّتة",
    },
    PhraseEntry {
        en: "Installed apps",
        ar: "التطبيقات المثبّتة",
    },
    PhraseEntry {
        en: "Installed memory (RAM):",
        ar: "الذاكرة المثبّتة (RAM):",
    },
    PhraseEntry {
        en: "Installed on:",
        ar: "تاريخ التثبيت:",
    },
    PhraseEntry {
        en: "Installed packages",
        ar: "الحزم المثبّتة",
    },
    PhraseEntry {
        en: "Installed system locales",
        ar: "لغات النظام المثبّتة",
    },
    PhraseEntry {
        en: "Instant (Off)",
        ar: "فوري (إيقاف)",
    },
    PhraseEntry {
        en: "Instant replay buffer",
        ar: "مخزن الإعادة الفورية",
    },
    PhraseEntry {
        en: "Integrated",
        ar: "مدمجة",
    },
    PhraseEntry {
        en: "Integrated / Display",
        ar: "مدمج / شاشة",
    },
    PhraseEntry {
        en: "Interface",
        ar: "الواجهة",
    },
    PhraseEntry {
        en: "Internet",
        ar: "الإنترنت",
    },
    PhraseEntry {
        en: "Internet Shortcut",
        ar: "اختصار إنترنت",
    },
    PhraseEntry {
        en: "Invalid input",
        ar: "إدخال غير صالح",
    },
    PhraseEntry {
        en: "Invalid source paths",
        ar: "مسارات المصدر غير صالحة",
    },
    PhraseEntry {
        en: "Invert selection",
        ar: "عكس التحديد",
    },
    PhraseEntry {
        en: "Iran - Rial",
        ar: "إيران - الريال",
    },
    PhraseEntry {
        en: "Iraq - Dinar",
        ar: "العراق - الدينار",
    },
    PhraseEntry {
        en: "Israel - New Shekel",
        ar: "إسرائيل - الشيكل الجديد",
    },
    PhraseEntry {
        en: "Italian",
        ar: "الإيطالية",
    },
    PhraseEntry {
        en: "Italic",
        ar: "مائل",
    },
    PhraseEntry {
        en: "Item in Use",
        ar: "العنصر قيد الاستخدام",
    },
    PhraseEntry {
        en: "Item type",
        ar: "نوع العنصر",
    },
    PhraseEntry {
        en: "Item type:",
        ar: "نوع العنصر:",
    },
    PhraseEntry {
        en: "Items:",
        ar: "العناصر:",
    },
    PhraseEntry {
        en: "JPEG Image",
        ar: "صورة JPEG",
    },
    PhraseEntry {
        en: "JPEG save quality",
        ar: "جودة حفظ JPEG",
    },
    PhraseEntry {
        en: "JPG File",
        ar: "ملف JPG",
    },
    PhraseEntry {
        en: "JSON File",
        ar: "ملف JSON",
    },
    PhraseEntry {
        en: "JSON is already formatted",
        ar: "ملف JSON منسق بالفعل",
    },
    PhraseEntry {
        en: "Jan",
        ar: "يناير",
    },
    PhraseEntry {
        en: "January",
        ar: "يناير",
    },
    PhraseEntry {
        en: "Japan",
        ar: "اليابان",
    },
    PhraseEntry {
        en: "Japan - Yen",
        ar: "اليابان - الين",
    },
    PhraseEntry {
        en: "Japanese",
        ar: "اليابانية",
    },
    PhraseEntry {
        en: "Japanese input (Fcitx5 Mozc) & Noto CJK fonts",
        ar: "الإدخال الياباني (Fcitx5 Mozc) وخطوط Noto CJK",
    },
    PhraseEntry {
        en: "Java Source File",
        ar: "ملف مصدر Java",
    },
    PhraseEntry {
        en: "JavaScript File",
        ar: "ملف JavaScript",
    },
    PhraseEntry {
        en: "Join the community chat and support",
        ar: "انضم إلى دردشة المجتمع والدعم",
    },
    PhraseEntry {
        en: "Jordan - Dinar",
        ar: "الأردن - الدينار",
    },
    PhraseEntry {
        en: "Joules",
        ar: "جول",
    },
    PhraseEntry {
        en: "Jul",
        ar: "يوليو",
    },
    PhraseEntry {
        en: "July",
        ar: "يوليو",
    },
    PhraseEntry {
        en: "Jun",
        ar: "يونيو",
    },
    PhraseEntry {
        en: "June",
        ar: "يونيو",
    },
    PhraseEntry {
        en: "KB/s / MB/s (automatic)",
        ar: "KB/s / MB/s (تلقائي)",
    },
    PhraseEntry {
        en: "KOI8-R (Cyrillic)",
        ar: "KOI8-R (السيريلية)",
    },
    PhraseEntry {
        en: "KOI8-U (Ukrainian)",
        ar: "KOI8-U (الأوكرانية)",
    },
    PhraseEntry {
        en: "Kazakhstan - Tenge",
        ar: "كازاخستان - التينغي",
    },
    PhraseEntry {
        en: "Kbps / Mbps (automatic)",
        ar: "Kbps / Mbps (تلقائي)",
    },
    PhraseEntry {
        en: "Keep BT Stereo (A2DP)",
        ar: "الاحتفاظ بصوت BT ستيريو (A2DP)",
    },
    PhraseEntry {
        en: "Keep Unsaved Text When Closing",
        ar: "الاحتفاظ بالنص غير المحفوظ عند الإغلاق",
    },
    PhraseEntry {
        en: "Keep awake",
        ar: "إبقاء الجهاز مستيقظاً",
    },
    PhraseEntry {
        en: "Keep both",
        ar: "الاحتفاظ بكليهما",
    },
    PhraseEntry {
        en: "Keep changes",
        ar: "الاحتفاظ بالتغييرات",
    },
    PhraseEntry {
        en: "Keep extension",
        ar: "الاحتفاظ بالامتداد",
    },
    PhraseEntry {
        en: "Keep folders on top when sorting",
        ar: "إبقاء المجلدات في الأعلى عند الفرز",
    },
    PhraseEntry {
        en: "Keep hardware clock in local time (dual-boot)",
        ar: "إبقاء ساعة الجهاز بالتوقيت المحلي (إقلاع مزدوج)",
    },
    PhraseEntry {
        en: "Keep low-priority notifications in the Notification Center",
        ar: "الاحتفاظ بالإشعارات ذات الأولوية المنخفضة في مركز الإشعارات",
    },
    PhraseEntry {
        en: "Keep on top",
        ar: "إبقاء في المقدمة",
    },
    PhraseEntry {
        en: "Keep on top (Alt+Up)",
        ar: "إبقاء في المقدمة (Alt+Up)",
    },
    PhraseEntry {
        en: "Keep running in the background",
        ar: "الاستمرار في التشغيل في الخلفية",
    },
    PhraseEntry {
        en: "Keep running in the background (instant open)",
        ar: "الاستمرار في التشغيل في الخلفية (فتح فوري)",
    },
    PhraseEntry {
        en: "Keep the history across restarts",
        ar: "الاحتفاظ بالمحفوظات عبر عمليات إعادة التشغيل",
    },
    PhraseEntry {
        en: "Keep these display settings?",
        ar: "الاحتفاظ بإعدادات العرض هذه؟",
    },
    PhraseEntry {
        en: "Keep unsaved text when closing",
        ar: "الاحتفاظ بالنص غير المحفوظ عند الإغلاق",
    },
    PhraseEntry {
        en: "Keep using this app",
        ar: "الاستمرار في استخدام هذا التطبيق",
    },
    PhraseEntry {
        en: "Kelvin",
        ar: "كلفن",
    },
    PhraseEntry {
        en: "Kenya - Shilling",
        ar: "كينيا - الشلن",
    },
    PhraseEntry {
        en: "Kernel",
        ar: "النواة",
    },
    PhraseEntry {
        en: "Kernel VM tuning",
        ar: "ضبط الذاكرة الافتراضية للنواة",
    },
    PhraseEntry {
        en: "Key Binder",
        ar: "رابط المفاتيح",
    },
    PhraseEntry {
        en: "Key knobs affecting render queue depth and input latency.",
        ar: "الإعدادات الأساسية المؤثرة في عمق طابور التصيير وزمن استجابة الإدخال.",
    },
    PhraseEntry {
        en: "Keyboard",
        ar: "لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Keyboard & Mouse",
        ar: "لوحة المفاتيح والفأرة",
    },
    PhraseEntry {
        en: "Keyboard Shortcuts",
        ar: "اختصارات لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Keyboard Shortcuts - Notepad",
        ar: "اختصارات لوحة المفاتيح - المفكرة",
    },
    PhraseEntry {
        en: "Keyboard accessibility",
        ar: "إمكانية وصول لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Keyboard layout (click to switch · right-click for settings)",
        ar: "تخطيط لوحة المفاتيح (انقر للتبديل · انقر بالزر الأيمن للإعدادات)",
    },
    PhraseEntry {
        en: "Keyboard layouts",
        ar: "تخطيطات لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Keyboard layouts & input switching",
        ar: "تخطيطات لوحة المفاتيح وتبديل الإدخال",
    },
    PhraseEntry {
        en: "Keyboard layouts (full view & diagnostics)",
        ar: "تخطيطات لوحة المفاتيح (عرض كامل وتشخيص)",
    },
    PhraseEntry {
        en: "Keyboard layouts and the switch key, kept for every sign-in by the session.",
        ar: "تخطيطات لوحة المفاتيح ومفتاح التبديل، تُحفظ لكل تسجيل دخول بواسطة الجلسة.",
    },
    PhraseEntry {
        en: "Keyboard layouts, switch shortcut & NumLock",
        ar: "تخطيطات لوحة المفاتيح، واختصار التبديل، وNumLock",
    },
    PhraseEntry {
        en: "Keyboard model",
        ar: "طراز لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Keyboard shortcuts",
        ar: "اختصارات لوحة المفاتيح",
    },
    PhraseEntry {
        en: "Kharkiv",
        ar: "خاركيف",
    },
    PhraseEntry {
        en: "Kibibits",
        ar: "كيبيبت",
    },
    PhraseEntry {
        en: "Kibibytes",
        ar: "كيبيبايت",
    },
    PhraseEntry {
        en: "Kilobits",
        ar: "كيلوبت",
    },
    PhraseEntry {
        en: "Kilobytes",
        ar: "كيلوبايت",
    },
    PhraseEntry {
        en: "Kilograms",
        ar: "كيلوغرام",
    },
    PhraseEntry {
        en: "Kilojoules",
        ar: "كيلوجول",
    },
    PhraseEntry {
        en: "Kilometers",
        ar: "كيلومتر",
    },
    PhraseEntry {
        en: "Kilometers per hour",
        ar: "كيلومتر في الساعة",
    },
    PhraseEntry {
        en: "Kilopascals",
        ar: "كيلوباسكال",
    },
    PhraseEntry {
        en: "Kilowatt-hours",
        ar: "كيلوواط ساعة",
    },
    PhraseEntry {
        en: "Kilowatts",
        ar: "كيلوواط",
    },
    PhraseEntry {
        en: "Knots",
        ar: "عقدة",
    },
    PhraseEntry {
        en: "Korea - Won",
        ar: "كوريا - الوون",
    },
    PhraseEntry {
        en: "Korean",
        ar: "الكورية",
    },
    PhraseEntry {
        en: "Korean input (Fcitx5 Hangul) & Noto CJK fonts",
        ar: "الإدخال الكوري (Fcitx5 Hangul) وخطوط Noto CJK",
    },
    PhraseEntry {
        en: "Kuwait - Dinar",
        ar: "الكويت - الدينار",
    },
    PhraseEntry {
        en: "Kyiv",
        ar: "كييف",
    },
    PhraseEntry {
        en: "Kyrgyzstan - Som",
        ar: "قيرغيزستان - السوم",
    },
    PhraseEntry {
        en: "L1 cache:",
        ar: "ذاكرة L1 المؤقتة:",
    },
    PhraseEntry {
        en: "L2 cache:",
        ar: "ذاكرة L2 المؤقتة:",
    },
    PhraseEntry {
        en: "L3 cache:",
        ar: "ذاكرة L3 المؤقتة:",
    },
    PhraseEntry {
        en: "LUKS partitions unlock and mount via udisks2.",
        ar: "يتم فتح أقسام LUKS ووصلها عبر udisks2.",
    },
    PhraseEntry {
        en: "Landscape",
        ar: "أفقي",
    },
    PhraseEntry {
        en: "Language",
        ar: "اللغة",
    },
    PhraseEntry {
        en: "Language & input",
        ar: "اللغة والإدخال",
    },
    PhraseEntry {
        en: "Laptop",
        ar: "حاسوب محمول",
    },
    PhraseEntry {
        en: "Laptop hardware controls",
        ar: "عناصر تحكم عتاد المحمول",
    },
    PhraseEntry {
        en: "Laptop · On Battery",
        ar: "المحمول · على البطارية",
    },
    PhraseEntry {
        en: "Laptop · Plugged In (AC)",
        ar: "المحمول · متصل بالكهرباء (AC)",
    },
    PhraseEntry {
        en: "Large",
        ar: "كبير",
    },
    PhraseEntry {
        en: "Large (12 pt)",
        ar: "كبير (12 pt)",
    },
    PhraseEntry {
        en: "Large icons",
        ar: "أيقونات كبيرة",
    },
    PhraseEntry {
        en: "Large icons (96)",
        ar: "أيقونات كبيرة (96)",
    },
    PhraseEntry {
        en: "Large v3",
        ar: "Large v3",
    },
    PhraseEntry {
        en: "Large v3 Turbo",
        ar: "Large v3 Turbo",
    },
    PhraseEntry {
        en: "Last",
        ar: "الأخير",
    },
    PhraseEntry {
        en: "Last quarter",
        ar: "الربع الأخير",
    },
    PhraseEntry {
        en: "Last used",
        ar: "آخر استخدام",
    },
    PhraseEntry {
        en: "Latitude",
        ar: "خط العرض",
    },
    PhraseEntry {
        en: "Latte Linen",
        ar: "كتان لاتيه",
    },
    PhraseEntry {
        en: "Layout",
        ar: "التخطيط",
    },
    PhraseEntry {
        en: "Layout & Style",
        ar: "التخطيط والنمط",
    },
    PhraseEntry {
        en: "Layout name:",
        ar: "اسم التخطيط:",
    },
    PhraseEntry {
        en: "Leaderboard",
        ar: "لوحة الصدارة",
    },
    PhraseEntry {
        en: "Lebanon - Pound",
        ar: "لبنان - الليرة",
    },
    PhraseEntry {
        en: "Left",
        ar: "يسار",
    },
    PhraseEntry {
        en: "Left (title centred)",
        ar: "يسار (العنوان في الوسط)",
    },
    PhraseEntry {
        en: "Left pane colour",
        ar: "لون الجزء الأيسر",
    },
    PhraseEntry {
        en: "Left:",
        ar: "اليسار:",
    },
    PhraseEntry {
        en: "Length",
        ar: "الطول",
    },
    PhraseEntry {
        en: "Libya - Dinar",
        ar: "ليبيا - الدينار",
    },
    PhraseEntry {
        en: "Licence",
        ar: "الترخيص",
    },
    PhraseEntry {
        en: "Lid",
        ar: "الغطاء",
    },
    PhraseEntry {
        en: "Light",
        ar: "فاتح",
    },
    PhraseEntry {
        en: "Limited (16–235)",
        ar: "محدود (16–235)",
    },
    PhraseEntry {
        en: "Limited range",
        ar: "نطاق محدود",
    },
    PhraseEntry {
        en: "Line",
        ar: "خط",
    },
    PhraseEntry {
        en: "Line number beyond total lines",
        ar: "رقم السطر يتجاوز إجمالي الأسطر",
    },
    PhraseEntry {
        en: "Line number:",
        ar: "رقم السطر:",
    },
    PhraseEntry {
        en: "Line: rounded lines. Sharp: square corners. Both are drawn in the accent colour.",
        ar: "خط: خطوط دائرية. حاد: زوايا مربعة. كلاهما يُرسم بلون التمييز.",
    },
    PhraseEntry {
        en: "Link Select",
        ar: "تحديد الرابط",
    },
    PhraseEntry {
        en: "Link mobile devices for notifications, media control, file sharing, and clipboard sync.",
        ar: "اربط الأجهزة المحمولة للإشعارات والتحكم بالوسائط ومشاركة الملفات ومزامنة الحافظة.",
    },
    PhraseEntry {
        en: "Link speed:",
        ar: "سرعة الرابط:",
    },
    PhraseEntry {
        en: "Link target updated.",
        ar: "تم تحديث هدف الرابط.",
    },
    PhraseEntry {
        en: "Link target:",
        ar: "هدف الرابط:",
    },
    PhraseEntry {
        en: "List",
        ar: "قائمة",
    },
    PhraseEntry {
        en: "Liters",
        ar: "لترات",
    },
    PhraseEntry {
        en: "Live CPU clocks, downclock presets, clock floor / cap, governor, EPP and Turbo Boost.",
        ar: "ترددات المعالج المباشرة، وإعدادات خفض التردد، والحد الأدنى / الأقصى للتردد، والمنظّم، وEPP، وTurbo Boost.",
    },
    PhraseEntry {
        en: "Live Fixed Clock",
        ar: "تردد ثابت مباشر",
    },
    PhraseEntry {
        en: "Live Game Mode status",
        ar: "حالة وضع الألعاب المباشرة",
    },
    PhraseEntry {
        en: "Live MHz",
        ar: "MHz مباشر",
    },
    PhraseEntry {
        en: "Live PipeWire / PulseAudio device selection, volume, and mute controls (via pactl).",
        ar: "تحديد أجهزة PipeWire / PulseAudio والتحكم في مستوى الصوت وكتمه مباشرة (عبر pactl).",
    },
    PhraseEntry {
        en: "Live Preset Wheel status",
        ar: "حالة عجلة الإعدادات المسبقة المباشرة",
    },
    PhraseEntry {
        en: "Live RAM, compressed swap (ZRAM), and kernel VM tuning.",
        ar: "ذاكرة RAM المباشرة، والتبديل المضغوط (ZRAM)، وضبط الذاكرة الافتراضية للنواة.",
    },
    PhraseEntry {
        en: "Live Scene",
        ar: "مشهد حي",
    },
    PhraseEntry {
        en: "Live Visual Preview",
        ar: "معاينة مرئية مباشرة",
    },
    PhraseEntry {
        en: "Live Wallpapers",
        ar: "خلفيات حية",
    },
    PhraseEntry {
        en: "Live XDG MIME defaults (gio mime / xdg-mime default). Paint is Open-with only.",
        ar: "افتراضيات XDG MIME المباشرة (gio mime / xdg-mime default). الرسام لخيار «فتح بواسطة» فقط.",
    },
    PhraseEntry {
        en: "Live adapter status from NetworkManager / ip & sysfs.",
        ar: "حالة المحوّل المباشرة من NetworkManager / ip وsysfs.",
    },
    PhraseEntry {
        en: "Live charge, wear health, power profile, and charge limit.",
        ar: "الشحن المباشر، وحالة التآكل، وملف تعريف الطاقة، وحد الشحن.",
    },
    PhraseEntry {
        en: "Live date preview",
        ar: "معاينة التاريخ المباشرة",
    },
    PhraseEntry {
        en: "Live desktop preview",
        ar: "معاينة سطح المكتب المباشرة",
    },
    PhraseEntry {
        en: "Live pictures while the panel is open",
        ar: "صور مباشرة أثناء فتح اللوحة",
    },
    PhraseEntry {
        en: "Live polling rate and jitter, 1:1 flatness check, and USB / acceleration checklist.",
        ar: "معدل الاستطلاع والتذبذب المباشر، وفحص الاستواء 1:1، وقائمة فحص USB / التسارع.",
    },
    PhraseEntry {
        en: "Live refreshes per second, per window",
        ar: "التحديثات المباشرة في الثانية، لكل نافذة",
    },
    PhraseEntry {
        en: "Live scene controls apply when a scene is active.",
        ar: "تُطبَّق عناصر التحكم في المشهد الحي عندما يكون هناك مشهد نشط.",
    },
    PhraseEntry {
        en: "Live scene speed, frame rate cap, and automatic pausing",
        ar: "سرعة المشهد الحي، وحد معدل الإطارات، والإيقاف المؤقت التلقائي",
    },
    PhraseEntry {
        en: "Live status",
        ar: "الحالة المباشرة",
    },
    PhraseEntry {
        en: "Live telemetry, clocks and power for every graphics card found.",
        ar: "قياسات مباشرة وترددات وطاقة لكل بطاقة رسوميات تم العثور عليها.",
    },
    PhraseEntry {
        en: "Live theme preview",
        ar: "معاينة السمة المباشرة",
    },
    PhraseEntry {
        en: "Live time preview",
        ar: "معاينة الوقت المباشرة",
    },
    PhraseEntry {
        en: "Live wallpaper",
        ar: "خلفية حية",
    },
    PhraseEntry {
        en: "Live wallpaper scene",
        ar: "مشهد خلفية حية",
    },
    PhraseEntry {
        en: "Live wallpapers & 3D Polyhedra",
        ar: "خلفيات حية ومجسمات ثلاثية الأبعاد",
    },
    PhraseEntry {
        en: "Live window thumbnails in Alt+Tab",
        ar: "مصغّرات النوافذ المباشرة في Alt+Tab",
    },
    PhraseEntry {
        en: "Loading keyboard accessibility settings…",
        ar: "جارٍ تحميل إعدادات إمكانية وصول لوحة المفاتيح…",
    },
    PhraseEntry {
        en: "Loading mouse and scroll settings…",
        ar: "جارٍ تحميل إعدادات الماوس والتمرير…",
    },
    PhraseEntry {
        en: "Loading notification senders…",
        ar: "جارٍ تحميل مُرسِلي الإشعارات…",
    },
    PhraseEntry {
        en: "Loading touchpad settings…",
        ar: "جارٍ تحميل إعدادات لوحة اللمس…",
    },
    PhraseEntry {
        en: "Loading visual effects settings…",
        ar: "جارٍ تحميل إعدادات التأثيرات المرئية…",
    },
    PhraseEntry {
        en: "Local Account",
        ar: "حساب محلي",
    },
    PhraseEntry {
        en: "Local Disk",
        ar: "قرص محلي",
    },
    PhraseEntry {
        en: "Local Users and Groups",
        ar: "المستخدمون والمجموعات المحلية",
    },
    PhraseEntry {
        en: "Local storage drives",
        ar: "محركات التخزين المحلية",
    },
    PhraseEntry {
        en: "Location",
        ar: "الموقع",
    },
    PhraseEntry {
        en: "Location:",
        ar: "الموقع:",
    },
    PhraseEntry {
        en: "Lock",
        ar: "قفل",
    },
    PhraseEntry {
        en: "Lock Default Apps",
        ar: "قفل التطبيقات الافتراضية",
    },
    PhraseEntry {
        en: "Lock Screen",
        ar: "شاشة القفل",
    },
    PhraseEntry {
        en: "Lock screen",
        ar: "شاشة القفل",
    },
    PhraseEntry {
        en: "Lock screen & wake-up",
        ar: "شاشة القفل والاستيقاظ",
    },
    PhraseEntry {
        en: "Lock screen background",
        ar: "خلفية شاشة القفل",
    },
    PhraseEntry {
        en: "Lock screen settings",
        ar: "إعدادات شاشة القفل",
    },
    PhraseEntry {
        en: "Lock the PC after",
        ar: "قفل الكمبيوتر بعد",
    },
    PhraseEntry {
        en: "Lock the PC after (idle)",
        ar: "قفل الكمبيوتر بعد (الخمول)",
    },
    PhraseEntry {
        en: "Lock the taskbar",
        ar: "تثبيت شريط المهام",
    },
    PhraseEntry {
        en: "Locked",
        ar: "مقفل",
    },
    PhraseEntry {
        en: "Locked (Clear key detected)",
        ar: "مقفل (تم اكتشاف مفتاح المسح)",
    },
    PhraseEntry {
        en: "Locked in BIOS/firmware — OS frequency scaling is bypassed cleanly.",
        ar: "مقفل في BIOS/البرنامج الثابت — تم تجاوز تحجيم التردد من النظام بسلاسة.",
    },
    PhraseEntry {
        en: "Locks your screen immediately while keeping apps running.",
        ar: "يقفل شاشتك فورًا مع إبقاء التطبيقات قيد التشغيل.",
    },
    PhraseEntry {
        en: "Log off",
        ar: "تسجيل الخروج",
    },
    PhraseEntry {
        en: "Logical\nshift",
        ar: "إزاحة\nمنطقية",
    },
    PhraseEntry {
        en: "Logical processors",
        ar: "المعالجات المنطقية",
    },
    PhraseEntry {
        en: "Logical processors:",
        ar: "المعالجات المنطقية:",
    },
    PhraseEntry {
        en: "Logical shift",
        ar: "إزاحة منطقية",
    },
    PhraseEntry {
        en: "Login screen, greeter & auto-login",
        ar: "شاشة تسجيل الدخول والترحيب والدخول التلقائي",
    },
    PhraseEntry {
        en: "London",
        ar: "لندن",
    },
    PhraseEntry {
        en: "Long tons (UK)",
        ar: "طن طويل (المملكة المتحدة)",
    },
    PhraseEntry {
        en: "Longitude",
        ar: "خط الطول",
    },
    PhraseEntry {
        en: "Look",
        ar: "المظهر",
    },
    PhraseEntry {
        en: "Looking for shared folders...",
        ar: "جارٍ البحث عن المجلدات المشتركة...",
    },
    PhraseEntry {
        en: "Lossless",
        ar: "بلا فقدان",
    },
    PhraseEntry {
        en: "Lost & Found",
        ar: "المفقودات",
    },
    PhraseEntry {
        en: "Low",
        ar: "منخفض",
    },
    PhraseEntry {
        en: "Low (20 Mbit/s)",
        ar: "منخفض (20 Mbit/s)",
    },
    PhraseEntry {
        en: "Low (2s)",
        ar: "منخفض (2 ث)",
    },
    PhraseEntry {
        en: "Low (4 s)",
        ar: "منخفض (4 ث)",
    },
    PhraseEntry {
        en: "Low power standby — apps stay open for instant resume.",
        ar: "استعداد منخفض الطاقة — تبقى التطبيقات مفتوحة للاستئناف الفوري.",
    },
    PhraseEntry {
        en: "Low-priority notification behaviour.",
        ar: "سلوك الإشعارات منخفضة الأولوية.",
    },
    PhraseEntry {
        en: "Lviv",
        ar: "لفيف",
    },
    PhraseEntry {
        en: "MAC address",
        ar: "عنوان MAC",
    },
    PhraseEntry {
        en: "MB",
        ar: "م.ب",
    },
    PhraseEntry {
        en: "MKV File",
        ar: "ملف MKV",
    },
    PhraseEntry {
        en: "MP3 File",
        ar: "ملف MP3",
    },
    PhraseEntry {
        en: "MP4 File",
        ar: "ملف MP4",
    },
    PhraseEntry {
        en: "MSI Installer Package",
        ar: "حزمة تثبيت MSI",
    },
    PhraseEntry {
        en: "Mach",
        ar: "ماخ",
    },
    PhraseEntry {
        en: "Machine ID:",
        ar: "معرّف الجهاز:",
    },
    PhraseEntry {
        en: "Macros",
        ar: "وحدات الماكرو",
    },
    PhraseEntry {
        en: "Main + 2 Stacked (50 / 25 / 25)",
        ar: "رئيسي + 2 مكدّسة (50 / 25 / 25)",
    },
    PhraseEntry {
        en: "Make executable",
        ar: "جعله قابلاً للتنفيذ",
    },
    PhraseEntry {
        en: "Make the mouse pointer bigger or pick another pointer theme (Settings > Mouse).",
        ar: "قم بتكبير مؤشر الفأرة أو اختر سمة مؤشر أخرى (الإعدادات > الفأرة).",
    },
    PhraseEntry {
        en: "Malaysia - Ringgit",
        ar: "ماليزيا - رينغيت",
    },
    PhraseEntry {
        en: "Manage",
        ar: "إدارة",
    },
    PhraseEntry {
        en: "Manage additional local accounts and group memberships.",
        ar: "إدارة الحسابات المحلية الإضافية وعضويات المجموعات.",
    },
    PhraseEntry {
        en: "Manage individual notification area icons.",
        ar: "إدارة أيقونات منطقة الإشعارات الفردية.",
    },
    PhraseEntry {
        en: "Manage local and network printers and print queues.",
        ar: "إدارة الطابعات المحلية والشبكية وقوائم انتظار الطباعة.",
    },
    PhraseEntry {
        en: "Manage user accounts (User Accounts)",
        ar: "إدارة حسابات المستخدمين (حسابات المستخدمين)",
    },
    PhraseEntry {
        en: "Manual",
        ar: "يدوي",
    },
    PhraseEntry {
        en: "Manual (NTP off)",
        ar: "يدوي (إيقاف NTP)",
    },
    PhraseEntry {
        en: "Manual (enter latitude and longitude)",
        ar: "يدوي (أدخل خط العرض وخط الطول)",
    },
    PhraseEntry {
        en: "Manual (on demand)",
        ar: "يدوي (عند الطلب)",
    },
    PhraseEntry {
        en: "Manual core map",
        ar: "خريطة الأنوية اليدوية",
    },
    PhraseEntry {
        en: "Map Network Drive",
        ar: "تعيين محرك أقراص شبكة",
    },
    PhraseEntry {
        en: "Map a drive letter to a network share or folder",
        ar: "تعيين حرف محرك أقراص لمشاركة شبكة أو مجلد",
    },
    PhraseEntry {
        en: "Map as drive...",
        ar: "تعيين كمحرك أقراص...",
    },
    PhraseEntry {
        en: "Map network drive...",
        ar: "تعيين محرك أقراص شبكة...",
    },
    PhraseEntry {
        en: "Mapped network location",
        ar: "موقع شبكة معيّن",
    },
    PhraseEntry {
        en: "Mar",
        ar: "مارس",
    },
    PhraseEntry {
        en: "March",
        ar: "مارس",
    },
    PhraseEntry {
        en: "Margins (millimeters):",
        ar: "الهوامش (ملم):",
    },
    PhraseEntry {
        en: "Markdown Document",
        ar: "مستند Markdown",
    },
    PhraseEntry {
        en: "Markdown Preview",
        ar: "معاينة Markdown",
    },
    PhraseEntry {
        en: "Markdown Preview ready — click Preview in top bar",
        ar: "معاينة Markdown جاهزة — انقر على معاينة في الشريط العلوي",
    },
    PhraseEntry {
        en: "Markdown Source File",
        ar: "ملف مصدر Markdown",
    },
    PhraseEntry {
        en: "Marker width in the editor",
        ar: "عرض قلم التمييز في المحرر",
    },
    PhraseEntry {
        en: "Master volume",
        ar: "مستوى الصوت الرئيسي",
    },
    PhraseEntry {
        en: "Match Secondary Monitor Scale",
        ar: "مطابقة مقياس الشاشة الثانوية",
    },
    PhraseEntry {
        en: "Match case",
        ar: "مطابقة حالة الأحرف",
    },
    PhraseEntry {
        en: "Math",
        ar: "الرياضيات",
    },
    PhraseEntry {
        en: "Max Perf",
        ar: "أقصى أداء",
    },
    PhraseEntry {
        en: "Max Perf (No Downclock)",
        ar: "أقصى أداء (دون خفض التردد)",
    },
    PhraseEntry {
        en: "Max Perf (Zero Downclock)",
        ar: "أقصى أداء (دون أي خفض للتردد)",
    },
    PhraseEntry {
        en: "Max Performance (1)",
        ar: "أقصى أداء (1)",
    },
    PhraseEntry {
        en: "Max Performance (high — No Downclock)",
        ar: "أقصى أداء (مرتفع — دون خفض التردد)",
    },
    PhraseEntry {
        en: "Max edge:",
        ar: "أقصى حافة:",
    },
    PhraseEntry {
        en: "Maximize",
        ar: "تكبير",
    },
    PhraseEntry {
        en: "Maximum clock cap",
        ar: "الحد الأقصى للتردد",
    },
    PhraseEntry {
        en: "Maximum core clock",
        ar: "أقصى تردد للنواة",
    },
    PhraseEntry {
        en: "May",
        ar: "مايو",
    },
    PhraseEntry {
        en: "Mbps",
        ar: "ميغابت/ث",
    },
    PhraseEntry {
        en: "Measure CPU, memory, disk, and GPU scores.",
        ar: "قياس درجات المعالج والذاكرة والقرص وبطاقة الرسوميات.",
    },
    PhraseEntry {
        en: "Measure polling rate and jitter, verify zero acceleration, and spot USB bottlenecks.",
        ar: "قياس معدل الاستطلاع والاهتزاز، والتحقق من انعدام التسارع، واكتشاف اختناقات USB.",
    },
    PhraseEntry {
        en: "Measure the live polling rate and jitter of the mouse you just moved.",
        ar: "قياس معدل الاستطلاع المباشر والاهتزاز للفأرة التي حركتها للتو.",
    },
    PhraseEntry {
        en: "Measurement units",
        ar: "وحدات القياس",
    },
    PhraseEntry {
        en: "Mebibits",
        ar: "ميبي بت",
    },
    PhraseEntry {
        en: "Mebibytes",
        ar: "ميبي بايت",
    },
    PhraseEntry {
        en: "Media",
        ar: "الوسائط",
    },
    PhraseEntry {
        en: "Medium",
        ar: "متوسط",
    },
    PhraseEntry {
        en: "Medium (10.5 pt)",
        ar: "متوسط (10.5 pt)",
    },
    PhraseEntry {
        en: "Medium icons",
        ar: "أيقونات متوسطة",
    },
    PhraseEntry {
        en: "Medium icons (48)",
        ar: "أيقونات متوسطة (48)",
    },
    PhraseEntry {
        en: "Megabits",
        ar: "ميغابت",
    },
    PhraseEntry {
        en: "Megabytes",
        ar: "ميغابايت",
    },
    PhraseEntry {
        en: "Memory",
        ar: "الذاكرة",
    },
    PhraseEntry {
        en: "Memory & ZRAM",
        ar: "الذاكرة وZRAM",
    },
    PhraseEntry {
        en: "Memory (private)",
        ar: "الذاكرة (الخاصة)",
    },
    PhraseEntry {
        en: "Memory Add (M+) / Subtract (M−)",
        ar: "إضافة للذاكرة (M+) / طرح (M−)",
    },
    PhraseEntry {
        en: "Memory Store / Recall / Clear",
        ar: "تخزين في الذاكرة / استرجاع / مسح",
    },
    PhraseEntry {
        en: "Memory clock",
        ar: "تردد الذاكرة",
    },
    PhraseEntry {
        en: "Memory composition",
        ar: "تركيب الذاكرة",
    },
    PhraseEntry {
        en: "Memory usage",
        ar: "استخدام الذاكرة",
    },
    PhraseEntry {
        en: "Memory:",
        ar: "الذاكرة:",
    },
    PhraseEntry {
        en: "Menu height",
        ar: "ارتفاع القائمة",
    },
    PhraseEntry {
        en: "Menu key",
        ar: "مفتاح القائمة",
    },
    PhraseEntry {
        en: "Menu width",
        ar: "عرض القائمة",
    },
    PhraseEntry {
        en: "Meters",
        ar: "متر",
    },
    PhraseEntry {
        en: "Meters per second",
        ar: "متر في الثانية",
    },
    PhraseEntry {
        en: "Metric tonnes",
        ar: "طن متري",
    },
    PhraseEntry {
        en: "Mexico - Peso",
        ar: "المكسيك - بيزو",
    },
    PhraseEntry {
        en: "Mic Live",
        ar: "الميكروفون نشط",
    },
    PhraseEntry {
        en: "Mic Muted",
        ar: "الميكروفون مكتوم",
    },
    PhraseEntry {
        en: "Mic muted",
        ar: "الميكروفون مكتوم",
    },
    PhraseEntry {
        en: "Microns",
        ar: "ميكرون",
    },
    PhraseEntry {
        en: "Microphone",
        ar: "الميكروفون",
    },
    PhraseEntry {
        en: "Microphone in use",
        ar: "الميكروفون قيد الاستخدام",
    },
    PhraseEntry {
        en: "Microseconds",
        ar: "ميكروثانية",
    },
    PhraseEntry {
        en: "Middle click on an app",
        ar: "النقر بالزر الأوسط على تطبيق",
    },
    PhraseEntry {
        en: "Middle-click paste",
        ar: "اللصق بالنقر الأوسط",
    },
    PhraseEntry {
        en: "Midnight Cobalt",
        ar: "كوبالت منتصف الليل",
    },
    PhraseEntry {
        en: "Midnight Neon",
        ar: "نيون منتصف الليل",
    },
    PhraseEntry {
        en: "Midnight Rain",
        ar: "مطر منتصف الليل",
    },
    PhraseEntry {
        en: "Midnight Rain: neon bokeh and slanted rain over a wet midnight street.",
        ar: "مطر منتصف الليل: أضواء نيون ضبابية ومطر مائل فوق شارع مبلل في منتصف الليل.",
    },
    PhraseEntry {
        en: "Mild 35%",
        ar: "خفيف 35%",
    },
    PhraseEntry {
        en: "Miles",
        ar: "ميل",
    },
    PhraseEntry {
        en: "Miles per hour",
        ar: "ميل في الساعة",
    },
    PhraseEntry {
        en: "Milligrams",
        ar: "ملليجرام",
    },
    PhraseEntry {
        en: "Milliliters",
        ar: "ملليلتر",
    },
    PhraseEntry {
        en: "Millimeters",
        ar: "ملليمتر",
    },
    PhraseEntry {
        en: "Millimeters of mercury",
        ar: "ملليمتر زئبق",
    },
    PhraseEntry {
        en: "Milliseconds",
        ar: "مللي ثانية",
    },
    PhraseEntry {
        en: "Minimize",
        ar: "تصغير",
    },
    PhraseEntry {
        en: "Minimize on use",
        ar: "تصغير عند الاستخدام",
    },
    PhraseEntry {
        en: "Minimum clock floor",
        ar: "الحد الأدنى للتردد",
    },
    PhraseEntry {
        en: "Minutes",
        ar: "دقائق",
    },
    PhraseEntry {
        en: "Mixed refresh rate sync & secondary DPI scaling",
        ar: "مزامنة معدلات التحديث المختلطة وتحجيم DPI الثانوي",
    },
    PhraseEntry {
        en: "Mo",
        ar: "إث",
    },
    PhraseEntry {
        en: "Mobile hotspot",
        ar: "نقطة اتصال الهواتف",
    },
    PhraseEntry {
        en: "Mode & Boot",
        ar: "الوضع والإقلاع",
    },
    PhraseEntry {
        en: "Mode:",
        ar: "الوضع:",
    },
    PhraseEntry {
        en: "Model",
        ar: "الطراز",
    },
    PhraseEntry {
        en: "Moderate",
        ar: "معتدل",
    },
    PhraseEntry {
        en: "Moderate 65%",
        ar: "معتدل 65%",
    },
    PhraseEntry {
        en: "Modern",
        ar: "حديث",
    },
    PhraseEntry {
        en: "Modern (Grid)",
        ar: "حديث (شبكة)",
    },
    PhraseEntry {
        en: "Modern (Rounded)",
        ar: "حديث (دائري الحواف)",
    },
    PhraseEntry {
        en: "Modern (Soft Fluent)",
        ar: "حديث (ناعم انسيابي)",
    },
    PhraseEntry {
        en: "Modern Color Palette",
        ar: "لوحة الألوان الحديثة",
    },
    PhraseEntry {
        en: "Modern Pills",
        ar: "كبسولات حديثة",
    },
    PhraseEntry {
        en: "Modern grid",
        ar: "شبكة حديثة",
    },
    PhraseEntry {
        en: "Modern pinned app grid with folders and an optional Recent row.",
        ar: "شبكة تطبيقات مثبتة حديثة مع مجلدات وصف اختياري للأحدث.",
    },
    PhraseEntry {
        en: "Modified",
        ar: "تاريخ التعديل",
    },
    PhraseEntry {
        en: "Modified:",
        ar: "تاريخ التعديل:",
    },
    PhraseEntry {
        en: "Moldova - Leu",
        ar: "مولدوفا - ليو",
    },
    PhraseEntry {
        en: "Mon",
        ar: "إثنين",
    },
    PhraseEntry {
        en: "Monday",
        ar: "الإثنين",
    },
    PhraseEntry {
        en: "Mongolia - Tugrik",
        ar: "منغوليا - توغروغ",
    },
    PhraseEntry {
        en: "Monitor",
        ar: "الشاشة",
    },
    PhraseEntry {
        en: "Monitor brightness",
        ar: "سطوع الشاشة",
    },
    PhraseEntry {
        en: "Monitor, resolution, refresh rate, variable refresh, and input lag settings.",
        ar: "إعدادات الشاشة والدقة ومعدل التحديث والتحديث المتغير وتأخر الإدخال.",
    },
    PhraseEntry {
        en: "More Encodings",
        ar: "المزيد من الترميزات",
    },
    PhraseEntry {
        en: "More apps",
        ar: "المزيد من التطبيقات",
    },
    PhraseEntry {
        en: "More apps ↓",
        ar: "المزيد من التطبيقات ↓",
    },
    PhraseEntry {
        en: "More color settings",
        ar: "المزيد من إعدادات الألوان",
    },
    PhraseEntry {
        en: "More details",
        ar: "المزيد من التفاصيل",
    },
    PhraseEntry {
        en: "More effects",
        ar: "المزيد من التأثيرات",
    },
    PhraseEntry {
        en: "More...",
        ar: "المزيد...",
    },
    PhraseEntry {
        en: "Morocco - Dirham",
        ar: "المغرب - درهم",
    },
    PhraseEntry {
        en: "Most frames per second the animated scenes draw. Lower = less CPU. Same setting as Personalise.",
        ar: "أقصى عدد إطارات في الثانية ترسمها المشاهد المتحركة. الأقل = استهلاك أقل للمعالج. نفس إعداد التخصيص.",
    },
    PhraseEntry {
        en: "Most items that can be pinned",
        ar: "أقصى عدد عناصر يمكن تثبيتها",
    },
    PhraseEntry {
        en: "Motion",
        ar: "الحركة",
    },
    PhraseEntry {
        en: "Motion, Fit & Power",
        ar: "الحركة والملاءمة والطاقة",
    },
    PhraseEntry {
        en: "Mount",
        ar: "تضمين",
    },
    PhraseEntry {
        en: "Mount Read-Only (safest if Fast Startup was on)",
        ar: "تضمين للقراءة فقط (الأكثر أمانًا إذا كان بدء التشغيل السريع مشغّلاً)",
    },
    PhraseEntry {
        en: "Mount Read-Write",
        ar: "تضمين للقراءة والكتابة",
    },
    PhraseEntry {
        en: "Mount at startup...",
        ar: "تضمين عند بدء التشغيل...",
    },
    PhraseEntry {
        en: "Mounted at:",
        ar: "مضمّن في:",
    },
    PhraseEntry {
        en: "Mouse",
        ar: "الفأرة",
    },
    PhraseEntry {
        en: "Mouse & Scroll Wheel",
        ar: "الفأرة وعجلة التمرير",
    },
    PhraseEntry {
        en: "Mouse & Tabs",
        ar: "الفأرة والألسنة",
    },
    PhraseEntry {
        en: "Mouse & scroll wheel controls",
        ar: "عناصر تحكم الفأرة وعجلة التمرير",
    },
    PhraseEntry {
        en: "Mouse Input",
        ar: "إدخال الفأرة",
    },
    PhraseEntry {
        en: "Mouse Keys (move pointer with keypad)",
        ar: "مفاتيح الفأرة (تحريك المؤشر بلوحة الأرقام)",
    },
    PhraseEntry {
        en: "Mouse Properties",
        ar: "خصائص الفأرة",
    },
    PhraseEntry {
        en: "Mouse and Touchpad",
        ar: "الفأرة ولوحة اللمس",
    },
    PhraseEntry {
        en: "Mouse settings",
        ar: "إعدادات الفأرة",
    },
    PhraseEntry {
        en: "Move",
        ar: "نقل",
    },
    PhraseEntry {
        en: "Move Down",
        ar: "تحريك لأسفل",
    },
    PhraseEntry {
        en: "Move Up",
        ar: "تحريك لأعلى",
    },
    PhraseEntry {
        en: "Move down",
        ar: "تحريك لأسفل",
    },
    PhraseEntry {
        en: "Move the mouse in fast circles",
        ar: "حرّك الفأرة في دوائر سريعة",
    },
    PhraseEntry {
        en: "Move to",
        ar: "نقل إلى",
    },
    PhraseEntry {
        en: "Move to Recycle Bin",
        ar: "نقل إلى سلة المحذوفات",
    },
    PhraseEntry {
        en: "Move to Recycle Bin / permanent delete",
        ar: "نقل إلى سلة المحذوفات / حذف نهائي",
    },
    PhraseEntry {
        en: "Move to Recycle Bin?",
        ar: "نقل إلى سلة المحذوفات؟",
    },
    PhraseEntry {
        en: "Move to front",
        ar: "نقل إلى المقدمة",
    },
    PhraseEntry {
        en: "Move to...",
        ar: "نقل إلى...",
    },
    PhraseEntry {
        en: "Move up",
        ar: "تحريك للأعلى",
    },
    PhraseEntry {
        en: "Moving",
        ar: "جارٍ النقل",
    },
    PhraseEntry {
        en: "Multi-colour",
        ar: "متعدد الألوان",
    },
    PhraseEntry {
        en: "Multimedia",
        ar: "الوسائط المتعددة",
    },
    PhraseEntry {
        en: "Multiple Types",
        ar: "أنواع متعددة",
    },
    PhraseEntry {
        en: "Multiple displays",
        ar: "شاشات متعددة",
    },
    PhraseEntry {
        en: "Multiple items Properties",
        ar: "خصائص عناصر متعددة",
    },
    PhraseEntry {
        en: "Multitasking",
        ar: "تعدد المهام",
    },
    PhraseEntry {
        en: "Music",
        ar: "الموسيقى",
    },
    PhraseEntry {
        en: "Music player",
        ar: "مشغّل الموسيقى",
    },
    PhraseEntry {
        en: "Mute",
        ar: "كتم الصوت",
    },
    PhraseEntry {
        en: "Mute microphone",
        ar: "كتم الميكروفون",
    },
    PhraseEntry {
        en: "Mute output",
        ar: "كتم الإخراج",
    },
    PhraseEntry {
        en: "My Custom Look",
        ar: "مظهري المخصص",
    },
    PhraseEntry {
        en: "My Custom Theme",
        ar: "نسقي المخصص",
    },
    PhraseEntry {
        en: "My PC",
        ar: "كمبيوتري",
    },
    PhraseEntry {
        en: "My layout",
        ar: "تخطيطي",
    },
    PhraseEntry {
        en: "NTP enabled (syncing)",
        ar: "NTP مفعّل (جارٍ المزامنة)",
    },
    PhraseEntry {
        en: "NVIDIA GPU",
        ar: "معالج رسوميات NVIDIA",
    },
    PhraseEntry {
        en: "Name",
        ar: "الاسم",
    },
    PhraseEntry {
        en: "Name of this layout:",
        ar: "اسم هذا التخطيط:",
    },
    PhraseEntry {
        en: "Name:",
        ar: "الاسم:",
    },
    PhraseEntry {
        en: "Nanometers",
        ar: "نانومتر",
    },
    PhraseEntry {
        en: "Narrow (compact)",
        ar: "ضيق (مضغوط)",
    },
    PhraseEntry {
        en: "Native 4K Rust animated scenes & mpv video loops with 0.00% CPU/GPU auto-pause.",
        ar: "مشاهد متحركة أصلية بدقة 4K بـ Rust وحلقات فيديو mpv مع إيقاف تلقائي بنسبة 0.00% للمعالج والرسوميات.",
    },
    PhraseEntry {
        en: "Native Rust Engine · Soft Fluent",
        ar: "محرك Rust أصيل · Soft Fluent",
    },
    PhraseEntry {
        en: "Native zero-subprocess /var/lib/dpkg/status reader.",
        ar: "قارئ أصيل لملف /var/lib/dpkg/status دون عمليات فرعية.",
    },
    PhraseEntry {
        en: "Natural scrolling",
        ar: "تمرير طبيعي",
    },
    PhraseEntry {
        en: "Nautical miles",
        ar: "أميال بحرية",
    },
    PhraseEntry {
        en: "Navigation pane",
        ar: "جزء التنقل",
    },
    PhraseEntry {
        en: "Negate (±) · √x / x² / 1/x",
        ar: "عكس الإشارة (±) · √x / x² / 1/x",
    },
    PhraseEntry {
        en: "Network",
        ar: "الشبكة",
    },
    PhraseEntry {
        en: "Network & Internet",
        ar: "الشبكة والإنترنت",
    },
    PhraseEntry {
        en: "Network Agent",
        ar: "وكيل الشبكة",
    },
    PhraseEntry {
        en: "Network Connections",
        ar: "اتصالات الشبكة",
    },
    PhraseEntry {
        en: "Network Drive",
        ar: "محرك أقراص شبكة",
    },
    PhraseEntry {
        en: "Network File and Folder Sharing",
        ar: "مشاركة الملفات والمجلدات عبر الشبكة",
    },
    PhraseEntry {
        en: "Network Settings",
        ar: "إعدادات الشبكة",
    },
    PhraseEntry {
        en: "Network adapters & addresses",
        ar: "محولات الشبكة وعناوينها",
    },
    PhraseEntry {
        en: "Network and Sharing Center",
        ar: "مركز الشبكة والمشاركة",
    },
    PhraseEntry {
        en: "Network computer (SMB)",
        ar: "كمبيوتر شبكة (SMB)",
    },
    PhraseEntry {
        en: "Network credentials",
        ar: "بيانات اعتماد الشبكة",
    },
    PhraseEntry {
        en: "Network location (disconnected)",
        ar: "موقع شبكة (غير متصل)",
    },
    PhraseEntry {
        en: "Network locations",
        ar: "مواقع الشبكة",
    },
    PhraseEntry {
        en: "Network reset",
        ar: "إعادة تعيين الشبكة",
    },
    PhraseEntry {
        en: "Network share",
        ar: "مشاركة شبكة",
    },
    PhraseEntry {
        en: "Network status",
        ar: "حالة الشبكة",
    },
    PhraseEntry {
        en: "Network units",
        ar: "وحدات الشبكة",
    },
    PhraseEntry {
        en: "Network/Serial",
        ar: "الشبكة/المنفذ التسلسلي",
    },
    PhraseEntry {
        en: "Never",
        ar: "أبداً",
    },
    PhraseEntry {
        en: "Never read files only their owner may read",
        ar: "عدم قراءة الملفات المقصورة على مالكها فقط",
    },
    PhraseEntry {
        en: "New",
        ar: "جديد",
    },
    PhraseEntry {
        en: "New Window",
        ar: "نافذة جديدة",
    },
    PhraseEntry {
        en: "New York",
        ar: "نيويورك",
    },
    PhraseEntry {
        en: "New Zealand - Dollar",
        ar: "نيوزيلندا - دولار",
    },
    PhraseEntry {
        en: "New document / new window",
        ar: "مستند جديد / نافذة جديدة",
    },
    PhraseEntry {
        en: "New folder",
        ar: "مجلد جديد",
    },
    PhraseEntry {
        en: "New folder with this app",
        ar: "مجلد جديد مع هذا التطبيق",
    },
    PhraseEntry {
        en: "New moon",
        ar: "محاق",
    },
    PhraseEntry {
        en: "New name",
        ar: "الاسم الجديد",
    },
    PhraseEntry {
        en: "New tab / close tab (Ctrl+Tab: next tab)",
        ar: "تبويب جديد / إغلاق التبويب (Ctrl+Tab: التبويب التالي)",
    },
    PhraseEntry {
        en: "New text document",
        ar: "مستند نصي جديد",
    },
    PhraseEntry {
        en: "New window",
        ar: "نافذة جديدة",
    },
    PhraseEntry {
        en: "Next",
        ar: "التالي",
    },
    PhraseEntry {
        en: "Next >",
        ar: "التالي >",
    },
    PhraseEntry {
        en: "Next boot",
        ar: "الإقلاع التالي",
    },
    PhraseEntry {
        en: "Next desktop background",
        ar: "خلفية سطح المكتب التالية",
    },
    PhraseEntry {
        en: "Next picture",
        ar: "الصورة التالية",
    },
    PhraseEntry {
        en: "Nibble",
        ar: "نصف بايت",
    },
    PhraseEntry {
        en: "Nigeria - Naira",
        ar: "نيجيريا - نيرة",
    },
    PhraseEntry {
        en: "Night",
        ar: "ليلي",
    },
    PhraseEntry {
        en: "Night light",
        ar: "الضوء الليلي",
    },
    PhraseEntry {
        en: "Night light settings",
        ar: "إعدادات الضوء الليلي",
    },
    PhraseEntry {
        en: "No",
        ar: "لا",
    },
    PhraseEntry {
        en: "No DSC",
        ar: "بدون DSC",
    },
    PhraseEntry {
        en: "No GPU detected",
        ar: "لم يتم اكتشاف بطاقة رسوميات",
    },
    PhraseEntry {
        en: "No GPUs detected",
        ar: "لم يتم اكتشاف أي بطاقات رسوميات",
    },
    PhraseEntry {
        en: "No Pen or Touch Input is available for this Display",
        ar: "لا يتوفر إدخال بالقلم أو اللمس لهذه الشاشة",
    },
    PhraseEntry {
        en: "No USB mouse or receiver found",
        ar: "لم يتم العثور على ماوس USB أو مستقبل",
    },
    PhraseEntry {
        en: "No active ZRAM swap devices",
        ar: "لا توجد أجهزة تبديل ZRAM نشطة",
    },
    PhraseEntry {
        en: "No active display output found",
        ar: "لم يتم العثور على مخرج شاشة نشط",
    },
    PhraseEntry {
        en: "No active display output.",
        ar: "لا يوجد مخرج شاشة نشط.",
    },
    PhraseEntry {
        en: "No app is playing sound",
        ar: "لا يوجد تطبيق يشغّل الصوت",
    },
    PhraseEntry {
        en: "No calendars connected yet. Paste an iCal URL above and click Add.",
        ar: "لا توجد تقويمات متصلة بعد. الصق عنوان URL لـ iCal أعلاه وانقر على إضافة.",
    },
    PhraseEntry {
        en: "No default controller available",
        ar: "لا تتوفر وحدة تحكم افتراضية",
    },
    PhraseEntry {
        en: "No effect",
        ar: "بلا تأثير",
    },
    PhraseEntry {
        en: "No events",
        ar: "لا توجد أحداث",
    },
    PhraseEntry {
        en: "No folder selected",
        ar: "لم يتم تحديد مجلد",
    },
    PhraseEntry {
        en: "No hidden icons",
        ar: "لا توجد أيقونات مخفية",
    },
    PhraseEntry {
        en: "No hidraw node for this device",
        ar: "لا توجد عقدة hidraw لهذا الجهاز",
    },
    PhraseEntry {
        en: "No hidraw uaccess",
        ar: "لا يوجد hidraw uaccess",
    },
    PhraseEntry {
        en: "No hidraw uaccess (configurators cannot connect)",
        ar: "لا يوجد hidraw uaccess (تتعذر على أدوات التكوين الاتصال)",
    },
    PhraseEntry {
        en: "No input devices found",
        ar: "لم يتم العثور على أجهزة إدخال",
    },
    PhraseEntry {
        en: "No items match your search.",
        ar: "لا توجد عناصر تطابق بحثك.",
    },
    PhraseEntry {
        en: "No items selected",
        ar: "لم يتم تحديد عناصر",
    },
    PhraseEntry {
        en: "No kept unsaved sessions to discard",
        ar: "لا توجد جلسات محفوظة غير مسجلة لتجاهلها",
    },
    PhraseEntry {
        en: "No layouts reported by the X server",
        ar: "لم يبلغ خادم X عن أي تخطيطات",
    },
    PhraseEntry {
        en: "No matches",
        ar: "لا توجد مطابقات",
    },
    PhraseEntry {
        en: "No matching language found across the 111 supported locales.",
        ar: "لم يتم العثور على لغة مطابقة عبر اللغات المحلية المدعومة البالغ عددها 111.",
    },
    PhraseEntry {
        en: "No matching notifications. Enter searches the PC.",
        ar: "لا توجد إشعارات مطابقة. مفتاح Enter يبحث في الكمبيوتر.",
    },
    PhraseEntry {
        en: "No microphone",
        ar: "لا يوجد ميكروفون",
    },
    PhraseEntry {
        en: "No network locations found.",
        ar: "لم يتم العثور على مواقع شبكة.",
    },
    PhraseEntry {
        en: "No networks found",
        ar: "لم يتم العثور على شبكات",
    },
    PhraseEntry {
        en: "No new notifications",
        ar: "لا توجد إشعارات جديدة",
    },
    PhraseEntry {
        en: "No open user file handles found (a kernel mount or another user may hold it).",
        ar: "لم يتم العثور على مقابض ملفات مستخدم مفتوحة (قد يحتفظ بها تحميل نواة أو مستخدم آخر).",
    },
    PhraseEntry {
        en: "No other local user accounts on this PC.",
        ar: "لا توجد حسابات مستخدمين محلية أخرى على هذا الكمبيوتر.",
    },
    PhraseEntry {
        en: "No output devices found",
        ar: "لم يتم العثور على أجهزة إخراج",
    },
    PhraseEntry {
        en: "No paired devices",
        ar: "لا توجد أجهزة مقترنة",
    },
    PhraseEntry {
        en: "No physical Ethernet or Wi-Fi adapters detected.",
        ar: "لم يتم اكتشاف محولات Ethernet أو Wi-Fi فعلية.",
    },
    PhraseEntry {
        en: "No pointer devices detected.",
        ar: "لم يتم اكتشاف أجهزة تأشير.",
    },
    PhraseEntry {
        en: "No pointing device selected.",
        ar: "لم يتم تحديد جهاز تأشير.",
    },
    PhraseEntry {
        en: "No pop-ups; notifications still go to the Notification Center.",
        ar: "لا توجد نوافذ منبثقة؛ تظل الإشعارات تصل إلى مركز الإشعارات.",
    },
    PhraseEntry {
        en: "No recent apt history entries.",
        ar: "لا توجد إدخالات حديثة في سجل apt.",
    },
    PhraseEntry {
        en: "No recent files yet.",
        ar: "لا توجد ملفات حديثة بعد.",
    },
    PhraseEntry {
        en: "No recent local items yet",
        ar: "لا توجد عناصر محلية حديثة بعد",
    },
    PhraseEntry {
        en: "No removable drives connected",
        ar: "لا توجد محركات أقراص قابلة للإزالة متصلة",
    },
    PhraseEntry {
        en: "No saved display mode.",
        ar: "لا يوجد وضع عرض محفوظ.",
    },
    PhraseEntry {
        en: "No shared folders found.",
        ar: "لم يتم العثور على مجلدات مشتركة.",
    },
    PhraseEntry {
        en: "No swap active",
        ar: "لا توجد مساحة تبديل نشطة",
    },
    PhraseEntry {
        en: "No system battery detected on this computer.",
        ar: "لم يتم اكتشاف بطارية نظام على هذا الكمبيوتر.",
    },
    PhraseEntry {
        en: "No touchpad device detected.",
        ar: "لم يتم اكتشاف جهاز لوحة لمس.",
    },
    PhraseEntry {
        en: "Non-paged pool",
        ar: "التجمع غير المقسم إلى صفحات",
    },
    PhraseEntry {
        en: "None",
        ar: "بلا",
    },
    PhraseEntry {
        en: "None (one layout)",
        ar: "بلا (تخطيط واحد)",
    },
    PhraseEntry {
        en: "None (remove drive letter)",
        ar: "بلا (إزالة حرف محرك الأقراص)",
    },
    PhraseEntry {
        en: "None (taskbar only)",
        ar: "بلا (شريط المهام فقط)",
    },
    PhraseEntry {
        en: "Nordic Slate",
        ar: "أردوازي إسكندنافي",
    },
    PhraseEntry {
        en: "Normal",
        ar: "عادي",
    },
    PhraseEntry {
        en: "Normal (1 s)",
        ar: "عادي (1 ث)",
    },
    PhraseEntry {
        en: "Normal (1s)",
        ar: "عادي (1ث)",
    },
    PhraseEntry {
        en: "Normal (1x / 1s)",
        ar: "عادي (1x / 1ث)",
    },
    PhraseEntry {
        en: "Normal (1×)",
        ar: "عادي (1×)",
    },
    PhraseEntry {
        en: "Normal Select",
        ar: "تحديد عادي",
    },
    PhraseEntry {
        en: "North Macedonia - Denar",
        ar: "مقدونيا الشمالية - دينار",
    },
    PhraseEntry {
        en: "Northern Lights",
        ar: "الشفق القطبي",
    },
    PhraseEntry {
        en: "Norway - Krone",
        ar: "النرويج - كرونة",
    },
    PhraseEntry {
        en: "Not applied at boot",
        ar: "غير مطبق عند الإقلاع",
    },
    PhraseEntry {
        en: "Not available",
        ar: "غير متوفر",
    },
    PhraseEntry {
        en: "Not charging",
        ar: "لا يشحن",
    },
    PhraseEntry {
        en: "Not connected",
        ar: "غير متصل",
    },
    PhraseEntry {
        en: "Not everything could be read: see the lines below.",
        ar: "تعذرت قراءة كل شيء: راجع الأسطر أدناه.",
    },
    PhraseEntry {
        en: "Not exposed by this card",
        ar: "غير مكشوف بواسطة هذه البطاقة",
    },
    PhraseEntry {
        en: "Not installed (manual)",
        ar: "غير مثبت (يدوي)",
    },
    PhraseEntry {
        en: "Not mounted",
        ar: "غير محمّل",
    },
    PhraseEntry {
        en: "Not persisted at boot",
        ar: "غير محفوظ عند الإقلاع",
    },
    PhraseEntry {
        en: "Not reported",
        ar: "غير مبلغ عنه",
    },
    PhraseEntry {
        en: "Not running",
        ar: "لا يعمل",
    },
    PhraseEntry {
        en: "Not scanned",
        ar: "لم يُفحص",
    },
    PhraseEntry {
        en: "Not yet assessed",
        ar: "لم يُقيّم بعد",
    },
    PhraseEntry {
        en: "Not yet rated",
        ar: "لم يُصنّف بعد",
    },
    PhraseEntry {
        en: "Notepad",
        ar: "المفكرة",
    },
    PhraseEntry {
        en: "Notepad Help",
        ar: "تعليمات المفكرة",
    },
    PhraseEntry {
        en: "Nothing",
        ar: "لا شيء",
    },
    PhraseEntry {
        en: "Nothing here adds input lag: compositor off, variable refresh off, the monitor's highest refresh rate.",
        ar: "لا شيء هنا يضيف تأخر إدخال: المؤثرات البصرية متوقفة، التحديث المتغير متوقف، أعلى معدل تحديث للشاشة.",
    },
    PhraseEntry {
        en: "Nothing to redo",
        ar: "لا شيء للإعادة",
    },
    PhraseEntry {
        en: "Nothing to undo",
        ar: "لا شيء للتراجع عنه",
    },
    PhraseEntry {
        en: "Notification & Action Center settings",
        ar: "إعدادات مركز الإشعارات والإجراءات",
    },
    PhraseEntry {
        en: "Notification Area Icons",
        ar: "أيقونات منطقة الإشعارات",
    },
    PhraseEntry {
        en: "Notification Center",
        ar: "مركز الإشعارات",
    },
    PhraseEntry {
        en: "Notification area",
        ar: "منطقة الإشعارات",
    },
    PhraseEntry {
        en: "Notification senders",
        ar: "مرسلو الإشعارات",
    },
    PhraseEntry {
        en: "Notification settings",
        ar: "إعدادات الإشعارات",
    },
    PhraseEntry {
        en: "Notification settings…",
        ar: "إعدادات الإشعارات…",
    },
    PhraseEntry {
        en: "Notifications",
        ar: "الإشعارات",
    },
    PhraseEntry {
        en: "Notifications & actions",
        ar: "الإشعارات والإجراءات",
    },
    PhraseEntry {
        en: "Nov",
        ar: "نوفمبر",
    },
    PhraseEntry {
        en: "November",
        ar: "نوفمبر",
    },
    PhraseEntry {
        en: "NumLock at sign-in",
        ar: "تفعيل NumLock عند تسجيل الدخول",
    },
    PhraseEntry {
        en: "Number format",
        ar: "تنسيق الأرقام",
    },
    PhraseEntry {
        en: "Numbers preview",
        ar: "معاينة الأرقام",
    },
    PhraseEntry {
        en: "OK",
        ar: "موافق",
    },
    PhraseEntry {
        en: "OLED Obsidian",
        ar: "OLED Obsidian",
    },
    PhraseEntry {
        en: "Oct",
        ar: "أكتوبر",
    },
    PhraseEntry {
        en: "October",
        ar: "أكتوبر",
    },
    PhraseEntry {
        en: "Odesa",
        ar: "أوديسا",
    },
    PhraseEntry {
        en: "Off",
        ar: "إيقاف",
    },
    PhraseEntry {
        en: "Off (manual control)",
        ar: "إيقاف (تحكم يدوي)",
    },
    PhraseEntry {
        en: "Off (muted)",
        ar: "إيقاف (مكتوم)",
    },
    PhraseEntry {
        en: "Off (no core split)",
        ar: "إيقاف (بلا تقسيم للنوى)",
    },
    PhraseEntry {
        en: "Off (only the switch)",
        ar: "إيقاف (المفتاح فقط)",
    },
    PhraseEntry {
        en: "Off on this PC until you turn it on. Backed by vemakuia-install --updates auto.",
        ar: "متوقف على هذا الجهاز حتى تقوم بتشغيله. مدعوم بـ vemakuia-install --updates auto.",
    },
    PhraseEntry {
        en: "Off — Max Performance",
        ar: "إيقاف — أقصى أداء",
    },
    PhraseEntry {
        en: "Off — Max Performance (mitigations=off)",
        ar: "إيقاف — أقصى أداء (mitigations=off)",
    },
    PhraseEntry {
        en: "Off — Uncapped FPS (fps_limit=0)",
        ar: "إيقاف — معدل إطارات غير محدود (fps_limit=0)",
    },
    PhraseEntry {
        en: "Off: hard pixels, every letter in whole screen pixels (this desktop's look). On: grey-scale smoothing.",
        ar: "إيقاف: بكسلات حادة، كل حرف ببكسلات شاشة كاملة (مظهر سطح المكتب هذا). تشغيل: تنعيم بتدرج الرمادي.",
    },
    PhraseEntry {
        en: "Off: one after another.",
        ar: "إيقاف: واحداً تلو الآخر.",
    },
    PhraseEntry {
        en: "Off: recent items are dropped when the clipboard history starts and quits. Pinned items stay.",
        ar: "إيقاف: تُحذف العناصر الأخيرة عند بدء سجل الحافظة وإغلاقه. وتبقى العناصر المثبتة.",
    },
    PhraseEntry {
        en: "Office",
        ar: "المكتب",
    },
    PhraseEntry {
        en: "Office PC",
        ar: "حاسوب المكتب",
    },
    PhraseEntry {
        en: "Official default · crisp steel",
        ar: "الافتراضي الرسمي · فولاذ حاد",
    },
    PhraseEntry {
        en: "Oman - Rial",
        ar: "عُمان - ريال",
    },
    PhraseEntry {
        en: "On",
        ar: "تشغيل",
    },
    PhraseEntry {
        en: "On battery (boot step skipped)",
        ar: "على البطارية (تم تخطي خطوة الإقلاع)",
    },
    PhraseEntry {
        en: "On battery power, PC goes to sleep after",
        ar: "عند العمل بالبطارية، يدخل الحاسوب في وضع السكون بعد",
    },
    PhraseEntry {
        en: "On battery power, turn off after",
        ar: "عند العمل بالبطارية، إيقاف التشغيل بعد",
    },
    PhraseEntry {
        en: "On — Safe Default",
        ar: "تشغيل — افتراضي آمن",
    },
    PhraseEntry {
        en: "On — Safe Default (recommended)",
        ar: "تشغيل — افتراضي آمن (موصى به)",
    },
    PhraseEntry {
        en: "On: removable drives ask or open automatically. Off: sets drives.autoplay to nothing.",
        ar: "تشغيل: تسأل محركات الأقراص القابلة للإزالة أو تفتح تلقائياً. إيقاف: يضبط drives.autoplay على nothing.",
    },
    PhraseEntry {
        en: "On: the lock screen locks before the PC sleeps, so waking it up asks for your password.",
        ar: "تشغيل: تُقفل شاشة القفل قبل دخول الحاسوب في السكون، فيطلب كلمة المرور عند إيقاظه.",
    },
    PhraseEntry {
        en: "Once a week",
        ar: "مرة في الأسبوع",
    },
    PhraseEntry {
        en: "One or more items could not be processed:",
        ar: "تعذرت معالجة عنصر واحد أو أكثر:",
    },
    PhraseEntry {
        en: "One step per notch while holding Ctrl / Alt / Shift",
        ar: "خطوة واحدة لكل درجة أثناء الضغط على Ctrl / Alt / Shift",
    },
    PhraseEntry {
        en: "One-colour VEMAKUIA set",
        ar: "مجموعة VEMAKUIA أحادية اللون",
    },
    PhraseEntry {
        en: "Online Calendar / iCal Feeds",
        ar: "التقويم عبر الإنترنت / خلاصات iCal",
    },
    PhraseEntry {
        en: "Only the file owner can change Read-only.",
        ar: "مالك الملف فقط يمكنه تغيير خاصية للقراءة فقط.",
    },
    PhraseEntry {
        en: "Only the file owner can modify permissions.",
        ar: "مالك الملف فقط يمكنه تعديل الأذونات.",
    },
    PhraseEntry {
        en: "Only while there are Critical events",
        ar: "فقط أثناء وجود أحداث حرجة",
    },
    PhraseEntry {
        en: "Open",
        ar: "فتح",
    },
    PhraseEntry {
        en: "Open / save / save as",
        ar: "فتح / حفظ / حفظ باسم",
    },
    PhraseEntry {
        en: "Open Action Center",
        ar: "فتح مركز الإجراءات",
    },
    PhraseEntry {
        en: "Open App Installer",
        ar: "فتح مثبّت التطبيقات",
    },
    PhraseEntry {
        en: "Open Clock",
        ar: "فتح الساعة",
    },
    PhraseEntry {
        en: "Open Devices & Printers",
        ar: "فتح الأجهزة والطابعات",
    },
    PhraseEntry {
        en: "Open Disk Cleanup",
        ar: "فتح تنظيف القرص",
    },
    PhraseEntry {
        en: "Open Disk Management",
        ar: "فتح إدارة الأقراص",
    },
    PhraseEntry {
        en: "Open Esports Pro Tester...",
        ar: "فتح أداة اختبار الرياضات الإلكترونية الاحترافية...",
    },
    PhraseEntry {
        en: "Open Event Viewer",
        ar: "فتح عارض الأحداث",
    },
    PhraseEntry {
        en: "Open File Explorer",
        ar: "فتح مستكشف الملفات",
    },
    PhraseEntry {
        en: "Open File Explorer to",
        ar: "فتح مستكشف الملفات على",
    },
    PhraseEntry {
        en: "Open File Location",
        ar: "فتح موقع الملف",
    },
    PhraseEntry {
        en: "Open GPU Tuning (Power Limit, VRAM Floor, Clocks & PowerMizer)",
        ar: "فتح ضبط GPU (حد الطاقة، الحد الأدنى لـ VRAM، الترددات وPowerMizer)",
    },
    PhraseEntry {
        en: "Open Game Mode & Frame-Time Comparison",
        ar: "فتح وضع الألعاب ومقارنة زمن الإطارات",
    },
    PhraseEntry {
        en: "Open Network Settings",
        ar: "فتح إعدادات الشبكة",
    },
    PhraseEntry {
        en: "Open Overlay panel (Alt+Z)",
        ar: "فتح لوحة التراكب (Alt+Z)",
    },
    PhraseEntry {
        en: "Open Personalise",
        ar: "فتح التخصيص",
    },
    PhraseEntry {
        en: "Open Phone Link",
        ar: "فتح ربط الهاتف",
    },
    PhraseEntry {
        en: "Open Preset Wheel Editor",
        ar: "فتح محرر عجلة الإعدادات المسبقة",
    },
    PhraseEntry {
        en: "Open Resource Monitor",
        ar: "فتح مراقب الموارد",
    },
    PhraseEntry {
        en: "Open Services",
        ar: "فتح الخدمات",
    },
    PhraseEntry {
        en: "Open Settings",
        ar: "فتح الإعدادات",
    },
    PhraseEntry {
        en: "Open Sound settings",
        ar: "فتح إعدادات الصوت",
    },
    PhraseEntry {
        en: "Open Task Manager",
        ar: "فتح مدير المهام",
    },
    PhraseEntry {
        en: "Open Terminal",
        ar: "فتح الطرفية",
    },
    PhraseEntry {
        en: "Open Terminal here",
        ar: "فتح الطرفية هنا",
    },
    PhraseEntry {
        en: "Open User Accounts",
        ar: "فتح حسابات المستخدمين",
    },
    PhraseEntry {
        en: "Open VEMAKUIA Games launcher",
        ar: "فتح مشغّل ألعاب VEMAKUIA",
    },
    PhraseEntry {
        en: "Open VEMAKUIA Security",
        ar: "فتح أمان VEMAKUIA",
    },
    PhraseEntry {
        en: "Open VEMAKUIA Startup",
        ar: "فتح بدء تشغيل VEMAKUIA",
    },
    PhraseEntry {
        en: "Open Volume mixer",
        ar: "فتح مازج مستوى الصوت",
    },
    PhraseEntry {
        en: "Open a new window",
        ar: "فتح نافذة جديدة",
    },
    PhraseEntry {
        en: "Open clipboard history",
        ar: "فتح سجل الحافظة",
    },
    PhraseEntry {
        en: "Open each folder in its own window",
        ar: "فتح كل مجلد في نافذته الخاصة",
    },
    PhraseEntry {
        en: "Open each folder in the same window",
        ar: "فتح كل مجلد في نفس النافذة",
    },
    PhraseEntry {
        en: "Open file location",
        ar: "فتح موقع الملف",
    },
    PhraseEntry {
        en: "Open folder",
        ar: "فتح المجلد",
    },
    PhraseEntry {
        en: "Open folder to view files (File Explorer)",
        ar: "فتح المجلد لعرض الملفات (مستكشف الملفات)",
    },
    PhraseEntry {
        en: "Open in Disk Management",
        ar: "فتح في إدارة الأقراص",
    },
    PhraseEntry {
        en: "Open in Terminal",
        ar: "فتح في الطرفية",
    },
    PhraseEntry {
        en: "Open in app",
        ar: "فتح في التطبيق",
    },
    PhraseEntry {
        en: "Open in new tab",
        ar: "فتح في تبويب جديد",
    },
    PhraseEntry {
        en: "Open in new window",
        ar: "فتح في نافذة جديدة",
    },
    PhraseEntry {
        en: "Open its folder",
        ar: "فتح مجلده",
    },
    PhraseEntry {
        en: "Open log in Event Viewer",
        ar: "فتح السجل في عارض الأحداث",
    },
    PhraseEntry {
        en: "Open new tab",
        ar: "فتح تبويب جديد",
    },
    PhraseEntry {
        en: "Open new window",
        ar: "فتح نافذة جديدة",
    },
    PhraseEntry {
        en: "Open path:",
        ar: "فتح المسار:",
    },
    PhraseEntry {
        en: "Open terminal here",
        ar: "فتح الطرفية هنا",
    },
    PhraseEntry {
        en: "Open the Notification Center",
        ar: "فتح مركز الإشعارات",
    },
    PhraseEntry {
        en: "Open the copy window with More details",
        ar: "فتح نافذة النسخ مع إظهار «مزيد من التفاصيل»",
    },
    PhraseEntry {
        en: "Open user folder",
        ar: "فتح مجلد المستخدم",
    },
    PhraseEntry {
        en: "Open with",
        ar: "فتح باستخدام",
    },
    PhraseEntry {
        en: "Open with...",
        ar: "فتح باستخدام...",
    },
    PhraseEntry {
        en: "Open...",
        ar: "فتح...",
    },
    PhraseEntry {
        en: "Open:",
        ar: "فتح:",
    },
    PhraseEntry {
        en: "OpenType font file",
        ar: "ملف خط OpenType",
    },
    PhraseEntry {
        en: "Opened Disk Management for drive optimization.",
        ar: "تم فتح إدارة الأقراص لتحسين المحرك.",
    },
    PhraseEntry {
        en: "Opened Disk Management for file system check.",
        ar: "تم فتح إدارة الأقراص لفحص نظام الملفات.",
    },
    PhraseEntry {
        en: "Opened Disk Management.",
        ar: "تم فتح إدارة الأقراص.",
    },
    PhraseEntry {
        en: "Opened Folder Sharing.",
        ar: "تم فتح مشاركة المجلدات.",
    },
    PhraseEntry {
        en: "Opening the archive...",
        ar: "جارٍ فتح الأرشيف...",
    },
    PhraseEntry {
        en: "Opens Backup and Restore: choose the drive, what to back up and when.",
        ar: "يفتح النسخ الاحتياطي والاستعادة: اختر المحرك وما تريد نسخه احتياطياً ومتى.",
    },
    PhraseEntry {
        en: "Opens User Accounts' password box (vemakuia-accounts).",
        ar: "يفتح مربع كلمة مرور حسابات المستخدمين (vemakuia-accounts).",
    },
    PhraseEntry {
        en: "Opens the live per-app Volume Mixer.",
        ar: "يفتح مازج مستوى الصوت المباشر لكل تطبيق.",
    },
    PhraseEntry {
        en: "Opens with:",
        ar: "يُفتح باستخدام:",
    },
    PhraseEntry {
        en: "Opt-in: enables global X11 hotkey grabs (Alt+Z panel, instant replay, recording, FPS HUD).",
        ar: "اختياري: يمكّن التقاط اختصارات X11 العامة (لوحة Alt+Z، الإعادة الفورية، التسجيل، عرض FPS).",
    },
    PhraseEntry {
        en: "Optimize",
        ar: "تحسين",
    },
    PhraseEntry {
        en: "Optimize and defragment drive",
        ar: "تحسين وإلغاء تجزئة المحرك",
    },
    PhraseEntry {
        en: "Optimizing your drives helps keep SSD TRIM and performance healthy.",
        ar: "يساعد تحسين المحركات في الحفاظ على سلامة TRIM وأداء SSD.",
    },
    PhraseEntry {
        en: "Optional",
        ar: "اختياري",
    },
    PhraseEntry {
        en: "Optional (e.g. WORKGROUP)",
        ar: "اختياري (مثل WORKGROUP)",
    },
    PhraseEntry {
        en: "Optional APT Pack",
        ar: "حزمة APT اختيارية",
    },
    PhraseEntry {
        en: "Optional Language Input & Fonts Pack",
        ar: "حزمة إدخال اللغات والخطوط الاختيارية",
    },
    PhraseEntry {
        en: "Optional automatic cleanup. Off until you turn it on.",
        ar: "تنظيف تلقائي اختياري. متوقف حتى تقوم بتشغيله.",
    },
    PhraseEntry {
        en: "Options",
        ar: "خيارات",
    },
    PhraseEntry {
        en: "Options...",
        ar: "خيارات...",
    },
    PhraseEntry {
        en: "Options…",
        ar: "خيارات…",
    },
    PhraseEntry {
        en: "Orange",
        ar: "برتقالي",
    },
    PhraseEntry {
        en: "Orca Screen Reader",
        ar: "قارئ الشاشة Orca",
    },
    PhraseEntry {
        en: "Organize",
        ar: "تنظيم",
    },
    PhraseEntry {
        en: "Orientation:",
        ar: "الاتجاه:",
    },
    PhraseEntry {
        en: "Original",
        ar: "الأصلي",
    },
    PhraseEntry {
        en: "Original video files are never overwritten.",
        ar: "لا يُكتب فوق ملفات الفيديو الأصلية أبداً.",
    },
    PhraseEntry {
        en: "Other",
        ar: "أخرى",
    },
    PhraseEntry {
        en: "Other accounts on this PC",
        ar: "حسابات أخرى على هذا الحاسوب",
    },
    PhraseEntry {
        en: "Other display settings",
        ar: "إعدادات العرض الأخرى",
    },
    PhraseEntry {
        en: "Other options",
        ar: "خيارات أخرى",
    },
    PhraseEntry {
        en: "Other users",
        ar: "مستخدمون آخرون",
    },
    PhraseEntry {
        en: "Others",
        ar: "أخرى",
    },
    PhraseEntry {
        en: "Ounces",
        ar: "أونصة",
    },
    PhraseEntry {
        en: "Outline the window you are working in with your accent colour.",
        ar: "إحاطة النافذة التي تعمل عليها بلون التمييز.",
    },
    PhraseEntry {
        en: "Output",
        ar: "الإخراج",
    },
    PhraseEntry {
        en: "Output & Input Devices",
        ar: "أجهزة الإخراج والإدخال",
    },
    PhraseEntry {
        en: "Output:",
        ar: "الإخراج:",
    },
    PhraseEntry {
        en: "Overall utilization",
        ar: "الاستخدام الإجمالي",
    },
    PhraseEntry {
        en: "Overflow",
        ar: "الفائض",
    },
    PhraseEntry {
        en: "Overlay & Capture",
        ar: "الطبقة والالتقاط",
    },
    PhraseEntry {
        en: "Owner",
        ar: "المالك",
    },
    PhraseEntry {
        en: "Owner:",
        ar: "المالك:",
    },
    PhraseEntry {
        en: "P / E clocks:",
        ar: "ترددات P / E:",
    },
    PhraseEntry {
        en: "P99 spike",
        ar: "ذروة P99",
    },
    PhraseEntry {
        en: "PC screen only, Duplicate, Extend or Second screen only.",
        ar: "شاشة الحاسوب فقط، أو تكرار، أو توسيع، أو الشاشة الثانية فقط.",
    },
    PhraseEntry {
        en: "PCIe link:",
        ar: "رابط PCIe:",
    },
    PhraseEntry {
        en: "PDF Document",
        ar: "مستند PDF",
    },
    PhraseEntry {
        en: "PDF File:",
        ar: "ملف PDF:",
    },
    PhraseEntry {
        en: "PDF viewer",
        ar: "عارض PDF",
    },
    PhraseEntry {
        en: "PID",
        ar: "PID",
    },
    PhraseEntry {
        en: "PNG File",
        ar: "ملف PNG",
    },
    PhraseEntry {
        en: "PNG Image",
        ar: "صورة PNG",
    },
    PhraseEntry {
        en: "PNG quality",
        ar: "جودة PNG",
    },
    PhraseEntry {
        en: "POSIX locale",
        ar: "إعدادات POSIX المحلية",
    },
    PhraseEntry {
        en: "Page Setup",
        ar: "إعداد الصفحة",
    },
    PhraseEntry {
        en: "Page Setup updated",
        ar: "تم تحديث إعداد الصفحة",
    },
    PhraseEntry {
        en: "Page Setup...",
        ar: "إعداد الصفحة...",
    },
    PhraseEntry {
        en: "Paged pool",
        ar: "التجمع المُرحَّل",
    },
    PhraseEntry {
        en: "Paint",
        ar: "الرسام",
    },
    PhraseEntry {
        en: "Pair new devices, view notifications, browse files, and manage sync options.",
        ar: "إقران أجهزة جديدة وعرض الإشعارات وتصفح الملفات وإدارة خيارات المزامنة.",
    },
    PhraseEntry {
        en: "Paired",
        ar: "مقترن",
    },
    PhraseEntry {
        en: "Pakistan - Rupee",
        ar: "باكستان - روبية",
    },
    PhraseEntry {
        en: "Palette colors",
        ar: "ألوان اللوحة",
    },
    PhraseEntry {
        en: "Paper size:",
        ar: "حجم الورق:",
    },
    PhraseEntry {
        en: "Parent:",
        ar: "الأصل:",
    },
    PhraseEntry {
        en: "Paris",
        ar: "باريس",
    },
    PhraseEntry {
        en: "Pascals",
        ar: "باسكال",
    },
    PhraseEntry {
        en: "Passphrase",
        ar: "عبارة المرور",
    },
    PhraseEntry {
        en: "Password",
        ar: "كلمة المرور",
    },
    PhraseEntry {
        en: "Password protection on wakeup",
        ar: "الحماية بكلمة مرور عند الاستيقاظ",
    },
    PhraseEntry {
        en: "Password:",
        ar: "كلمة المرور:",
    },
    PhraseEntry {
        en: "Paste",
        ar: "لصق",
    },
    PhraseEntry {
        en: "Paste highlighted text when clicking the middle mouse button in apps and terminals.",
        ar: "لصق النص المحدد عند النقر بزر الفأرة الأوسط في التطبيقات والطرفيات.",
    },
    PhraseEntry {
        en: "Paste into folder",
        ar: "لصق في مجلد",
    },
    PhraseEntry {
        en: "Paste shortcut",
        ar: "لصق اختصار",
    },
    PhraseEntry {
        en: "Pastel",
        ar: "باستيل",
    },
    PhraseEntry {
        en: "Pastel Soft",
        ar: "باستيل ناعم",
    },
    PhraseEntry {
        en: "Patch Notes",
        ar: "ملاحظات التصحيح",
    },
    PhraseEntry {
        en: "Patterns for programs, timers, Game Mode and glows. Off keeps the plain logo.",
        ar: "أنماط للبرامج والمؤقتات ووضع الألعاب والتوهجات. الإيقاف يُبقي الشعار البسيط.",
    },
    PhraseEntry {
        en: "Pause",
        ar: "إيقاف مؤقت",
    },
    PhraseEntry {
        en: "Pause Covered: Off",
        ar: "الإيقاف المؤقت عند التغطية: متوقف",
    },
    PhraseEntry {
        en: "Pause Covered: On",
        ar: "الإيقاف المؤقت عند التغطية: قيد التشغيل",
    },
    PhraseEntry {
        en: "Pause indexing when the processor is busier than",
        ar: "إيقاف الفهرسة مؤقتًا عندما يتجاوز انشغال المعالج",
    },
    PhraseEntry {
        en: "Pause indexing while a full-screen window is open",
        ar: "إيقاف الفهرسة مؤقتًا أثناء فتح نافذة بملء الشاشة",
    },
    PhraseEntry {
        en: "Pause on battery",
        ar: "إيقاف مؤقت على البطارية",
    },
    PhraseEntry {
        en: "Pause when covered",
        ar: "إيقاف مؤقت عند التغطية",
    },
    PhraseEntry {
        en: "Paused",
        ar: "متوقف مؤقتًا",
    },
    PhraseEntry {
        en: "Peak",
        ar: "الذروة",
    },
    PhraseEntry {
        en: "Pebibits",
        ar: "بيبي بت",
    },
    PhraseEntry {
        en: "Pebibytes",
        ar: "بيبي بايت",
    },
    PhraseEntry {
        en: "Pen and Touch:",
        ar: "القلم واللمس:",
    },
    PhraseEntry {
        en: "Performance",
        ar: "الأداء",
    },
    PhraseEntry {
        en: "Performance & CPU Mitigations",
        ar: "الأداء وتخفيفات أمان المعالج",
    },
    PhraseEntry {
        en: "Performance & Latency",
        ar: "الأداء وزمن الاستجابة",
    },
    PhraseEntry {
        en: "Performance (CPU clocks)",
        ar: "الأداء (ترددات المعالج)",
    },
    PhraseEntry {
        en: "Performance Information and Tools",
        ar: "معلومات الأداء وأدواته",
    },
    PhraseEntry {
        en: "Performance options, user profiles, startup and recovery, and environment variables.",
        ar: "خيارات الأداء وملفات تعريف المستخدمين وبدء التشغيل والاسترداد ومتغيرات البيئة.",
    },
    PhraseEntry {
        en: "Permanently delete",
        ar: "حذف نهائي",
    },
    PhraseEntry {
        en: "Permanently delete all items in Recycle Bin?",
        ar: "هل تريد حذف جميع العناصر في سلة المحذوفات نهائيًا؟",
    },
    PhraseEntry {
        en: "Permanently delete?",
        ar: "حذف نهائي؟",
    },
    PhraseEntry {
        en: "Permissions",
        ar: "الأذونات",
    },
    PhraseEntry {
        en: "Permissions & history",
        ar: "الأذونات والسجل",
    },
    PhraseEntry {
        en: "Permissions updated.",
        ar: "تم تحديث الأذونات.",
    },
    PhraseEntry {
        en: "Permissions:",
        ar: "الأذونات:",
    },
    PhraseEntry {
        en: "Personalisation",
        ar: "إضفاء طابع شخصي",
    },
    PhraseEntry {
        en: "Personalization",
        ar: "إضفاء طابع شخصي",
    },
    PhraseEntry {
        en: "Personalize",
        ar: "تخصيص",
    },
    PhraseEntry {
        en: "Peru - Sol",
        ar: "بيرو - سول",
    },
    PhraseEntry {
        en: "Petabits",
        ar: "بيتا بت",
    },
    PhraseEntry {
        en: "Petabytes",
        ar: "بيتا بايت",
    },
    PhraseEntry {
        en: "Philippines - Peso",
        ar: "الفلبين - بيزو",
    },
    PhraseEntry {
        en: "Phone",
        ar: "الهاتف",
    },
    PhraseEntry {
        en: "Phone Link",
        ar: "ربط الهاتف",
    },
    PhraseEntry {
        en: "Phone Link, mobile notifications, paired devices",
        ar: "ربط الهاتف، إشعارات الجوال، الأجهزة المقترنة",
    },
    PhraseEntry {
        en: "Photo Viewer",
        ar: "عارض الصور",
    },
    PhraseEntry {
        en: "Photo viewer",
        ar: "عارض الصور",
    },
    PhraseEntry {
        en: "Physical RAM",
        ar: "ذاكرة RAM الفعلية",
    },
    PhraseEntry {
        en: "Pick a background color",
        ar: "اختر لون الخلفية",
    },
    PhraseEntry {
        en: "Pick a dark surface palette for Modern UI apps & shell menus, or customize individual color slots in VEMAKUIA Studio.",
        ar: "اختر لوحة ألوان داكنة لتطبيقات الواجهة الحديثة وقوائم النظام، أو خصّص مواضع الألوان الفردية في VEMAKUIA Studio.",
    },
    PhraseEntry {
        en: "Pick a picture, colour, slideshow, or live scene in one click",
        ar: "اختر صورة أو لونًا أو عرض شرائح أو مشهدًا حيًا بنقرة واحدة",
    },
    PhraseEntry {
        en: "Pick a scene to bring the desktop to life; it costs nothing while paused.",
        ar: "اختر مشهدًا لإضفاء الحيوية على سطح المكتب؛ لا يستهلك شيًا أثناء الإيقاف المؤقت.",
    },
    PhraseEntry {
        en: "Pick a target below, then click any swatch immediately beneath",
        ar: "اختر هدفًا أدناه، ثم انقر على أي عينة لون أسفله مباشرة",
    },
    PhraseEntry {
        en: "Picture",
        ar: "صورة",
    },
    PhraseEntry {
        en: "Picture and colour",
        ar: "الصورة واللون",
    },
    PhraseEntry {
        en: "Picture height",
        ar: "ارتفاع الصورة",
    },
    PhraseEntry {
        en: "Pictures",
        ar: "الصور",
    },
    PhraseEntry {
        en: "Pictures in the Alt+Tab panel keep moving while it is open. Off shows the last still picture of each window.",
        ar: "تستمر الصور في لوحة Alt+Tab بالحركة أثناء فتحها. يعرض وضع الإيقاف آخر صورة ثابتة لكل نافذة.",
    },
    PhraseEntry {
        en: "Pin GPU sync to fastest display (prevents 60 Hz lock)",
        ar: "تثبيت مزامنة المعالج الرسومي مع أسرع شاشة (يمنع القفل على 60 Hz)",
    },
    PhraseEntry {
        en: "Pin current folder",
        ar: "تثبيت المجلد الحالي",
    },
    PhraseEntry {
        en: "Pin on screen",
        ar: "تثبيت على الشاشة",
    },
    PhraseEntry {
        en: "Pin to Quick access",
        ar: "تثبيت في الوصول السريع",
    },
    PhraseEntry {
        en: "Pin to Start",
        ar: "تثبيت في قائمة ابدأ",
    },
    PhraseEntry {
        en: "Pin to Start Menu",
        ar: "تثبيت في قائمة ابدأ",
    },
    PhraseEntry {
        en: "Pin to taskbar",
        ar: "تثبيت في شريط المهام",
    },
    PhraseEntry {
        en: "Pinned",
        ar: "مثبّت",
    },
    PhraseEntry {
        en: "Pinned limit and storage budget.",
        ar: "حد العناصر المثبّتة وميزانية التخزين.",
    },
    PhraseEntry {
        en: "Pints (UK)",
        ar: "باينت (بريطاني)",
    },
    PhraseEntry {
        en: "Pints (US)",
        ar: "باينت (أمريكي)",
    },
    PhraseEntry {
        en: "Pixel grid",
        ar: "شبكة البكسل",
    },
    PhraseEntry {
        en: "Plain",
        ar: "عادي",
    },
    PhraseEntry {
        en: "Plain Text",
        ar: "نص عادي",
    },
    PhraseEntry {
        en: "Plain logo",
        ar: "شعار بسيط",
    },
    PhraseEntry {
        en: "Play media playlist",
        ar: "تشغيل قائمة الوسائط",
    },
    PhraseEntry {
        en: "Playback devices",
        ar: "أجهزة التشغيل",
    },
    PhraseEntry {
        en: "Playback, Recording, Sounds, Communications and device properties.",
        ar: "التشغيل والتسجيل والأصوات والاتصالات وخصائص الأجهزة.",
    },
    PhraseEntry {
        en: "Pointer",
        ar: "المؤشر",
    },
    PhraseEntry {
        en: "Pointer Options",
        ar: "خيارات المؤشر",
    },
    PhraseEntry {
        en: "Pointer over Start",
        ar: "المؤشر فوق «ابدأ»",
    },
    PhraseEntry {
        en: "Pointer speed and acceleration.",
        ar: "سرعة المؤشر وتسارعه.",
    },
    PhraseEntry {
        en: "Pointer speed and wheel lines are configured on the Mouse page.",
        ar: "تُضبط سرعة المؤشر وأسطر التمرير في صفحة الماوس.",
    },
    PhraseEntry {
        en: "Pointers",
        ar: "المؤشرات",
    },
    PhraseEntry {
        en: "Pointers...",
        ar: "المؤشرات...",
    },
    PhraseEntry {
        en: "Pointing device",
        ar: "جهاز التأشير",
    },
    PhraseEntry {
        en: "Poland",
        ar: "بولندا",
    },
    PhraseEntry {
        en: "Poland - Zloty",
        ar: "بولندا - زلوتي",
    },
    PhraseEntry {
        en: "Polar day",
        ar: "نهار قطبي",
    },
    PhraseEntry {
        en: "Polar night",
        ar: "ليل قطبي",
    },
    PhraseEntry {
        en: "Policy",
        ar: "السياسة",
    },
    PhraseEntry {
        en: "Polish",
        ar: "البولندية",
    },
    PhraseEntry {
        en: "Polling Rate & Jitter (125 – 8000 Hz)",
        ar: "معدل الاستطلاع والارتعاش (125 – 8000 Hz)",
    },
    PhraseEntry {
        en: "Polling and flatness tests reset.",
        ar: "تمت إعادة تعيين اختبارات الاستطلاع والتسطّح.",
    },
    PhraseEntry {
        en: "Polyhedra",
        ar: "متعددات الوجوه",
    },
    PhraseEntry {
        en: "Polyhedra: glowing wireframe solids turning in space.",
        ar: "متعددات الوجوه: مجسمات شبكية متوهجة تدور في الفضاء.",
    },
    PhraseEntry {
        en: "Portrait",
        ar: "عمودي",
    },
    PhraseEntry {
        en: "Portuguese",
        ar: "البرتغالية",
    },
    PhraseEntry {
        en: "Portuguese (Brazil)",
        ar: "البرتغالية (البرازيل)",
    },
    PhraseEntry {
        en: "Potato PC",
        ar: "حاسوب ضعيف",
    },
    PhraseEntry {
        en: "Pounds",
        ar: "رطل",
    },
    PhraseEntry {
        en: "Pounds per square inch",
        ar: "رطل لكل بوصة مربعة",
    },
    PhraseEntry {
        en: "Power",
        ar: "الطاقة",
    },
    PhraseEntry {
        en: "Power & sleep",
        ar: "الطاقة والسكون",
    },
    PhraseEntry {
        en: "Power & sleep buttons",
        ar: "أزرار الطاقة والسكون",
    },
    PhraseEntry {
        en: "Power & sleep settings",
        ar: "إعدادات الطاقة والسكون",
    },
    PhraseEntry {
        en: "Power (physics)",
        ar: "القدرة (فيزياء)",
    },
    PhraseEntry {
        en: "Power Cap",
        ar: "سقف الطاقة",
    },
    PhraseEntry {
        en: "Power Limit (Watts)",
        ar: "حد الطاقة (واط)",
    },
    PhraseEntry {
        en: "Power Options",
        ar: "خيارات الطاقة",
    },
    PhraseEntry {
        en: "Power Saver",
        ar: "موفر الطاقة",
    },
    PhraseEntry {
        en: "Power Saver (Stock)",
        ar: "موفر الطاقة (افتراضي)",
    },
    PhraseEntry {
        en: "Power Saver (low)",
        ar: "موفر الطاقة (منخفض)",
    },
    PhraseEntry {
        en: "Power Service",
        ar: "خدمة الطاقة",
    },
    PhraseEntry {
        en: "Power State",
        ar: "حالة الطاقة",
    },
    PhraseEntry {
        en: "Power Zones (Shift + Drag)",
        ar: "مناطق الترتيب (Shift + سحب)",
    },
    PhraseEntry {
        en: "Power Zones layout preset",
        ar: "إعداد تخطيط مناطق الترتيب المسبق",
    },
    PhraseEntry {
        en: "Power button",
        ar: "زر التشغيل",
    },
    PhraseEntry {
        en: "Power draw",
        ar: "استهلاك الطاقة",
    },
    PhraseEntry {
        en: "Power limit, VRAM idle floor (anti-jelly), core clock cap and PowerMizer in System → GPU Tuning.",
        ar: "حد الطاقة، وأدنى تردد خمول لـ VRAM (ضد التقطيع)، وسقف تردد النواة وPowerMizer في النظام → ضبط GPU.",
    },
    PhraseEntry {
        en: "Power limit, VRAM idle floor (anti-jelly), core clock cap, PowerMizer, AMD DPM levels and Intel GT clocks.",
        ar: "حد الطاقة، وأدنى تردد خمول لـ VRAM (ضد التقطيع)، وسقف تردد النواة، وPowerMizer، ومستويات AMD DPM، وترددات Intel GT.",
    },
    PhraseEntry {
        en: "Power limit:",
        ar: "حد الطاقة:",
    },
    PhraseEntry {
        en: "Power mode",
        ar: "وضع الطاقة",
    },
    PhraseEntry {
        en: "Power plans and what the power buttons do.",
        ar: "خطط الطاقة ووظيفة أزرار التشغيل.",
    },
    PhraseEntry {
        en: "Power saver",
        ar: "موفر الطاقة",
    },
    PhraseEntry {
        en: "Power usage",
        ar: "استخدام الطاقة",
    },
    PhraseEntry {
        en: "Power usage trend",
        ar: "اتجاه استخدام الطاقة",
    },
    PhraseEntry {
        en: "Powered down",
        ar: "تم إيقاف الطاقة",
    },
    PhraseEntry {
        en: "Pre-encrypted clear-key volume: click Unlock directly or enter recovery key:",
        ar: "وحدة تخزين مشفرة مسبقاً بمفتاح واضح: انقر «إلغاء القفل» مباشرةً أو أدخل مفتاح الاسترداد:",
    },
    PhraseEntry {
        en: "Precision Select",
        ar: "التحديد الدقيق",
    },
    PhraseEntry {
        en: "Prefer Max Performance (1)",
        ar: "تفضيل الأداء الأقصى (1)",
    },
    PhraseEntry {
        en: "Presentation",
        ar: "العرض التقديمي",
    },
    PhraseEntry {
        en: "Preserves original encoding, line endings (LF / CRLF / CR / mixed), and raw invalid bytes",
        ar: "يحافظ على الترميز الأصلي ونهايات الأسطر (LF / CRLF / CR / مختلط) والبايتات الخام غير الصالحة",
    },
    PhraseEntry {
        en: "Preset Wheel",
        ar: "عجلة الإعدادات المسبقة",
    },
    PhraseEntry {
        en: "Preset: Max Beauty",
        ar: "إعداد مسبق: أقصى جمال",
    },
    PhraseEntry {
        en: "Preset: Max FPS",
        ar: "إعداد مسبق: أقصى FPS",
    },
    PhraseEntry {
        en: "Preset: Max Smoothness",
        ar: "إعداد مسبق: أقصى سلاسة",
    },
    PhraseEntry {
        en: "Presets",
        ar: "الإعدادات المسبقة",
    },
    PhraseEntry {
        en: "Presets (VEMAKUIA Studio)",
        ar: "الإعدادات المسبقة (VEMAKUIA Studio)",
    },
    PhraseEntry {
        en: "Press key or click",
        ar: "اضغط مفتاحاً أو انقر",
    },
    PhraseEntry {
        en: "Pressure",
        ar: "الضغط",
    },
    PhraseEntry {
        en: "Preview",
        ar: "معاينة",
    },
    PhraseEntry {
        en: "Preview the lock screen",
        ar: "معاينة شاشة القفل",
    },
    PhraseEntry {
        en: "Previous",
        ar: "السابق",
    },
    PhraseEntry {
        en: "Print",
        ar: "طباعة",
    },
    PhraseEntry {
        en: "Print document",
        ar: "طباعة المستند",
    },
    PhraseEntry {
        en: "Print to PDF file",
        ar: "طباعة إلى ملف PDF",
    },
    PhraseEntry {
        en: "Print...",
        ar: "طباعة...",
    },
    PhraseEntry {
        en: "Printer",
        ar: "الطابعة",
    },
    PhraseEntry {
        en: "Printer:",
        ar: "الطابعة:",
    },
    PhraseEntry {
        en: "Printers & scanners",
        ar: "الطابعات والماسحات الضوئية",
    },
    PhraseEntry {
        en: "Printers, mouse, keyboard",
        ar: "الطابعات والفأرة ولوحة المفاتيح",
    },
    PhraseEntry {
        en: "Printing",
        ar: "الطباعة",
    },
    PhraseEntry {
        en: "Priority",
        ar: "الأولوية",
    },
    PhraseEntry {
        en: "Priority Center (25 / 50 / 25)",
        ar: "مركز الأولوية (25 / 50 / 25)",
    },
    PhraseEntry {
        en: "Priority:",
        ar: "الأولوية:",
    },
    PhraseEntry {
        en: "Privacy",
        ar: "الخصوصية",
    },
    PhraseEntry {
        en: "Privacy rules for the index",
        ar: "قواعد الخصوصية للفهرس",
    },
    PhraseEntry {
        en: "Private iCal feed",
        ar: "تغذية iCal خاصة",
    },
    PhraseEntry {
        en: "Process",
        ar: "العملية",
    },
    PhraseEntry {
        en: "Process / Thread",
        ar: "العملية / مؤشر الترابط",
    },
    PhraseEntry {
        en: "Process name:",
        ar: "اسم العملية:",
    },
    PhraseEntry {
        en: "Processes",
        ar: "العمليات",
    },
    PhraseEntry {
        en: "Processor",
        ar: "المعالج",
    },
    PhraseEntry {
        en: "Processor affinity",
        ar: "تعيين المعالج",
    },
    PhraseEntry {
        en: "Processor:",
        ar: "المعالج:",
    },
    PhraseEntry {
        en: "Profile",
        ar: "ملف التعريف",
    },
    PhraseEntry {
        en: "Programmer",
        ar: "مبرمج",
    },
    PhraseEntry {
        en: "Programmer layout",
        ar: "تخطيط المبرمج",
    },
    PhraseEntry {
        en: "Programs",
        ar: "البرامج",
    },
    PhraseEntry {
        en: "Programs and Features",
        ar: "البرامج والميزات",
    },
    PhraseEntry {
        en: "Programs shown on the first page",
        ar: "البرامج المعروضة في الصفحة الأولى",
    },
    PhraseEntry {
        en: "Project Display",
        ar: "عرض الشاشة",
    },
    PhraseEntry {
        en: "Project to a second screen or TV (Win+P)",
        ar: "العرض على شاشة ثانية أو تلفاز (Win+P)",
    },
    PhraseEntry {
        en: "Project website, release notes, source code, issue tracker, and community chat.",
        ar: "موقع المشروع وملاحظات الإصدار والشيفرة المصدرية ومتتبع المشكلات ودردشة المجتمع.",
    },
    PhraseEntry {
        en: "Properties",
        ar: "الخصائص",
    },
    PhraseEntry {
        en: "Properties / select all",
        ar: "الخصائص / تحديد الكل",
    },
    PhraseEntry {
        en: "Properties...",
        ar: "الخصائص...",
    },
    PhraseEntry {
        en: "Properties:",
        ar: "الخصائص:",
    },
    PhraseEntry {
        en: "Protanopia",
        ar: "عمى الأحمر (Protanopia)",
    },
    PhraseEntry {
        en: "Protanopia (Red-Weak)",
        ar: "عمى الأحمر (ضعف اللون الأحمر)",
    },
    PhraseEntry {
        en: "Protection areas",
        ar: "مناطق الحماية",
    },
    PhraseEntry {
        en: "Proxy",
        ar: "الوكيل",
    },
    PhraseEntry {
        en: "Publisher",
        ar: "الناشر",
    },
    PhraseEntry {
        en: "Publisher:",
        ar: "الناشر:",
    },
    PhraseEntry {
        en: "Pure Flat (0.00)",
        ar: "مسطح تماماً (0.00)",
    },
    PhraseEntry {
        en: "Pure matte OLED black, razor-sharp corners, crimson highlights, zero distraction",
        ar: "أسود OLED مطفأ نقي، زوايا حادة تماماً، إبرازات قرمزية، بدون أي تشتيت",
    },
    PhraseEntry {
        en: "Pushing a window's top or bottom edge to the screen border stretches it vertically while keeping its width.",
        ar: "دفع الحافة العلوية أو السفلية للنافذة إلى حدود الشاشة يمددها عمودياً مع الحفاظ على عرضها.",
    },
    PhraseEntry {
        en: "Python File",
        ar: "ملف Python",
    },
    PhraseEntry {
        en: "Python Script",
        ar: "نص Python البرمجي",
    },
    PhraseEntry {
        en: "Qatar - Riyal",
        ar: "قطر - ريال",
    },
    PhraseEntry {
        en: "Quality preset",
        ar: "إعداد الجودة المسبق",
    },
    PhraseEntry {
        en: "Quality:",
        ar: "الجودة:",
    },
    PhraseEntry {
        en: "Quarts (UK)",
        ar: "كوارت (بريطاني)",
    },
    PhraseEntry {
        en: "Quarts (US)",
        ar: "كوارت (أمريكي)",
    },
    PhraseEntry {
        en: "Quick Access",
        ar: "الوصول السريع",
    },
    PhraseEntry {
        en: "Quick Look",
        ar: "معاينة سريعة",
    },
    PhraseEntry {
        en: "Quick access",
        ar: "الوصول السريع",
    },
    PhraseEntry {
        en: "Quick presets",
        ar: "الإعدادات المسبقة السريعة",
    },
    PhraseEntry {
        en: "Quickly switch visual, GPU, fan, and frame-rate profiles from the radial wheel.",
        ar: "بدّل بسرعة بين ملفات تعريف العرض ومعالج الرسوميات والمراوح ومعدل الإطارات من العجلة الدائرية.",
    },
    PhraseEntry {
        en: "Quiet",
        ar: "هادئ",
    },
    PhraseEntry {
        en: "Quiet (no pop-ups)",
        ar: "هادئ (بدون نوافذ منبثقة)",
    },
    PhraseEntry {
        en: "Quiet apps",
        ar: "التطبيقات الهادئة",
    },
    PhraseEntry {
        en: "Quiet hours",
        ar: "ساعات الهدوء",
    },
    PhraseEntry {
        en: "Quiet: no pop-ups, stays in Notification Center · Off: muted completely",
        ar: "هادئ: بدون نوافذ منبثقة، يبقى في مركز الإشعارات · متوقف: مكتوم تماماً",
    },
    PhraseEntry {
        en: "Quit",
        ar: "إنهاء",
    },
    PhraseEntry {
        en: "RAR Archive",
        ar: "أرشيف RAR",
    },
    PhraseEntry {
        en: "RS File",
        ar: "ملف RS",
    },
    PhraseEntry {
        en: "Radians",
        ar: "راديان",
    },
    PhraseEntry {
        en: "Range",
        ar: "النطاق",
    },
    PhraseEntry {
        en: "Rates are not available. Connect to the internet and select Update rates.",
        ar: "الأسعار غير متوفرة. اتصل بالإنترنت واختر تحديث الأسعار.",
    },
    PhraseEntry {
        en: "Rating",
        ar: "التقييم",
    },
    PhraseEntry {
        en: "Rating:",
        ar: "التقييم:",
    },
    PhraseEntry {
        en: "Raw / Flatness Verifier (1:1 Accel Spotter)",
        ar: "مدقق الخام / التسطح (1:1 Accel Spotter)",
    },
    PhraseEntry {
        en: "Raw Δ",
        ar: "Δ الخام",
    },
    PhraseEntry {
        en: "Read",
        ar: "قراءة",
    },
    PhraseEntry {
        en: "Read notes  →",
        ar: "اقرأ الملاحظات  →",
    },
    PhraseEntry {
        en: "Read speed",
        ar: "سرعة القراءة",
    },
    PhraseEntry {
        en: "Read-only",
        ar: "للقراءة فقط",
    },
    PhraseEntry {
        en: "Read-only session.",
        ar: "جلسة للقراءة فقط.",
    },
    PhraseEntry {
        en: "Reading CPU clocks (helper / sysfs)…",
        ar: "جارٍ قراءة ترددات المعالج (المساعد / sysfs)…",
    },
    PhraseEntry {
        en: "Reading GPU telemetry and clocks (GPU helper / nvidia-smi)…",
        ar: "جارٍ قراءة قياسات وترددات بطاقة الرسوميات (مساعد الرسوميات / nvidia-smi)…",
    },
    PhraseEntry {
        en: "Reading archive contents...",
        ar: "جارٍ قراءة محتويات الأرشيف...",
    },
    PhraseEntry {
        en: "Reading connected RandR outputs…",
        ar: "جارٍ قراءة مخارج RandR المتصلة…",
    },
    PhraseEntry {
        en: "Reading connected displays…",
        ar: "جارٍ قراءة الشاشات المتصلة…",
    },
    PhraseEntry {
        en: "Reading default applications (gio mime)…",
        ar: "جارٍ قراءة التطبيقات الافتراضية (gio mime)…",
    },
    PhraseEntry {
        en: "Reading display brightness…",
        ar: "جارٍ قراءة سطوع الشاشة…",
    },
    PhraseEntry {
        en: "Reading display, driver, EDID, and link health…",
        ar: "جارٍ قراءة حالة الشاشة والتعريف وEDID والوصلة…",
    },
    PhraseEntry {
        en: "Reading locale & regional formats…",
        ar: "جارٍ قراءة اللغة والتنسيقات الإقليمية…",
    },
    PhraseEntry {
        en: "Reading network adapters (nmcli / ip / sysfs)…",
        ar: "جارٍ قراءة محولات الشبكة (nmcli / ip / sysfs)…",
    },
    PhraseEntry {
        en: "Reading pointer themes…",
        ar: "جارٍ قراءة سمات المؤشر…",
    },
    PhraseEntry {
        en: "Reading the monitor's refresh rate…",
        ar: "جارٍ قراءة معدل تحديث الشاشة…",
    },
    PhraseEntry {
        en: "Reading the update state…",
        ar: "جارٍ قراءة حالة التحديث…",
    },
    PhraseEntry {
        en: "Reading...",
        ar: "جارٍ القراءة...",
    },
    PhraseEntry {
        en: "Reading…",
        ar: "جارٍ القراءة…",
    },
    PhraseEntry {
        en: "Reads Steam's config.vdf ShaderCacheManager state.",
        ar: "يقرأ حالة ShaderCacheManager في ملف config.vdf الخاص بـ Steam.",
    },
    PhraseEntry {
        en: "Ready",
        ar: "جاهز",
    },
    PhraseEntry {
        en: "Ready-made looks: icons and colours together.",
        ar: "مظاهر جاهزة: الأيقونات والألوان معاً.",
    },
    PhraseEntry {
        en: "Realtime",
        ar: "الوقت الحقيقي",
    },
    PhraseEntry {
        en: "Receive",
        ar: "استلام",
    },
    PhraseEntry {
        en: "Recent",
        ar: "الأخيرة",
    },
    PhraseEntry {
        en: "Recent Items",
        ar: "العناصر الأخيرة",
    },
    PhraseEntry {
        en: "Recent files",
        ar: "الملفات الأخيرة",
    },
    PhraseEntry {
        en: "Recent items kept",
        ar: "العناصر الأخيرة المحتفظ بها",
    },
    PhraseEntry {
        en: "Recently used",
        ar: "المستخدمة مؤخراً",
    },
    PhraseEntry {
        en: "Recommended: Ctrl + Shift on release never breaks Ctrl+Shift+<key> shortcuts of apps.",
        ar: "موصى به: Ctrl + Shift عند الإفلات لا يعطّل اختصارات Ctrl+Shift+<key> في التطبيقات.",
    },
    PhraseEntry {
        en: "Reconnect at sign-in",
        ar: "إعادة الاتصال عند تسجيل الدخول",
    },
    PhraseEntry {
        en: "Record app history",
        ar: "تسجيل سجل التطبيقات",
    },
    PhraseEntry {
        en: "Recording devices",
        ar: "أجهزة التسجيل",
    },
    PhraseEntry {
        en: "Recycle Bin",
        ar: "سلة المحذوفات",
    },
    PhraseEntry {
        en: "Recycle Bin Location:",
        ar: "موقع سلة المحذوفات:",
    },
    PhraseEntry {
        en: "Recycle Bin Properties",
        ar: "خصائص سلة المحذوفات",
    },
    PhraseEntry {
        en: "Recycle Bin emptied.",
        ar: "تم إفراغ سلة المحذوفات.",
    },
    PhraseEntry {
        en: "Recycling",
        ar: "نقل إلى سلة المحذوفات",
    },
    PhraseEntry {
        en: "Red",
        ar: "أحمر",
    },
    PhraseEntry {
        en: "Redo",
        ar: "إعادة",
    },
    PhraseEntry {
        en: "Reduce Motion",
        ar: "تقليل الحركة",
    },
    PhraseEntry {
        en: "Refresh",
        ar: "تحديث",
    },
    PhraseEntry {
        en: "Refresh Ports",
        ar: "تحديث المنافذ",
    },
    PhraseEntry {
        en: "Refresh calendar events",
        ar: "تحديث أحداث التقويم",
    },
    PhraseEntry {
        en: "Refresh folder",
        ar: "تحديث المجلد",
    },
    PhraseEntry {
        en: "Refresh live settings",
        ar: "تحديث الإعدادات الحية",
    },
    PhraseEntry {
        en: "Refresh now",
        ar: "تحديث الآن",
    },
    PhraseEntry {
        en: "Refresh rate",
        ar: "معدل التحديث",
    },
    PhraseEntry {
        en: "Refreshing...",
        ar: "جارٍ التحديث...",
    },
    PhraseEntry {
        en: "Region",
        ar: "المنطقة",
    },
    PhraseEntry {
        en: "Region & language",
        ar: "المنطقة واللغة",
    },
    PhraseEntry {
        en: "Region & number, date, and time formats",
        ar: "المنطقة وتنسيقات الأرقام والتاريخ والوقت",
    },
    PhraseEntry {
        en: "Region & number/date format overrides",
        ar: "تجاوزات المنطقة وتنسيق الأرقام والتاريخ",
    },
    PhraseEntry {
        en: "Regional format",
        ar: "التنسيق الإقليمي",
    },
    PhraseEntry {
        en: "Regional format locale",
        ar: "لغة التنسيق الإقليمي",
    },
    PhraseEntry {
        en: "Registration Entries",
        ar: "مدخلات التسجيل",
    },
    PhraseEntry {
        en: "Registry Editor",
        ar: "محرر السجل",
    },
    PhraseEntry {
        en: "Regular",
        ar: "عادي",
    },
    PhraseEntry {
        en: "Related pages",
        ar: "صفحات ذات صلة",
    },
    PhraseEntry {
        en: "Related settings",
        ar: "إعدادات ذات صلة",
    },
    PhraseEntry {
        en: "Release notes and recent updates",
        ar: "ملاحظات الإصدار والتحديثات الأخيرة",
    },
    PhraseEntry {
        en: "Remember my credentials",
        ar: "تذكر بيانات الاعتماد",
    },
    PhraseEntry {
        en: "Remember my searches and opened items",
        ar: "تذكر عمليات البحث والعناصر المفتوحة",
    },
    PhraseEntry {
        en: "Remind me",
        ar: "ذكّرني",
    },
    PhraseEntry {
        en: "Remote settings",
        ar: "إعدادات الاتصال البعيد",
    },
    PhraseEntry {
        en: "Removable drive",
        ar: "محرك قابل للإزالة",
    },
    PhraseEntry {
        en: "Remove",
        ar: "إزالة",
    },
    PhraseEntry {
        en: "Remove files immediately when deleted.",
        ar: "إزالة الملفات فور حذفها.",
    },
    PhraseEntry {
        en: "Remove from folder",
        ar: "إزالة من المجلد",
    },
    PhraseEntry {
        en: "Remove old updates",
        ar: "إزالة التحديثات القديمة",
    },
    PhraseEntry {
        en: "Removing the letter hides this drive from My PC without deleting data.",
        ar: "تؤدي إزالة الحرف إلى إخفاء هذا القرص من جهازي دون حذف البيانات.",
    },
    PhraseEntry {
        en: "Remuxes H.264/H.265 with PCM audio -> *_resolve_audio.mov",
        ar: "يعيد دمج H.264/H.265 مع صوت PCM -> *_resolve_audio.mov",
    },
    PhraseEntry {
        en: "Rename",
        ar: "إعادة التسمية",
    },
    PhraseEntry {
        en: "Rename / new folder",
        ar: "إعادة تسمية / مجلد جديد",
    },
    PhraseEntry {
        en: "Rename File",
        ar: "إعادة تسمية الملف",
    },
    PhraseEntry {
        en: "Rename folder",
        ar: "إعادة تسمية المجلد",
    },
    PhraseEntry {
        en: "Rename layout",
        ar: "إعادة تسمية التخطيط",
    },
    PhraseEntry {
        en: "Rename...",
        ar: "إعادة تسمية...",
    },
    PhraseEntry {
        en: "Renamed.",
        ar: "تمت إعادة التسمية.",
    },
    PhraseEntry {
        en: "Repeat delay",
        ar: "تأخير التكرار",
    },
    PhraseEntry {
        en: "Repeat rate",
        ar: "معدل التكرار",
    },
    PhraseEntry {
        en: "Replace",
        ar: "استبدال",
    },
    PhraseEntry {
        en: "Replace / go to line",
        ar: "استبدال / انتقال إلى سطر",
    },
    PhraseEntry {
        en: "Replace All",
        ar: "استبدال الكل",
    },
    PhraseEntry {
        en: "Replace in extension",
        ar: "استبدال في الامتداد",
    },
    PhraseEntry {
        en: "Replace or Skip Files",
        ar: "استبدال الملفات أو تخطيها",
    },
    PhraseEntry {
        en: "Replace...",
        ar: "استبدال...",
    },
    PhraseEntry {
        en: "Replace:",
        ar: "استبدال:",
    },
    PhraseEntry {
        en: "Replacement text",
        ar: "نص الاستبدال",
    },
    PhraseEntry {
        en: "Replaces the whole list with a ready-made set.",
        ar: "يستبدل القائمة كاملةً بمجموعة جاهزة.",
    },
    PhraseEntry {
        en: "Report a Bug",
        ar: "الإبلاغ عن خطأ",
    },
    PhraseEntry {
        en: "Require sign-in",
        ar: "طلب تسجيل الدخول",
    },
    PhraseEntry {
        en: "Rescanned USB ports.",
        ar: "تمت إعادة فحص منافذ USB.",
    },
    PhraseEntry {
        en: "Reset",
        ar: "إعادة تعيين",
    },
    PhraseEntry {
        en: "Reset Folders",
        ar: "إعادة تعيين المجلدات",
    },
    PhraseEntry {
        en: "Reset GPU graphs",
        ar: "إعادة تعيين رسوم معالج الرسومات",
    },
    PhraseEntry {
        en: "Reset Test",
        ar: "إعادة تعيين الاختبار",
    },
    PhraseEntry {
        en: "Reset column widths",
        ar: "إعادة تعيين عرض الأعمدة",
    },
    PhraseEntry {
        en: "Reset default",
        ar: "إعادة تعيين الافتراضي",
    },
    PhraseEntry {
        en: "Reset order",
        ar: "إعادة تعيين الترتيب",
    },
    PhraseEntry {
        en: "Reset to Stock",
        ar: "إعادة التعيين إلى الأصلي",
    },
    PhraseEntry {
        en: "Reset to default",
        ar: "إعادة التعيين إلى الافتراضي",
    },
    PhraseEntry {
        en: "Resident daemons and login autostart entries.",
        ar: "الخدمات المقيمة وإدخالات البدء التلقائي عند تسجيل الدخول.",
    },
    PhraseEntry {
        en: "Resize glued adjacent snapped windows together",
        ar: "تغيير حجم النوافذ المثبّتة المتجاورة الملتصقة معاً",
    },
    PhraseEntry {
        en: "Resolution and refresh rate",
        ar: "الدقة ومعدل التحديث",
    },
    PhraseEntry {
        en: "Resolution and refresh rate switcher",
        ar: "مبدّل الدقة ومعدل التحديث",
    },
    PhraseEntry {
        en: "Resource Monitor",
        ar: "مراقب الموارد",
    },
    PhraseEntry {
        en: "Resource usage since Task Manager started for the current user account and the system.",
        ar: "استخدام الموارد منذ بدء مدير المهام لحساب المستخدم الحالي والنظام.",
    },
    PhraseEntry {
        en: "Restart",
        ar: "إعادة التشغيل",
    },
    PhraseEntry {
        en: "Restart required to apply",
        ar: "تلزم إعادة التشغيل للتطبيق",
    },
    PhraseEntry {
        en: "Restart this PC?",
        ar: "إعادة تشغيل هذا الكمبيوتر؟",
    },
    PhraseEntry {
        en: "Restore",
        ar: "استعادة",
    },
    PhraseEntry {
        en: "Restore Default Zoom",
        ar: "استعادة التكبير الافتراضي",
    },
    PhraseEntry {
        en: "Restore Defaults",
        ar: "استعادة الافتراضيات",
    },
    PhraseEntry {
        en: "Restore Unsaved Text on Start",
        ar: "استعادة النص غير المحفوظ عند البدء",
    },
    PhraseEntry {
        en: "Restore all items",
        ar: "استعادة جميع العناصر",
    },
    PhraseEntry {
        en: "Restore icon layout",
        ar: "استعادة تخطيط الأيقونات",
    },
    PhraseEntry {
        en: "Restore points",
        ar: "نقاط الاستعادة",
    },
    PhraseEntry {
        en: "Restore previous folder tabs at launch",
        ar: "استعادة ألسنة المجلدات السابقة عند التشغيل",
    },
    PhraseEntry {
        en: "Restore unsaved text on start",
        ar: "استعادة النص غير المحفوظ عند البدء",
    },
    PhraseEntry {
        en: "Restored unsaved text",
        ar: "تمت استعادة النص غير المحفوظ",
    },
    PhraseEntry {
        en: "Result is undefined",
        ar: "النتيجة غير معرّفة",
    },
    PhraseEntry {
        en: "Results",
        ar: "النتائج",
    },
    PhraseEntry {
        en: "Resume",
        ar: "استئناف",
    },
    PhraseEntry {
        en: "Retry",
        ar: "إعادة المحاولة",
    },
    PhraseEntry {
        en: "Reverse Focus (33 / 67)",
        ar: "تركيز عكسي (33 / 67)",
    },
    PhraseEntry {
        en: "Revert",
        ar: "تراجع",
    },
    PhraseEntry {
        en: "Right",
        ar: "يمين",
    },
    PhraseEntry {
        en: "Right (O|HMC, title left)",
        ar: "يمين (O|HMC، العنوان يساراً)",
    },
    PhraseEntry {
        en: "Right:",
        ar: "اليمين:",
    },
    PhraseEntry {
        en: "Romania - Leu",
        ar: "رومانيا - ليو",
    },
    PhraseEntry {
        en: "Rotate\ncircular",
        ar: "تدوير\\nدائري",
    },
    PhraseEntry {
        en: "Rotate\nthrough carry",
        ar: "تدوير\\nعبر الحمل",
    },
    PhraseEntry {
        en: "Rotate circular shift",
        ar: "تدوير بإزاحة دائرية",
    },
    PhraseEntry {
        en: "Rotate through carry circular shift",
        ar: "تدوير بإزاحة دائرية عبر الحمل",
    },
    PhraseEntry {
        en: "Rounded",
        ar: "مستدير",
    },
    PhraseEntry {
        en: "Rounded corners",
        ar: "زوايا مستديرة",
    },
    PhraseEntry {
        en: "Rounded floating cards, pill buttons & soft surfaces",
        ar: "بطاقات عائمة مستديرة، أزرار كبسولية وأسطح ناعمة",
    },
    PhraseEntry {
        en: "Rounded window corners",
        ar: "زوايا نوافذ مستديرة",
    },
    PhraseEntry {
        en: "Run",
        ar: "تشغيل",
    },
    PhraseEntry {
        en: "Run AppImage",
        ar: "تشغيل AppImage",
    },
    PhraseEntry {
        en: "Run VEMAKUIA Performance Index",
        ar: "تشغيل مؤشر أداء VEMAKUIA",
    },
    PhraseEntry {
        en: "Run a single-click checkup across USB ports, display link, mouse flatness, CPU/RAM/GPU stability, SSD health, and network jitter.",
        ar: "شغّل فحصاً بنقرة واحدة لمنافذ USB، وصلة العرض، تسطيح الفأرة، استقرار CPU/RAM/GPU، صحة SSD، وتذبذب الشبكة.",
    },
    PhraseEntry {
        en: "Run as administrator",
        ar: "تشغيل كمسؤول",
    },
    PhraseEntry {
        en: "Run command",
        ar: "تشغيل أمر",
    },
    PhraseEntry {
        en: "Run in Terminal",
        ar: "تشغيل في الطرفية",
    },
    PhraseEntry {
        en: "Run in terminal",
        ar: "تشغيل في الطرفية",
    },
    PhraseEntry {
        en: "Run manual per-core CPU checksum burn, 4-pattern RAM bit-flip verification, GPU thermal stress, and combined power burn.",
        ar: "تشغيل اختبار إجهاد المجموع الاختباري لكل نواة CPU يدوياً، والتحقق من قلب البتات لـ RAM بأربعة أنماط، والإجهاد الحراري لـ GPU، وإجهاد الطاقة المشترك.",
    },
    PhraseEntry {
        en: "Run new task",
        ar: "تشغيل مهمة جديدة",
    },
    PhraseEntry {
        en: "Run once",
        ar: "تشغيل مرة واحدة",
    },
    PhraseEntry {
        en: "Run several copies at the same time",
        ar: "تشغيل عدة نسخ في الوقت نفسه",
    },
    PhraseEntry {
        en: "Run the setup again",
        ar: "إعادة تشغيل الإعداد",
    },
    PhraseEntry {
        en: "Run...",
        ar: "تشغيل...",
    },
    PhraseEntry {
        en: "Running",
        ar: "قيد التشغيل",
    },
    PhraseEntry {
        en: "Running (close Steam before editing config.vdf)",
        ar: "قيد التشغيل (أغلق Steam قبل تعديل config.vdf)",
    },
    PhraseEntry {
        en: "Running app indicator",
        ar: "مؤشر التطبيق قيد التشغيل",
    },
    PhraseEntry {
        en: "Running apps look",
        ar: "مظهر التطبيقات قيد التشغيل",
    },
    PhraseEntry {
        en: "Run…",
        ar: "تشغيل…",
    },
    PhraseEntry {
        en: "Rust Source File",
        ar: "ملف مصدر Rust",
    },
    PhraseEntry {
        en: "SCDC active",
        ar: "SCDC نشط",
    },
    PhraseEntry {
        en: "SHARED BUS",
        ar: "ناقل مشترك",
    },
    PhraseEntry {
        en: "SIGCONT (Continue)",
        ar: "SIGCONT (متابعة)",
    },
    PhraseEntry {
        en: "SIGHUP (Hangup / Reload)",
        ar: "SIGHUP (إعادة تحميل / تعليق)",
    },
    PhraseEntry {
        en: "SIGINT (Interrupt)",
        ar: "SIGINT (مقاطعة)",
    },
    PhraseEntry {
        en: "SIGSTOP (Pause)",
        ar: "SIGSTOP (إيقاف مؤقت)",
    },
    PhraseEntry {
        en: "SQL File",
        ar: "ملف SQL",
    },
    PhraseEntry {
        en: "SRT File",
        ar: "ملف SRT",
    },
    PhraseEntry {
        en: "SVG Document",
        ar: "مستند SVG",
    },
    PhraseEntry {
        en: "SVG Image",
        ar: "صورة SVG",
    },
    PhraseEntry {
        en: "Sa",
        ar: "سب",
    },
    PhraseEntry {
        en: "Safely Remove Hardware",
        ar: "إزالة الأجهزة بأمان",
    },
    PhraseEntry {
        en: "Safely Remove Hardware and Eject Media",
        ar: "إزالة الأجهزة وإخراج الوسائط بأمان",
    },
    PhraseEntry {
        en: "Safely Remove Hardware icon and AutoPlay",
        ar: "أيقونة إزالة الأجهزة بأمان والتشغيل التلقائي",
    },
    PhraseEntry {
        en: "Safely Remove tray icon",
        ar: "أيقونة الإزالة الآمنة في صينية النظام",
    },
    PhraseEntry {
        en: "Sakura Night",
        ar: "ليلة ساكورا",
    },
    PhraseEntry {
        en: "Sakura Night: cherry blossom petals tumbling under a full moon.",
        ar: "ليلة ساكورا: بتلات أزهار الكرز تتساقط تحت بدر مكتمل.",
    },
    PhraseEntry {
        en: "Sakura Pastel",
        ar: "ساكورا باستيل",
    },
    PhraseEntry {
        en: "Same switch as Alt+C and View > Show desktop icons.",
        ar: "نفس مفتاح Alt+C وعرض > إظهار أيقونات سطح المكتب.",
    },
    PhraseEntry {
        en: "Sample Text",
        ar: "نص تجريبي",
    },
    PhraseEntry {
        en: "Sat",
        ar: "السبت",
    },
    PhraseEntry {
        en: "Sat 14 Nov",
        ar: "السبت 14 نوفمبر",
    },
    PhraseEntry {
        en: "Saturday",
        ar: "السبت",
    },
    PhraseEntry {
        en: "Saudi Arabia - Riyal",
        ar: "المملكة العربية السعودية - ريال",
    },
    PhraseEntry {
        en: "Save",
        ar: "حفظ",
    },
    PhraseEntry {
        en: "Save & Apply",
        ar: "حفظ وتطبيق",
    },
    PhraseEntry {
        en: "Save As",
        ar: "حفظ باسم",
    },
    PhraseEntry {
        en: "Save As...",
        ar: "حفظ باسم...",
    },
    PhraseEntry {
        en: "Save As:",
        ar: "حفظ باسم:",
    },
    PhraseEntry {
        en: "Save Current",
        ar: "حفظ الحالي",
    },
    PhraseEntry {
        en: "Save as type:",
        ar: "حفظ كنوع:",
    },
    PhraseEntry {
        en: "Save icon layout",
        ar: "حفظ تخطيط الأيقونات",
    },
    PhraseEntry {
        en: "Save icon layout...",
        ar: "حفظ تخطيط الأيقونات...",
    },
    PhraseEntry {
        en: "Save output into \"Resolve Ready\" subfolder",
        ar: "حفظ المخرجات في مجلد فرعي \"Resolve Ready\"",
    },
    PhraseEntry {
        en: "Saved",
        ar: "تم الحفظ",
    },
    PhraseEntry {
        en: "Saved Setup",
        ar: "الإعداد المحفوظ",
    },
    PhraseEntry {
        en: "Saved icon layouts. Named layouts are kept; automatic ones keep the newest 20.",
        ar: "تخطيطات الأيقونات المحفوظة. يتم الاحتفاظ بالتخطيطات المسماة؛ وتحتفظ التلقائية بأحدث 20 تخطيطاً.",
    },
    PhraseEntry {
        en: "Saved shell-wide; the taskbar, menus, VEMAKUIA apps and GTK / Qt apps follow it. Some apps pick it up at their next start.",
        ar: "تم الحفظ على مستوى الواجهة؛ ويتبعه شريط المهام والقوائم وتطبيقات VEMAKUIA وتطبيقات GTK / Qt. بعض التطبيقات تعتمده عند تشغيلها التالي.",
    },
    PhraseEntry {
        en: "Scale",
        ar: "المقياس",
    },
    PhraseEntry {
        en: "Scale and layout",
        ar: "المقياس والتخطيط",
    },
    PhraseEntry {
        en: "Scale of text, apps, and display",
        ar: "مقياس النص والتطبيقات والشاشة",
    },
    PhraseEntry {
        en: "Scale of this display",
        ar: "مقياس هذه الشاشة",
    },
    PhraseEntry {
        en: "Scanning USB buses",
        ar: "جارٍ فحص نواقل USB",
    },
    PhraseEntry {
        en: "Scanning network...",
        ar: "جارٍ فحص الشبكة...",
    },
    PhraseEntry {
        en: "Schedule",
        ar: "الجدول",
    },
    PhraseEntry {
        en: "Schedule night light",
        ar: "جدولة الإضاءة الليلية",
    },
    PhraseEntry {
        en: "Scheduled SSD TRIM is managed by fstrim.timer.",
        ar: "تتم إدارة SSD TRIM المجدول عبر fstrim.timer.",
    },
    PhraseEntry {
        en: "Scheme",
        ar: "المخطط",
    },
    PhraseEntry {
        en: "Science",
        ar: "العلوم",
    },
    PhraseEntry {
        en: "Science & Math",
        ar: "العلوم والرياضيات",
    },
    PhraseEntry {
        en: "Scientific",
        ar: "علمي",
    },
    PhraseEntry {
        en: "Scope:",
        ar: "النطاق:",
    },
    PhraseEntry {
        en: "Screen",
        ar: "الشاشة",
    },
    PhraseEntry {
        en: "Screen Reader & AT-SPI2 Bridge",
        ar: "قارئ الشاشة وجسر AT-SPI2",
    },
    PhraseEntry {
        en: "Screen Reader announcements",
        ar: "إعلانات قارئ الشاشة",
    },
    PhraseEntry {
        en: "Screen and sleep timeouts, lid and power buttons.",
        ar: "مهل الشاشة والسكون وأزرار الغطاء والطاقة.",
    },
    PhraseEntry {
        en: "Screen brightness",
        ar: "سطوع الشاشة",
    },
    PhraseEntry {
        en: "Screen edge magnet reach",
        ar: "مدى جذب حافة الشاشة",
    },
    PhraseEntry {
        en: "Screen off",
        ar: "إيقاف الشاشة",
    },
    PhraseEntry {
        en: "Screen snip",
        ar: "قص الشاشة",
    },
    PhraseEntry {
        en: "Screen timeout",
        ar: "مهلة الشاشة",
    },
    PhraseEntry {
        en: "Screen Δ",
        ar: "الشاشة Δ",
    },
    PhraseEntry {
        en: "Scroll / paste",
        ar: "تمرير / لصق",
    },
    PhraseEntry {
        en: "Search",
        ar: "بحث",
    },
    PhraseEntry {
        en: "Search (Win+S)",
        ar: "بحث (Win+S)",
    },
    PhraseEntry {
        en: "Search Control Panel",
        ar: "البحث في لوحة التحكم",
    },
    PhraseEntry {
        en: "Search Indexer",
        ar: "مفهرس البحث",
    },
    PhraseEntry {
        en: "Search PC",
        ar: "البحث في الجهاز",
    },
    PhraseEntry {
        en: "Search Results",
        ar: "نتائج البحث",
    },
    PhraseEntry {
        en: "Search VemakuiaOS",
        ar: "البحث في VemakuiaOS",
    },
    PhraseEntry {
        en: "Search apps, settings, and files…",
        ar: "ابحث عن التطبيقات والإعدادات والملفات…",
    },
    PhraseEntry {
        en: "Search box",
        ar: "مربع البحث",
    },
    PhraseEntry {
        en: "Search box layout",
        ar: "تخطيط مربع البحث",
    },
    PhraseEntry {
        en: "Search by language or code, for example: ger or de, pol or pl, sp or es.",
        ar: "ابحث باللغة أو الرمز، على سبيل المثال: ger أو de، وpol أو pl، وsp أو es.",
    },
    PhraseEntry {
        en: "Search currency...",
        ar: "البحث عن العملة...",
    },
    PhraseEntry {
        en: "Search in App Installer",
        ar: "البحث في مثبّت التطبيقات",
    },
    PhraseEntry {
        en: "Search inside file contents (plain text files)",
        ar: "البحث داخل محتوى الملفات (ملفات النص العادي)",
    },
    PhraseEntry {
        en: "Search inside files",
        ar: "البحث داخل الملفات",
    },
    PhraseEntry {
        en: "Search inside files on network shares too",
        ar: "البحث داخل الملفات في مشاركات الشبكة أيضاً",
    },
    PhraseEntry {
        en: "Search language, native name, BCP-47 tag, or RTL…",
        ar: "ابحث عن اللغة أو الاسم الأصلي أو وسم BCP-47 أو RTL…",
    },
    PhraseEntry {
        en: "Search name or PID",
        ar: "ابحث عن الاسم أو PID",
    },
    PhraseEntry {
        en: "Search online",
        ar: "البحث عبر الإنترنت",
    },
    PhraseEntry {
        en: "Search programs and files",
        ar: "البحث عن البرامج والملفات",
    },
    PhraseEntry {
        en: "Search results",
        ar: "نتائج البحث",
    },
    PhraseEntry {
        en: "Search the web...",
        ar: "البحث في الويب...",
    },
    PhraseEntry {
        en: "Search, Navigation & Web Search",
        ar: "البحث والتنقل والبحث في الويب",
    },
    PhraseEntry {
        en: "Search...",
        ar: "بحث...",
    },
    PhraseEntry {
        en: "Searching",
        ar: "جارٍ البحث",
    },
    PhraseEntry {
        en: "Searching...",
        ar: "جارٍ البحث...",
    },
    PhraseEntry {
        en: "Seconds",
        ar: "ثوانٍ",
    },
    PhraseEntry {
        en: "Secure Boot",
        ar: "التمهيد الآمن",
    },
    PhraseEntry {
        en: "Security",
        ar: "الأمان",
    },
    PhraseEntry {
        en: "Security and Maintenance",
        ar: "الأمان والصيانة",
    },
    PhraseEntry {
        en: "Security at a glance",
        ar: "الأمان في لمحة",
    },
    PhraseEntry {
        en: "See also",
        ar: "انظر أيضاً",
    },
    PhraseEntry {
        en: "Select All",
        ar: "تحديد الكل",
    },
    PhraseEntry {
        en: "Select Folder",
        ar: "اختر مجلداً",
    },
    PhraseEntry {
        en: "Select a display",
        ar: "اختر شاشة عرض",
    },
    PhraseEntry {
        en: "Select a pointer speed:",
        ar: "اختر سرعة المؤشر:",
    },
    PhraseEntry {
        en: "Select all / insert time and date",
        ar: "تحديد الكل / إدراج الوقت والتاريخ",
    },
    PhraseEntry {
        en: "Select an available letter (or pick an in-use letter to swap):",
        ar: "اختر حرفاً متاحاً (أو اختر حرفاً مستخدماً للتبديل):",
    },
    PhraseEntry {
        en: "Select columns",
        ar: "تحديد الأعمدة",
    },
    PhraseEntry {
        en: "Select none",
        ar: "عدم تحديد شيء",
    },
    PhraseEntry {
        en: "Select the network drive(s) you want to disconnect, and then click OK.",
        ar: "اختر محركات أقراص الشبكة التي تريد فصلها، ثم انقر فوق موافق.",
    },
    PhraseEntry {
        en: "Select this check box to make the button on the right the one you use for primary functions such as selecting and dragging.",
        ar: "حدد مربع الاختيار هذا لجعل الزر الأيمن هو الزر المستخدم للوظائف الأساسية مثل التحديد والسحب.",
    },
    PhraseEntry {
        en: "Select which icons appear on the taskbar",
        ar: "اختر الأيقونات التي تظهر على شريط المهام",
    },
    PhraseEntry {
        en: "Select your primary button",
        ar: "اختر زرك الأساسي",
    },
    PhraseEntry {
        en: "Send",
        ar: "إرسال",
    },
    PhraseEntry {
        en: "Send signal",
        ar: "إرسال إشارة",
    },
    PhraseEntry {
        en: "Send to",
        ar: "إرسال إلى",
    },
    PhraseEntry {
        en: "Seoul",
        ar: "سيول",
    },
    PhraseEntry {
        en: "Sep",
        ar: "سبتمبر",
    },
    PhraseEntry {
        en: "September",
        ar: "سبتمبر",
    },
    PhraseEntry {
        en: "Serbia - Dinar",
        ar: "صربيا - دينار",
    },
    PhraseEntry {
        en: "Service / unit:",
        ar: "الخدمة / الوحدة:",
    },
    PhraseEntry {
        en: "Services",
        ar: "الخدمات",
    },
    PhraseEntry {
        en: "Set affinity",
        ar: "تعيين الارتباط",
    },
    PhraseEntry {
        en: "Set as desktop background",
        ar: "تعيين كخلفية لسطح المكتب",
    },
    PhraseEntry {
        en: "Set default tab",
        ar: "تعيين التبويب الافتراضي",
    },
    PhraseEntry {
        en: "Set hours",
        ar: "تعيين الساعات",
    },
    PhraseEntry {
        en: "Set monitor brightness (DDC/CI)",
        ar: "ضبط سطوع الشاشة (DDC/CI)",
    },
    PhraseEntry {
        en: "Set priority",
        ar: "تعيين الأولوية",
    },
    PhraseEntry {
        en: "Set time automatically (NTP)",
        ar: "ضبط الوقت تلقائيًا (NTP)",
    },
    PhraseEntry {
        en: "Set to 0 to never lock the PC automatically when idle.",
        ar: "اضبطه على 0 لعدم قفل الجهاز تلقائيًا عند الخمول.",
    },
    PhraseEntry {
        en: "Settings",
        ar: "الإعدادات",
    },
    PhraseEntry {
        en: "Settings app",
        ar: "تطبيق الإعدادات",
    },
    PhraseEntry {
        en: "Settings applied.",
        ar: "تم تطبيق الإعدادات.",
    },
    PhraseEntry {
        en: "Settings for selected location",
        ar: "إعدادات الموقع المحدد",
    },
    PhraseEntry {
        en: "Settings for vemakuia-overlay (Alt+Z panel, instant replay, FPS HUD, recording).",
        ar: "إعدادات vemakuia-overlay (لوحة Alt+Z، الإعادة الفورية، مؤشر FPS، التسجيل).",
    },
    PhraseEntry {
        en: "Settings page.",
        ar: "صفحة الإعدادات.",
    },
    PhraseEntry {
        en: "Settings saved.",
        ar: "تم حفظ الإعدادات.",
    },
    PhraseEntry {
        en: "Settings' Home page",
        ar: "الصفحة الرئيسية للإعدادات",
    },
    PhraseEntry {
        en: "Settings' icons",
        ar: "أيقونات الإعدادات",
    },
    PhraseEntry {
        en: "Shader Pre-Caching",
        ar: "التخزين المؤقت المسبق للمظللات",
    },
    PhraseEntry {
        en: "Shanghai",
        ar: "شنغهاي",
    },
    PhraseEntry {
        en: "Share",
        ar: "مشاركة",
    },
    PhraseEntry {
        en: "Share this folder on your private network with Samba.",
        ar: "شارك هذا المجلد على شبكتك الخاصة عبر Samba.",
    },
    PhraseEntry {
        en: "Shareable device summary (no usernames, hostnames, IPs, or serials)",
        ar: "ملخص جهاز قابل للمشاركة (بدون أسماء مستخدمين أو مضيفين أو عناوين IP أو أرقام تسلسلية)",
    },
    PhraseEntry {
        en: "Shared GPU memory",
        ar: "ذاكرة GPU المشتركة",
    },
    PhraseEntry {
        en: "Shared GPU memory usage",
        ar: "استخدام ذاكرة GPU المشتركة",
    },
    PhraseEntry {
        en: "Shared GPU memory:",
        ar: "ذاكرة GPU المشتركة:",
    },
    PhraseEntry {
        en: "Shared folder",
        ar: "مجلد مشترك",
    },
    PhraseEntry {
        en: "Shared folder (connected)",
        ar: "مجلد مشترك (متصل)",
    },
    PhraseEntry {
        en: "Shared with Window frames; changes apply to every open window at once.",
        ar: "مشترك مع إطارات النوافذ؛ تُطبّق التغييرات على كل نافذة مفتوحة فورًا.",
    },
    PhraseEntry {
        en: "Sharing",
        ar: "المشاركة",
    },
    PhraseEntry {
        en: "Sharp",
        ar: "حاد",
    },
    PhraseEntry {
        en: "Sharp (Square)",
        ar: "حاد (مربّع)",
    },
    PhraseEntry {
        en: "Sharp classic flyouts, Search, Action Center & menus",
        ar: "قوائم منبثقة كلاسيكية حادة للبحث ومركز الإجراءات والقوائم",
    },
    PhraseEntry {
        en: "Shell & Menu Style",
        ar: "نمط الواجهة والقوائم",
    },
    PhraseEntry {
        en: "Shell & menu style set to Classic.",
        ar: "تم ضبط نمط الواجهة والقوائم على كلاسيكي.",
    },
    PhraseEntry {
        en: "Shell & menu style set to Modern (Soft Fluent).",
        ar: "تم ضبط نمط الواجهة والقوائم على حديث (Soft Fluent).",
    },
    PhraseEntry {
        en: "Shell Layout",
        ar: "تخطيط الواجهة",
    },
    PhraseEntry {
        en: "Shell Script",
        ar: "نص Shell برمجي",
    },
    PhraseEntry {
        en: "Shell UI style",
        ar: "نمط واجهة المستخدم",
    },
    PhraseEntry {
        en: "Shell clock format (12 / 24-hour)",
        ar: "تنسيق ساعة الواجهة (12 / 24 ساعة)",
    },
    PhraseEntry {
        en: "Shell font (Arial)",
        ar: "خط الواجهة (Arial)",
    },
    PhraseEntry {
        en: "Shift + Caps Lock",
        ar: "Shift + Caps Lock",
    },
    PhraseEntry {
        en: "Short tons (US)",
        ar: "طن قصير (أمريكي)",
    },
    PhraseEntry {
        en: "Shortcut",
        ar: "اختصار",
    },
    PhraseEntry {
        en: "Shortcut name:",
        ar: "اسم الاختصار:",
    },
    PhraseEntry {
        en: "Shortcut updated.",
        ar: "تم تحديث الاختصار.",
    },
    PhraseEntry {
        en: "Show \"Other user\" (switch user)",
        ar: "إظهار \"مستخدم آخر\" (تبديل المستخدم)",
    },
    PhraseEntry {
        en: "Show \"Search the web\" in the results",
        ar: "إظهار \"البحث في الويب\" في النتائج",
    },
    PhraseEntry {
        en: "Show Recent row in Modern grid",
        ar: "إظهار صف العناصر الحديثة في الشبكة الحديثة",
    },
    PhraseEntry {
        en: "Show Snap Layout grid when hovering a window's Maximize button",
        ar: "إظهار شبكة تخطيطات المحاذاة عند التمرير فوق زر تكبير النافذة",
    },
    PhraseEntry {
        en: "Show Task View button",
        ar: "إظهار زر عرض المهام",
    },
    PhraseEntry {
        en: "Show a notification for Critical events",
        ar: "إظهار إشعار للأحداث الحرجة",
    },
    PhraseEntry {
        en: "Show a tray icon with a CPU graph",
        ar: "إظهار أيقونة في شريط النظام برسم بياني للمعالج",
    },
    PhraseEntry {
        en: "Show accent colour on taskbar",
        ar: "إظهار لون التمييز على شريط المهام",
    },
    PhraseEntry {
        en: "Show badges on taskbar buttons",
        ar: "إظهار الشارات على أزرار شريط المهام",
    },
    PhraseEntry {
        en: "Show confirmation on screen when switching",
        ar: "إظهار تأكيد على الشاشة عند التبديل",
    },
    PhraseEntry {
        en: "Show desktop",
        ar: "إظهار سطح المكتب",
    },
    PhraseEntry {
        en: "Show desktop icons",
        ar: "إظهار أيقونات سطح المكتب",
    },
    PhraseEntry {
        en: "Show every program in the most-used list again",
        ar: "إظهار كل برنامج في قائمة الأكثر استخدامًا مجددًا",
    },
    PhraseEntry {
        en: "Show extracted files when complete",
        ar: "إظهار الملفات المستخرجة عند الاكتمال",
    },
    PhraseEntry {
        en: "Show file name extensions",
        ar: "إظهار ملحقات أسماء الملفات",
    },
    PhraseEntry {
        en: "Show folder content previews on icons",
        ar: "إظهار معاينات محتوى المجلد على الأيقونات",
    },
    PhraseEntry {
        en: "Show graphs",
        ar: "إظهار الرسوم البيانية",
    },
    PhraseEntry {
        en: "Show hidden and system files in search results",
        ar: "إظهار الملفات المخفية وملفات النظام في نتائج البحث",
    },
    PhraseEntry {
        en: "Show hidden files",
        ar: "إظهار الملفات المخفية",
    },
    PhraseEntry {
        en: "Show hidden files and folders",
        ar: "إظهار الملفات والمجلدات المخفية",
    },
    PhraseEntry {
        en: "Show hidden files, folders, and drives",
        ar: "إظهار الملفات والمجلدات ومحركات الأقراص المخفية",
    },
    PhraseEntry {
        en: "Show hidden icons",
        ar: "إظهار الأيقونات المخفية",
    },
    PhraseEntry {
        en: "Show kernel threads",
        ar: "إظهار خيوط النواة",
    },
    PhraseEntry {
        en: "Show kernel times",
        ar: "إظهار أوقات النواة",
    },
    PhraseEntry {
        en: "Show less",
        ar: "إظهار أقل",
    },
    PhraseEntry {
        en: "Show live preview pill while dictating",
        ar: "إظهار شارة المعاينة المباشرة أثناء الإملاء",
    },
    PhraseEntry {
        en: "Show location of pointer when I press the CTRL key",
        ar: "إظهار موقع المؤشر عند الضغط على مفتاح CTRL",
    },
    PhraseEntry {
        en: "Show navigation pane",
        ar: "إظهار جزء التنقل",
    },
    PhraseEntry {
        en: "Show only windows from the active workspace",
        ar: "إظهار نوافذ مساحة العمل النشطة فقط",
    },
    PhraseEntry {
        en: "Show only windows of the current workspace",
        ar: "إظهار نوافذ مساحة العمل الحالية فقط",
    },
    PhraseEntry {
        en: "Show open windows",
        ar: "إظهار النوافذ المفتوحة",
    },
    PhraseEntry {
        en: "Show percentage",
        ar: "إظهار النسبة المئوية",
    },
    PhraseEntry {
        en: "Show pop-ups for low-priority notifications",
        ar: "إظهار النوافذ المنبثقة للإشعارات منخفضة الأولوية",
    },
    PhraseEntry {
        en: "Show pop-ups over full-screen windows",
        ar: "إظهار النوافذ المنبثقة فوق نوافذ ملء الشاشة",
    },
    PhraseEntry {
        en: "Show recent",
        ar: "إظهار العناصر الحديثة",
    },
    PhraseEntry {
        en: "Show search box",
        ar: "إظهار مربع البحث",
    },
    PhraseEntry {
        en: "Show search icon",
        ar: "إظهار أيقونة البحث",
    },
    PhraseEntry {
        en: "Show seconds",
        ar: "إظهار الثواني",
    },
    PhraseEntry {
        en: "Show seconds in the taskbar clock",
        ar: "إظهار الثواني في ساعة شريط المهام",
    },
    PhraseEntry {
        en: "Show shortcut arrow on links & launchers",
        ar: "إظهار سهم الاختصار على الروابط والمُشغِّلات",
    },
    PhraseEntry {
        en: "Show sidebar graphs",
        ar: "إظهار الرسوم البيانية للشريط الجانبي",
    },
    PhraseEntry {
        en: "Show technical details",
        ar: "إظهار التفاصيل التقنية",
    },
    PhraseEntry {
        en: "Show the Notification Center's own tray icon",
        ar: "إظهار أيقونة مركز الإشعارات الخاصة في علبة النظام",
    },
    PhraseEntry {
        en: "Show the Safely Remove Hardware indicator in the notification area.",
        ar: "إظهار مؤشر الإزالة الآمنة للأجهزة في منطقة الإعلام.",
    },
    PhraseEntry {
        en: "Show the accent colour on the active window's border",
        ar: "إظهار لون التمييز على حدود النافذة النشطة",
    },
    PhraseEntry {
        en: "Show the app icon in the title bar",
        ar: "إظهار أيقونة التطبيق في شريط العنوان",
    },
    PhraseEntry {
        en: "Show the date",
        ar: "إظهار التاريخ",
    },
    PhraseEntry {
        en: "Show the lock screen picture on the sign-in screen",
        ar: "إظهار صورة شاشة القفل على شاشة تسجيل الدخول",
    },
    PhraseEntry {
        en: "Show the navigation pane",
        ar: "إظهار جزء التنقل",
    },
    PhraseEntry {
        en: "Show the network icon",
        ar: "إظهار أيقونة الشبكة",
    },
    PhraseEntry {
        en: "Show the power button",
        ar: "إظهار زر الطاقة",
    },
    PhraseEntry {
        en: "Show the shortcut arrow on launchers and links",
        ar: "إظهار سهم الاختصار على المُشغِّلات والروابط",
    },
    PhraseEntry {
        en: "Show the tray icon",
        ar: "إظهار أيقونة علبة النظام",
    },
    PhraseEntry {
        en: "Show the volume pop-up on changes",
        ar: "إظهار نافذة مستوى الصوت المنبثقة عند التغيير",
    },
    PhraseEntry {
        en: "Show the window list when the pointer rests on an app",
        ar: "إظهار قائمة النوافذ عند توقف المؤشر فوق التطبيق",
    },
    PhraseEntry {
        en: "Show these choices when a display is connected",
        ar: "إظهار هذه الخيارات عند توصيل شاشة",
    },
    PhraseEntry {
        en: "Show thumbnails instead of icons",
        ar: "إظهار الصور المصغرة بدلاً من الأيقونات",
    },
    PhraseEntry {
        en: "Show tray icon with CPU graph",
        ar: "إظهار أيقونة علبة النظام مع رسم بياني للمعالج",
    },
    PhraseEntry {
        en: "Show video clips of the folder",
        ar: "إظهار مقاطع فيديو المجلد",
    },
    PhraseEntry {
        en: "Show when a camera is in use",
        ar: "إظهار عند استخدام الكاميرا",
    },
    PhraseEntry {
        en: "Show window contents while dragging",
        ar: "إظهار محتويات النافذة أثناء السحب",
    },
    PhraseEntry {
        en: "Show window contents while resizing",
        ar: "إظهار محتويات النافذة أثناء تغيير الحجم",
    },
    PhraseEntry {
        en: "Show window previews in the list",
        ar: "إظهار معاينات النوافذ في القائمة",
    },
    PhraseEntry {
        en: "Show windows side by side",
        ar: "إظهار النوافذ جنباً إلى جنب",
    },
    PhraseEntry {
        en: "Show windows stacked",
        ar: "إظهار النوافذ مكدسة",
    },
    PhraseEntry {
        en: "Shuffle slideshow order",
        ar: "ترتيب عرض الشرائح عشوائياً",
    },
    PhraseEntry {
        en: "Shut Down VemakuiaOS",
        ar: "إيقاف تشغيل VemakuiaOS",
    },
    PhraseEntry {
        en: "Shut down",
        ar: "إيقاف التشغيل",
    },
    PhraseEntry {
        en: "Shut down or sign out",
        ar: "إيقاف التشغيل أو تسجيل الخروج",
    },
    PhraseEntry {
        en: "Shut down this PC?",
        ar: "هل تريد إيقاف تشغيل هذا الكمبيوتر؟",
    },
    PhraseEntry {
        en: "Sign in automatically on startup",
        ar: "تسجيل الدخول تلقائياً عند بدء التشغيل",
    },
    PhraseEntry {
        en: "Sign out",
        ar: "تسجيل الخروج",
    },
    PhraseEntry {
        en: "Sign out of this session?",
        ar: "هل تريد تسجيل الخروج من هذه الجلسة؟",
    },
    PhraseEntry {
        en: "Sign straight into your desktop without typing a password on startup.",
        ar: "تسجيل الدخول مباشرة إلى سطح المكتب دون كتابة كلمة مرور عند بدء التشغيل.",
    },
    PhraseEntry {
        en: "Sign-in options",
        ar: "خيارات تسجيل الدخول",
    },
    PhraseEntry {
        en: "Sign-in options, automatic sign-in",
        ar: "خيارات تسجيل الدخول، تسجيل الدخول التلقائي",
    },
    PhraseEntry {
        en: "Sign-in required (captive portal)",
        ar: "تسجيل الدخول مطلوب (بوابة مقيدة)",
    },
    PhraseEntry {
        en: "Sign-in screen",
        ar: "شاشة تسجيل الدخول",
    },
    PhraseEntry {
        en: "Signal strength:",
        ar: "قوة الإشارة:",
    },
    PhraseEntry {
        en: "Signature",
        ar: "التوقيع",
    },
    PhraseEntry {
        en: "Signature deep obsidian dark with electric VEMAKUIA blue and Crimson Chevron 4K",
        ar: "داكن سبجي عميق مميز مع أزرق VEMAKUIA الكهربائي وشيفرون قرمزي 4K",
    },
    PhraseEntry {
        en: "Signing out will close all open programs in your desktop session. Any unsaved work will be lost.",
        ar: "سيؤدي تسجيل الخروج إلى إغلاق كافة البرامج المفتوحة في جلسة سطح المكتب. سيفقد أي عمل غير محفوظ.",
    },
    PhraseEntry {
        en: "Singapore - Dollar",
        ar: "سنغافورة - دولار",
    },
    PhraseEntry {
        en: "Single-click to open an item",
        ar: "نقر مفرد لفتح عنصر",
    },
    PhraseEntry {
        en: "Size",
        ar: "الحجم",
    },
    PhraseEntry {
        en: "Size on disk:",
        ar: "الحجم على القرص:",
    },
    PhraseEntry {
        en: "Size:",
        ar: "الحجم:",
    },
    PhraseEntry {
        en: "Skip",
        ar: "تخطي",
    },
    PhraseEntry {
        en: "Skip Wine and Proton prefixes",
        ar: "تخطي بادئات Wine وProton",
    },
    PhraseEntry {
        en: "Skip browser and app profile folders",
        ar: "تخطي مجلدات ملفات تعريف المتصفح والتطبيقات",
    },
    PhraseEntry {
        en: "Skip folders marked .nosearch, .noindex or CACHEDIR.TAG",
        ar: "تخطي المجلدات الموسومة بـ .nosearch أو .noindex أو CACHEDIR.TAG",
    },
    PhraseEntry {
        en: "Sky Pastel",
        ar: "سماوي باستيل",
    },
    PhraseEntry {
        en: "Sleep",
        ar: "سكون",
    },
    PhraseEntry {
        en: "Slideshow",
        ar: "عرض الشرائح",
    },
    PhraseEntry {
        en: "Slots used:",
        ar: "الخانات المستخدمة:",
    },
    PhraseEntry {
        en: "Slow",
        ar: "بطيء",
    },
    PhraseEntry {
        en: "Slow Keys",
        ar: "المفاتيح البطيئة",
    },
    PhraseEntry {
        en: "Small",
        ar: "صغير",
    },
    PhraseEntry {
        en: "Small (9 pt)",
        ar: "صغير (9 نقاط)",
    },
    PhraseEntry {
        en: "Small icons",
        ar: "أيقونات صغيرة",
    },
    PhraseEntry {
        en: "Small icons (32)",
        ar: "أيقونات صغيرة (32)",
    },
    PhraseEntry {
        en: "Smooth",
        ar: "سلس",
    },
    PhraseEntry {
        en: "Smooth Gaming (Refresh - 3 FPS + VSync)",
        ar: "لعب سلس (معدل التحديث - 3 FPS + VSync)",
    },
    PhraseEntry {
        en: "Smooth edges of screen fonts",
        ar: "تنعيم حواف خطوط الشاشة",
    },
    PhraseEntry {
        en: "Smooth gaming is off: no FPS cap. Running games follow at once.",
        ar: "اللعب السلس متوقف: لا يوجد حد لمعدل الإطارات. تتبع الألعاب الجارية ذلك فورًا.",
    },
    PhraseEntry {
        en: "Smooth zooming",
        ar: "تكبير وتصغير سلس",
    },
    PhraseEntry {
        en: "Snap Assist: opens a live thumbnail picker in the remaining open slot(s) to glue another window with one click.",
        ar: "مساعد المحاذاة: يفتح منتقي معاينات حية في الخانات الفارغة المتبقية لتثبيت نافذة أخرى بنقرة واحدة.",
    },
    PhraseEntry {
        en: "Snap windows by dragging to screen edges or corners",
        ar: "محاذاة النوافذ بسحبها إلى حواف الشاشة أو زواياها",
    },
    PhraseEntry {
        en: "Snap windows, snap layouts and the Alt+Tab switcher.",
        ar: "محاذاة النوافذ وتخطيطات المحاذاة ومبدل Alt+Tab.",
    },
    PhraseEntry {
        en: "Snappy P3",
        ar: "Snappy P3",
    },
    PhraseEntry {
        en: "Snappy P3 (Recommended)",
        ar: "Snappy P3 (موصى به)",
    },
    PhraseEntry {
        en: "Snip",
        ar: "قصاصة",
    },
    PhraseEntry {
        en: "Snipping Tool",
        ar: "أداة القصاصة",
    },
    PhraseEntry {
        en: "Sockets:",
        ar: "المقابس:",
    },
    PhraseEntry {
        en: "Soft Pastel",
        ar: "باستيل ناعم",
    },
    PhraseEntry {
        en: "Soft magnetic resistance when moving a floating window flush against the left or right screen edge (0 = off).",
        ar: "مقاومة مغناطيسية خفيفة عند تحريك نافذة عائمة بمحاذاة حافة الشاشة اليسرى أو اليمنى (0 = إيقاف).",
    },
    PhraseEntry {
        en: "Soft oat linen tones, deep roast ink, and calm botanical sage accents",
        ar: "درجات كتان الشوفان الناعمة، وحبر داكن عميق، ولمسات مريمية نباتية هادئة",
    },
    PhraseEntry {
        en: "Soft pastel blossom cards, plum-slate ink, rose accents, and moonlit petals",
        ar: "بطاقات أزهار باستيل ناعمة، وحبر أردوازي داكن، ولمسات وردية، وبتلات مضاءة بنور القمر",
    },
    PhraseEntry {
        en: "Solar Gold",
        ar: "ذهبي شمسي",
    },
    PhraseEntry {
        en: "Solar clock",
        ar: "الساعة الشمسية",
    },
    PhraseEntry {
        en: "Solid color",
        ar: "لون ثابت",
    },
    PhraseEntry {
        en: "Solid colour",
        ar: "لون ثابت",
    },
    PhraseEntry {
        en: "Sort by",
        ar: "فرز حسب",
    },
    PhraseEntry {
        en: "Sound",
        ar: "الصوت",
    },
    PhraseEntry {
        en: "Sound Control Panel",
        ar: "لوحة تحكم الصوت",
    },
    PhraseEntry {
        en: "Sound settings",
        ar: "إعدادات الصوت",
    },
    PhraseEntry {
        en: "Sounds",
        ar: "الأصوات",
    },
    PhraseEntry {
        en: "Source",
        ar: "المصدر",
    },
    PhraseEntry {
        en: "Source repositories and development",
        ar: "مستودعات المصدر والتطوير",
    },
    PhraseEntry {
        en: "Source: (unknown)",
        ar: "المصدر: (غير معروف)",
    },
    PhraseEntry {
        en: "South Africa - Rand",
        ar: "جنوب أفريقيا - راند",
    },
    PhraseEntry {
        en: "Spacing, magnet & shortcuts",
        ar: "التباعد والمغناطيسية والاختصارات",
    },
    PhraseEntry {
        en: "Span",
        ar: "امتداد",
    },
    PhraseEntry {
        en: "Spanish",
        ar: "الإسبانية",
    },
    PhraseEntry {
        en: "Speak shell commands locally using Whisper.",
        ar: "انطق أوامر الصدفة محليًا باستخدام Whisper.",
    },
    PhraseEntry {
        en: "Speak text directly into any focused window.",
        ar: "تحدث لإدخال النص مباشرة في أي نافذة نشطة.",
    },
    PhraseEntry {
        en: "Speakers (Default Output)",
        ar: "مكبرات الصوت (الإخراج الافتراضي)",
    },
    PhraseEntry {
        en: "Speakers: muted",
        ar: "مكبرات الصوت: مكتومة",
    },
    PhraseEntry {
        en: "Speech Rate",
        ar: "سرعة الكلام",
    },
    PhraseEntry {
        en: "Speed",
        ar: "السرعة",
    },
    PhraseEntry {
        en: "Speed:",
        ar: "السرعة:",
    },
    PhraseEntry {
        en: "Speed: Calculating...",
        ar: "السرعة: جارٍ الحساب...",
    },
    PhraseEntry {
        en: "Speed: Paused",
        ar: "السرعة: متوقف مؤقتًا",
    },
    PhraseEntry {
        en: "Spreadsheet",
        ar: "جدول بيانات",
    },
    PhraseEntry {
        en: "Spring motion when windows snap, tile, maximize or get flicked. Idle windows cost nothing; full-screen games are never animated.",
        ar: "حركة نابضية عند محاذاة النوافذ أو تجانبها أو تكبيرها أو قذفها. النوافذ الخاملة لا تستهلك شيئًا، ولا تُحرَّك الألعاب بملء الشاشة أبدًا.",
    },
    PhraseEntry {
        en: "Spring-mass motion for window snaps, tiles and flicks (0% idle CPU, bypassed in fullscreen games).",
        ar: "حركة نابضية لمحاذاة النوافذ وتجانبها وقذفها (0% استهلاك للمعالج عند الخمول، وتُتجاوز في ألعاب ملء الشاشة).",
    },
    PhraseEntry {
        en: "Square centimeters",
        ar: "سنتيمتر مربع",
    },
    PhraseEntry {
        en: "Square feet",
        ar: "قدم مربع",
    },
    PhraseEntry {
        en: "Square inches",
        ar: "بوصة مربعة",
    },
    PhraseEntry {
        en: "Square kilometers",
        ar: "كيلومتر مربع",
    },
    PhraseEntry {
        en: "Square meters",
        ar: "متر مربع",
    },
    PhraseEntry {
        en: "Square miles",
        ar: "ميل مربع",
    },
    PhraseEntry {
        en: "Square millimeters",
        ar: "مليمتر مربع",
    },
    PhraseEntry {
        en: "Square yards",
        ar: "ياردة مربعة",
    },
    PhraseEntry {
        en: "Sri Lanka - Rupee",
        ar: "سريلانكا - روبية",
    },
    PhraseEntry {
        en: "Standard",
        ar: "قياسي",
    },
    PhraseEntry {
        en: "Standard / Scientific / Programmer",
        ar: "قياسية / علمية / مبرمج",
    },
    PhraseEntry {
        en: "Standard user",
        ar: "مستخدم قياسي",
    },
    PhraseEntry {
        en: "Starfield",
        ar: "حقل النجوم",
    },
    PhraseEntry {
        en: "Starfield: a calm flight through softly twinkling stars.",
        ar: "حقل النجوم: رحلة هادئة عبر نجوم تتلألأ بنعومة.",
    },
    PhraseEntry {
        en: "Start",
        ar: "ابدأ",
    },
    PhraseEntry {
        en: "Start Menu",
        ar: "قائمة ابدأ",
    },
    PhraseEntry {
        en: "Start Menu settings",
        ar: "إعدادات قائمة ابدأ",
    },
    PhraseEntry {
        en: "Start at:",
        ar: "البدء في:",
    },
    PhraseEntry {
        en: "Start button",
        ar: "زر ابدأ",
    },
    PhraseEntry {
        en: "Start button & wheel",
        ar: "زر ابدأ والعجلة",
    },
    PhraseEntry {
        en: "Start button effects",
        ar: "تأثيرات زر ابدأ",
    },
    PhraseEntry {
        en: "Start in:",
        ar: "البدء في:",
    },
    PhraseEntry {
        en: "Start menu",
        ar: "قائمة ابدأ",
    },
    PhraseEntry {
        en: "Start menu (pin)",
        ar: "قائمة ابدأ (تثبيت)",
    },
    PhraseEntry {
        en: "Start menu / Search / Action Center",
        ar: "قائمة ابدأ / البحث / مركز الإجراءات",
    },
    PhraseEntry {
        en: "Start menu layout",
        ar: "تخطيط قائمة ابدأ",
    },
    PhraseEntry {
        en: "Start menu left pane",
        ar: "الجزء الأيسر لقائمة ابدأ",
    },
    PhraseEntry {
        en: "Start menu size",
        ar: "حجم قائمة ابدأ",
    },
    PhraseEntry {
        en: "Start menu style",
        ar: "نمط قائمة ابدأ",
    },
    PhraseEntry {
        en: "Started:",
        ar: "بدأ:",
    },
    PhraseEntry {
        en: "Starting",
        ar: "جارٍ البدء",
    },
    PhraseEntry {
        en: "Starting...",
        ar: "جارٍ البدء...",
    },
    PhraseEntry {
        en: "Startup",
        ar: "بدء التشغيل",
    },
    PhraseEntry {
        en: "Startup Apps",
        ar: "تطبيقات بدء التشغيل",
    },
    PhraseEntry {
        en: "Startup and Recovery (GRUB & boot menu)",
        ar: "بدء التشغيل والاسترداد (GRUB وقائمة الإقلاع)",
    },
    PhraseEntry {
        en: "Startup apps",
        ar: "تطبيقات بدء التشغيل",
    },
    PhraseEntry {
        en: "Startup impact",
        ar: "تأثير بدء التشغيل",
    },
    PhraseEntry {
        en: "Startup impact:",
        ar: "تأثير بدء التشغيل:",
    },
    PhraseEntry {
        en: "Startup type",
        ar: "نوع بدء التشغيل",
    },
    PhraseEntry {
        en: "State:",
        ar: "الحالة:",
    },
    PhraseEntry {
        en: "Static",
        ar: "ثابت",
    },
    PhraseEntry {
        en: "Static 4K",
        ar: "4K ثابت",
    },
    PhraseEntry {
        en: "Status",
        ar: "الحالة",
    },
    PhraseEntry {
        en: "Status Bar",
        ar: "شريط الحالة",
    },
    PhraseEntry {
        en: "Status Pills",
        ar: "شارات الحالة",
    },
    PhraseEntry {
        en: "Status bar",
        ar: "شريط الحالة",
    },
    PhraseEntry {
        en: "Status, adapters, addresses",
        ar: "الحالة، المحوّلات، العناوين",
    },
    PhraseEntry {
        en: "Status:",
        ar: "الحالة:",
    },
    PhraseEntry {
        en: "Steam Shader Pre-Caching",
        ar: "التخزين المسبق للمظللات في Steam",
    },
    PhraseEntry {
        en: "Steam is not installed (config.vdf not found)",
        ar: "Steam غير مثبّت (لم يتم العثور على config.vdf)",
    },
    PhraseEntry {
        en: "Steam status",
        ar: "حالة Steam",
    },
    PhraseEntry {
        en: "Sticky Keys (press modifier keys one at a time)",
        ar: "مفاتيح الثبات (اضغط مفاتيح التعديل واحداً تلو الآخر)",
    },
    PhraseEntry {
        en: "Sticky Notes",
        ar: "الملاحظات الملصقة",
    },
    PhraseEntry {
        en: "Sticky, Slow, Bounce & Mouse Keys",
        ar: "مفاتيح الثبات والتبطيء والارتداد والفأرة",
    },
    PhraseEntry {
        en: "Stock",
        ar: "افتراضي",
    },
    PhraseEntry {
        en: "Stone",
        ar: "حجر",
    },
    PhraseEntry {
        en: "Stop",
        ar: "إيقاف",
    },
    PhraseEntry {
        en: "Stop charging at (charge limit)",
        ar: "إيقاف الشحن عند (حد الشحن)",
    },
    PhraseEntry {
        en: "Stopped",
        ar: "متوقف",
    },
    PhraseEntry {
        en: "Storage",
        ar: "التخزين",
    },
    PhraseEntry {
        en: "Storage Sense",
        ar: "استشعار التخزين",
    },
    PhraseEntry {
        en: "Storage Sense (auto-empty Trash older than 30 days & low-space notice)",
        ar: "استشعار التخزين (إفراغ المهملات الأقدم من 30 يوماً تلقائياً وإشعار انخفاض المساحة)",
    },
    PhraseEntry {
        en: "Storage settings",
        ar: "إعدادات التخزين",
    },
    PhraseEntry {
        en: "Strength",
        ar: "القوة",
    },
    PhraseEntry {
        en: "Stretch",
        ar: "تمديد",
    },
    PhraseEntry {
        en: "Strong 100%",
        ar: "قوي 100%",
    },
    PhraseEntry {
        en: "Style",
        ar: "النمط",
    },
    PhraseEntry {
        en: "Su",
        ar: "أح",
    },
    PhraseEntry {
        en: "Subtle indigo · twilight dark",
        ar: "نيلي هادئ · داكن الشفق",
    },
    PhraseEntry {
        en: "Subtle zero-compositor colour cycle; auto-pauses in games & fullscreen",
        ar: "تبديل لوني لطيف بدون مؤلف النوافذ؛ يتوقف تلقائياً في الألعاب وملء الشاشة",
    },
    PhraseEntry {
        en: "Summary view",
        ar: "عرض الملخص",
    },
    PhraseEntry {
        en: "Sun",
        ar: "أحد",
    },
    PhraseEntry {
        en: "Sunday",
        ar: "الأحد",
    },
    PhraseEntry {
        en: "Sunrise",
        ar: "الشروق",
    },
    PhraseEntry {
        en: "Sunset",
        ar: "الغروب",
    },
    PhraseEntry {
        en: "Sunset to sunrise",
        ar: "من الغروب إلى الشروق",
    },
    PhraseEntry {
        en: "Super+Arrows: Snap  |  Super+Z: Layout Grid  |  Shift+Drag: Power Zones  |  Shift+Ctrl+Drag: Span Zones",
        ar: "Super+الأسهم: محاذاة  |  Super+Z: شبكة التخطيط  |  Shift+سحب: المناطق الفعّالة  |  Shift+Ctrl+سحب: توسيع عبر المناطق",
    },
    PhraseEntry {
        en: "Supercomputer",
        ar: "حاسوب فائق",
    },
    PhraseEntry {
        en: "Suspend",
        ar: "تعليق",
    },
    PhraseEntry {
        en: "Suspended",
        ar: "معلّق",
    },
    PhraseEntry {
        en: "Suspended (RTD3 battery saving) — not woken up",
        ar: "معلّق (توفير طاقة البطارية RTD3) — لم يُوقَظ",
    },
    PhraseEntry {
        en: "Swap",
        ar: "ذاكرة التبديل",
    },
    PhraseEntry {
        en: "Swap in use:",
        ar: "التبديل قيد الاستخدام:",
    },
    PhraseEntry {
        en: "Sweden - Krona",
        ar: "السويد - كرونة",
    },
    PhraseEntry {
        en: "Sweep slowly, then flick fast",
        ar: "حرّك ببطء، ثم اندفع بسرعة",
    },
    PhraseEntry {
        en: "Sweep slowly, then flick fast inside the pad...",
        ar: "حرّك ببطء، ثم اندفع بسرعة داخل اللوحة...",
    },
    PhraseEntry {
        en: "Switch between Classic sharp 90° menus and Modern (Soft Fluent) rounded floating surfaces. Applies live across the shell.",
        ar: "التبديل بين القوائم الكلاسيكية ذات الزوايا الحادة 90° والأسطح العائمة المستديرة الحديثة. يُطبّق مباشرةً على كامل الواجهة.",
    },
    PhraseEntry {
        en: "Switch between sharp Classic flyouts & menus and Modern (Soft Fluent) rounded floating surfaces.",
        ar: "التبديل بين القوائم والنوافذ المنبثقة الكلاسيكية الحادة والأسطح العائمة المستديرة الحديثة.",
    },
    PhraseEntry {
        en: "Switch input language shortcut",
        ar: "اختصار تبديل لغة الإدخال",
    },
    PhraseEntry {
        en: "Switch layouts with",
        ar: "تبديل التخطيطات باستخدام",
    },
    PhraseEntry {
        en: "Switch primary and secondary buttons",
        ar: "تبديل الزرين الأساسي والثانوي",
    },
    PhraseEntry {
        en: "Switch to",
        ar: "التبديل إلى",
    },
    PhraseEntry {
        en: "Switch to Dark theme",
        ar: "التبديل إلى السمة الداكنة",
    },
    PhraseEntry {
        en: "Switch to Light theme",
        ar: "التبديل إلى السمة الفاتحة",
    },
    PhraseEntry {
        en: "Switch user",
        ar: "تبديل المستخدم",
    },
    PhraseEntry {
        en: "Switches the primary and secondary mouse buttons right away.",
        ar: "يبدّل بين زري الفأرة الأساسي والثانوي فوراً.",
    },
    PhraseEntry {
        en: "Switches to the Power saver plan when the charge drops to this level on battery.",
        ar: "ينتقل إلى خطة موفر الطاقة عند انخفاض الشحن إلى هذا المستوى على البطارية.",
    },
    PhraseEntry {
        en: "Switching windows",
        ar: "تبديل النوافذ",
    },
    PhraseEntry {
        en: "Switzerland - Franc",
        ar: "سويسرا - فرنك",
    },
    PhraseEntry {
        en: "Sync now",
        ar: "مزامنة الآن",
    },
    PhraseEntry {
        en: "Sync to VBlank",
        ar: "المزامنة مع VBlank",
    },
    PhraseEntry {
        en: "Sync to VBlank (driver)",
        ar: "المزامنة مع VBlank (برنامج التشغيل)",
    },
    PhraseEntry {
        en: "Sync to VBlank is on: OpenGL apps deferring to the driver wait for vertical blank.",
        ar: "المزامنة مع VBlank مفعّلة: تنتظر تطبيقات OpenGL المعتمدة على برنامج التشغيل الفراغ الرأسي.",
    },
    PhraseEntry {
        en: "Synchronised (NTP active)",
        ar: "متزامن (NTP نشط)",
    },
    PhraseEntry {
        en: "Syncing…",
        ar: "جارٍ المزامنة…",
    },
    PhraseEntry {
        en: "Synthwave Grid",
        ar: "شبكة سينثويف",
    },
    PhraseEntry {
        en: "Synthwave Grid: sliced retro sunset sun, 4K starfield, and a glowing perspective neon grid.",
        ar: "شبكة سينثويف: شمس غروب كلاسيكية مقسّمة، وحقل نجوم 4K، وشبكة نيون متوهجة بالمنظور.",
    },
    PhraseEntry {
        en: "System",
        ar: "النظام",
    },
    PhraseEntry {
        en: "System   —   Control Panel (Classic)",
        ar: "النظام   —   لوحة التحكم (كلاسيكي)",
    },
    PhraseEntry {
        en: "System Check",
        ar: "فحص النظام",
    },
    PhraseEntry {
        en: "System Default",
        ar: "افتراضي النظام",
    },
    PhraseEntry {
        en: "System Default (xdg-open)",
        ar: "افتراضي النظام (xdg-open)",
    },
    PhraseEntry {
        en: "System Disk (/)",
        ar: "قرص النظام (/)",
    },
    PhraseEntry {
        en: "System Folder",
        ar: "مجلد النظام",
    },
    PhraseEntry {
        en: "System Health",
        ar: "سلامة النظام",
    },
    PhraseEntry {
        en: "System Information",
        ar: "معلومات النظام",
    },
    PhraseEntry {
        en: "System Properties",
        ar: "خصائص النظام",
    },
    PhraseEntry {
        en: "System Restore",
        ar: "استعادة النظام",
    },
    PhraseEntry {
        en: "System Tray",
        ar: "صينية النظام",
    },
    PhraseEntry {
        en: "System UI font and monospace font",
        ar: "خط واجهة النظام والخط أحادي العرض",
    },
    PhraseEntry {
        en: "System and Security",
        ar: "النظام والأمان",
    },
    PhraseEntry {
        en: "System clock & shell formats",
        ar: "ساعة النظام وتنسيقات الواجهة",
    },
    PhraseEntry {
        en: "System clock and calendar",
        ar: "ساعة النظام والتقويم",
    },
    PhraseEntry {
        en: "System clock, NTP synchronisation, shell clock format, and dual-boot RTC.",
        ar: "ساعة النظام، ومزامنة NTP، وتنسيق ساعة الواجهة، وساعة الوقت الحقيقي (RTC) للإقلاع المزدوج.",
    },
    PhraseEntry {
        en: "System disk:",
        ar: "قرص النظام:",
    },
    PhraseEntry {
        en: "System file",
        ar: "ملف نظام",
    },
    PhraseEntry {
        en: "System locale and shell-wide date, time, and calendar formats.",
        ar: "لغة النظام وتنسيقات التاريخ والوقت والتقويم على مستوى الواجهة.",
    },
    PhraseEntry {
        en: "System properties",
        ar: "خصائص النظام",
    },
    PhraseEntry {
        en: "System protection",
        ar: "حماية النظام",
    },
    PhraseEntry {
        en: "System rating is not available",
        ar: "تقييم النظام غير متاح",
    },
    PhraseEntry {
        en: "System type:",
        ar: "نوع النظام:",
    },
    PhraseEntry {
        en: "System utilities",
        ar: "أدوات النظام المساعدة",
    },
    PhraseEntry {
        en: "TAR Archive",
        ar: "أرشيف TAR",
    },
    PhraseEntry {
        en: "TOML File",
        ar: "ملف TOML",
    },
    PhraseEntry {
        en: "Tab shown when it opens",
        ar: "التبويب المعروض عند الفتح",
    },
    PhraseEntry {
        en: "Tablespoons (UK)",
        ar: "ملعقة كبيرة (بريطانية)",
    },
    PhraseEntry {
        en: "Tablespoons (US)",
        ar: "ملعقة كبيرة (أمريكية)",
    },
    PhraseEntry {
        en: "Tags",
        ar: "الوسوم",
    },
    PhraseEntry {
        en: "Taiwan - Dollar",
        ar: "تايوان - دولار",
    },
    PhraseEntry {
        en: "Tajikistan - Somoni",
        ar: "طاجيكستان - سوموني",
    },
    PhraseEntry {
        en: "Take a small picture of a window when it comes to the front",
        ar: "التقط صورة مصغّرة للنافذة عند ظهورها في المقدمة",
    },
    PhraseEntry {
        en: "Take no action",
        ar: "عدم اتخاذ أي إجراء",
    },
    PhraseEntry {
        en: "Tap with a single finger to single-click",
        ar: "النقر بإصبع واحد للنقر المفرد",
    },
    PhraseEntry {
        en: "Target / Command:",
        ar: "الهدف / الأمر:",
    },
    PhraseEntry {
        en: "Target URL:",
        ar: "رابط URL الهدف:",
    },
    PhraseEntry {
        en: "Target is busy and cannot be completed right now.",
        ar: "الهدف مشغول ولا يمكن إكمال العملية الآن.",
    },
    PhraseEntry {
        en: "Target path or URL:",
        ar: "المسار أو رابط URL الهدف:",
    },
    PhraseEntry {
        en: "Target power limit",
        ar: "حد الطاقة المستهدف",
    },
    PhraseEntry {
        en: "Target:",
        ar: "الهدف:",
    },
    PhraseEntry {
        en: "Task Manager",
        ar: "مدير المهام",
    },
    PhraseEntry {
        en: "Task Manager (Performance tab)",
        ar: "مدير المهام (تبويب الأداء)",
    },
    PhraseEntry {
        en: "Task Scheduler",
        ar: "مجدول المهام",
    },
    PhraseEntry {
        en: "Task View",
        ar: "عرض المهام",
    },
    PhraseEntry {
        en: "Taskbar",
        ar: "شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar alignment",
        ar: "محاذاة شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar and Navigation",
        ar: "شريط المهام والتنقل",
    },
    PhraseEntry {
        en: "Taskbar clock",
        ar: "ساعة شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar items & system icons",
        ar: "عناصر شريط المهام وأيقونات النظام",
    },
    PhraseEntry {
        en: "Taskbar look",
        ar: "مظهر شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar settings",
        ar: "إعدادات شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar size",
        ar: "حجم شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar style",
        ar: "نمط شريط المهام",
    },
    PhraseEntry {
        en: "Taskbar, Start menu, Notification Center, Search",
        ar: "شريط المهام، قائمة ابدأ، مركز الإشعارات، البحث",
    },
    PhraseEntry {
        en: "Tasks",
        ar: "المهام",
    },
    PhraseEntry {
        en: "Teaspoons (UK)",
        ar: "ملعقة صغيرة (بريطانية)",
    },
    PhraseEntry {
        en: "Teaspoons (US)",
        ar: "ملعقة صغيرة (أمريكية)",
    },
    PhraseEntry {
        en: "Tebibits",
        ar: "تيبيبت",
    },
    PhraseEntry {
        en: "Tebibytes",
        ar: "تيبيبايت",
    },
    PhraseEntry {
        en: "Temperature",
        ar: "درجة الحرارة",
    },
    PhraseEntry {
        en: "Template:",
        ar: "القالب:",
    },
    PhraseEntry {
        en: "Terabits",
        ar: "تيرابت",
    },
    PhraseEntry {
        en: "Terabytes",
        ar: "تيرابايت",
    },
    PhraseEntry {
        en: "Terminal",
        ar: "الطرفية",
    },
    PhraseEntry {
        en: "Terminal (Admin)",
        ar: "الطرفية (مسؤول)",
    },
    PhraseEntry {
        en: "Test CPU overclock/undervolt checksums, RAM bit-flips, and GPU thermal stability natively.",
        ar: "اختبر مجاميع اختبار كسر/خفض جهد المعالج، وانقلاب بتات الذاكرة RAM، والاستقرار الحراري لمعالج الرسوميات أصليًا.",
    },
    PhraseEntry {
        en: "Text Document",
        ar: "مستند نصي",
    },
    PhraseEntry {
        en: "Text Documents",
        ar: "المستندات النصية",
    },
    PhraseEntry {
        en: "Text Select",
        ar: "تحديد النص",
    },
    PhraseEntry {
        en: "Text dropped on the desktop becomes a file",
        ar: "النص المُسقَط على سطح المكتب يصبح ملفًا",
    },
    PhraseEntry {
        en: "Text editor",
        ar: "محرر النصوص",
    },
    PhraseEntry {
        en: "Text size",
        ar: "حجم النص",
    },
    PhraseEntry {
        en: "Text to find",
        ar: "النص المراد البحث عنه",
    },
    PhraseEntry {
        en: "Th",
        ar: "خم",
    },
    PhraseEntry {
        en: "Thailand - Baht",
        ar: "تايلاند - بات",
    },
    PhraseEntry {
        en: "The GPU helper refused the change.",
        ar: "رفض مساعد وحدة معالجة الرسوميات التغيير.",
    },
    PhraseEntry {
        en: "The button at the bottom of the menu's right column.",
        ar: "الزر الموجود أسفل العمود الأيمن من القائمة.",
    },
    PhraseEntry {
        en: "The core boosts as high as the card allows.",
        ar: "يرتفع تردد النواة إلى أقصى حد تسمح به البطاقة.",
    },
    PhraseEntry {
        en: "The displays are duplicated; nothing changed.",
        ar: "الشاشات مكررة؛ لم يتغير شيء.",
    },
    PhraseEntry {
        en: "The driver lowers VRAM clocks freely when idle (lowest power).",
        ar: "يخفض برنامج التشغيل ترددات VRAM بحرية عند الخمول (أقل طاقة).",
    },
    PhraseEntry {
        en: "The environment of this process is not available.",
        ar: "بيئة هذه العملية غير متوفرة.",
    },
    PhraseEntry {
        en: "The file name is too long.",
        ar: "اسم الملف طويل جداً.",
    },
    PhraseEntry {
        en: "The first sign-in Welcome wizard.",
        ar: "معالج الترحيب عند أول تسجيل دخول.",
    },
    PhraseEntry {
        en: "The following number of lines at a time:",
        ar: "عدد الأسطر التالي في كل مرة:",
    },
    PhraseEntry {
        en: "The graphics driver's own settings window.",
        ar: "نافذة الإعدادات الخاصة ببرنامج تشغيل الرسوميات.",
    },
    PhraseEntry {
        en: "The menu updates immediately on change.",
        ar: "تتحدّث القائمة فوراً عند التغيير.",
    },
    PhraseEntry {
        en: "The power plan was applied to the NVIDIA card.",
        ar: "تم تطبيق خطة الطاقة على بطاقة NVIDIA.",
    },
    PhraseEntry {
        en: "The window compositor is on: every frame waits for compositing (extra input lag).",
        ar: "مؤلف النوافذ قيد التشغيل: ينتظر كل إطار التركيب (تأخير إدخال إضافي).",
    },
    PhraseEntry {
        en: "The windows of the shell's programs, their dialogs and menus",
        ar: "نوافذ برامج الواجهة ومربعات الحوار والقوائم الخاصة بها",
    },
    PhraseEntry {
        en: "Theme",
        ar: "السمة",
    },
    PhraseEntry {
        en: "Theme Service",
        ar: "خدمة السمات",
    },
    PhraseEntry {
        en: "Theme mode",
        ar: "وضع السمة",
    },
    PhraseEntry {
        en: "Theme mode, bar tint, and live desktop look",
        ar: "وضع السمة ولون الشريط ومظهر سطح المكتب الحي",
    },
    PhraseEntry {
        en: "Theme name",
        ar: "اسم السمة",
    },
    PhraseEntry {
        en: "Themes",
        ar: "السمات",
    },
    PhraseEntry {
        en: "Themes & icons",
        ar: "السمات والأيقونات",
    },
    PhraseEntry {
        en: "Themes & icons (VEMAKUIA Studio)",
        ar: "السمات والأيقونات (VEMAKUIA Studio)",
    },
    PhraseEntry {
        en: "Themes Gallery",
        ar: "معرض السمات",
    },
    PhraseEntry {
        en: "Then",
        ar: "ثم",
    },
    PhraseEntry {
        en: "There's no history yet",
        ar: "لا يوجد سجل بعد",
    },
    PhraseEntry {
        en: "There's nothing saved in memory",
        ar: "لا يوجد شيء محفوظ في الذاكرة",
    },
    PhraseEntry {
        en: "Thermal calories",
        ar: "سعرات حرارية",
    },
    PhraseEntry {
        en: "Thermals & Power",
        ar: "الحرارة والطاقة",
    },
    PhraseEntry {
        en: "These scales need a larger desktop than X11 supports.",
        ar: "تتطلب هذه المقاييس سطح مكتب أكبر مما يدعمه X11.",
    },
    PhraseEntry {
        en: "These settings live in the Network Settings app (vemakuia-network); Settings opens it on this page.",
        ar: "توجد هذه الإعدادات في تطبيق إعدادات الشبكة (vemakuia-network)؛ وتفتحه «الإعدادات» على هذه الصفحة.",
    },
    PhraseEntry {
        en: "This AppImage is not marked executable yet. Only run AppImages from sources you trust.",
        ar: "لم يتم تعيين ملف AppImage هذا كقابل للتنفيذ بعد. شغّل ملفات AppImage من مصادر موثوقة فقط.",
    },
    PhraseEntry {
        en: "This PC",
        ar: "هذا الكمبيوتر",
    },
    PhraseEntry {
        en: "This action cannot be undone.",
        ar: "لا يمكن التراجع عن هذا الإجراء.",
    },
    PhraseEntry {
        en: "This closes all open programs. Save your work first.",
        ar: "يغلق هذا جميع البرامج المفتوحة. احفظ عملك أولاً.",
    },
    PhraseEntry {
        en: "This computer does not report laptop battery or vendor controls.",
        ar: "لا يبلّغ هذا الكمبيوتر عن بطارية محمول أو عناصر تحكم الشركة المصنّعة.",
    },
    PhraseEntry {
        en: "This device is currently disabled.",
        ar: "هذا الجهاز معطّل حالياً.",
    },
    PhraseEntry {
        en: "This device is working properly.",
        ar: "يعمل هذا الجهاز بشكل سليم.",
    },
    PhraseEntry {
        en: "This folder is empty",
        ar: "هذا المجلد فارغ",
    },
    PhraseEntry {
        en: "This folder is empty.",
        ar: "هذا المجلد فارغ.",
    },
    PhraseEntry {
        en: "This name is already in use",
        ar: "هذا الاسم مستخدم بالفعل",
    },
    PhraseEntry {
        en: "This option will check the drive for file system errors.",
        ar: "سيفحص هذا الخيار محرك الأقراص بحثاً عن أخطاء نظام الملفات.",
    },
    PhraseEntry {
        en: "Threads",
        ar: "خيوط التنفيذ",
    },
    PhraseEntry {
        en: "Threads:",
        ar: "خيوط التنفيذ:",
    },
    PhraseEntry {
        en: "Throughput",
        ar: "معدل النقل",
    },
    PhraseEntry {
        en: "Thu",
        ar: "خميس",
    },
    PhraseEntry {
        en: "Thumbnail height, FPS, and scale.",
        ar: "ارتفاع الصورة المصغّرة، ومعدل الإطارات، والمقياس.",
    },
    PhraseEntry {
        en: "Thumbnail strip",
        ar: "شريط الصور المصغّرة",
    },
    PhraseEntry {
        en: "Thursday",
        ar: "الخميس",
    },
    PhraseEntry {
        en: "Tier",
        ar: "المستوى",
    },
    PhraseEntry {
        en: "Tile",
        ar: "تجانب",
    },
    PhraseEntry {
        en: "Tiles",
        ar: "بلاطات",
    },
    PhraseEntry {
        en: "Tilt the wheel to scroll horizontally:",
        ar: "أمِل العجلة للتمرير أفقياً:",
    },
    PhraseEntry {
        en: "Time",
        ar: "الوقت",
    },
    PhraseEntry {
        en: "Time & Language",
        ar: "الوقت واللغة",
    },
    PhraseEntry {
        en: "Time & language",
        ar: "الوقت واللغة",
    },
    PhraseEntry {
        en: "Time a pop-up stays on screen",
        ar: "مدة بقاء النافذة المنبثقة على الشاشة",
    },
    PhraseEntry {
        en: "Time format",
        ar: "تنسيق الوقت",
    },
    PhraseEntry {
        en: "Time zone",
        ar: "المنطقة الزمنية",
    },
    PhraseEntry {
        en: "Time/Date",
        ar: "الوقت/التاريخ",
    },
    PhraseEntry {
        en: "Timeless crisp 90-degree graphite workspace with steel blue accents",
        ar: "مساحة عمل جرافيتية حادة بزاوية 90 درجة وإبرازات أزرق فولاذي",
    },
    PhraseEntry {
        en: "Timer",
        ar: "المؤقت",
    },
    PhraseEntry {
        en: "Titanium Neon",
        ar: "نيون التيتانيوم",
    },
    PhraseEntry {
        en: "Title bar",
        ar: "شريط العنوان",
    },
    PhraseEntry {
        en: "Title bar alignment, button side, app icon and more.",
        ar: "محاذاة شريط العنوان، جهة الأزرار، أيقونة التطبيق والمزيد.",
    },
    PhraseEntry {
        en: "Title bar button style",
        ar: "نمط أزرار شريط العنوان",
    },
    PhraseEntry {
        en: "Title bar buttons",
        ar: "أزرار شريط العنوان",
    },
    PhraseEntry {
        en: "Title bar buttons, window motion, and the taskbar's own look",
        ar: "أزرار شريط العنوان، حركة النوافذ، ومظهر شريط المهام",
    },
    PhraseEntry {
        en: "Title text",
        ar: "نص العنوان",
    },
    PhraseEntry {
        en: "Toaster",
        ar: "منبثق الإشعارات",
    },
    PhraseEntry {
        en: "Toasts for low-priority notifications",
        ar: "إشعارات منبثقة للتنبيهات منخفضة الأولوية",
    },
    PhraseEntry {
        en: "Toasts over full-screen windows",
        ar: "إشعارات منبثقة فوق نوافذ ملء الشاشة",
    },
    PhraseEntry {
        en: "Today",
        ar: "اليوم",
    },
    PhraseEntry {
        en: "Toggle / Clear History",
        ar: "تبديل / مسح السجل",
    },
    PhraseEntry {
        en: "Toggle Code Mode (Plain / Code)",
        ar: "تبديل وضع الشيفرة (عادي / شيفرة)",
    },
    PhraseEntry {
        en: "Toggle hidden items / About & Shortcuts",
        ar: "تبديل العناصر المخفية / حول والاختصارات",
    },
    PhraseEntry {
        en: "Tokyo",
        ar: "طوكيو",
    },
    PhraseEntry {
        en: "Tomorrow at 9:00",
        ar: "غداً الساعة 9:00",
    },
    PhraseEntry {
        en: "Tools",
        ar: "الأدوات",
    },
    PhraseEntry {
        en: "Top / Bottom Stack",
        ar: "تكديس أعلى / أسفل",
    },
    PhraseEntry {
        en: "Top 0.1% in the world",
        ar: "أفضل 0.1% في العالم",
    },
    PhraseEntry {
        en: "Top-edge Snap Bar when dragging a window to the top center",
        ar: "شريط الالتقاط العلوي عند سحب نافذة إلى أعلى المنتصف",
    },
    PhraseEntry {
        en: "Top:",
        ar: "أعلى:",
    },
    PhraseEntry {
        en: "Torrent File",
        ar: "ملف تورنت",
    },
    PhraseEntry {
        en: "Total size:",
        ar: "الحجم الإجمالي:",
    },
    PhraseEntry {
        en: "Touchpad",
        ar: "لوحة اللمس",
    },
    PhraseEntry {
        en: "Touchpad controls",
        ar: "عناصر تحكم لوحة اللمس",
    },
    PhraseEntry {
        en: "Touchpad enabled",
        ar: "تمكين لوحة اللمس",
    },
    PhraseEntry {
        en: "Transcodes to 4:2:2 DNxHR SQ + PCM -> *_resolve.mov",
        ar: "تحويل الترميز إلى 4:2:2 DNxHR SQ + PCM -> *_resolve.mov",
    },
    PhraseEntry {
        en: "Trash",
        ar: "سلة المهملات",
    },
    PhraseEntry {
        en: "Trigonometry",
        ar: "حساب المثلثات",
    },
    PhraseEntry {
        en: "Tritanopia",
        ar: "تريتانوبيا",
    },
    PhraseEntry {
        en: "Tritanopia (Blue-Yellow)",
        ar: "تريتانوبيا (أزرق-أصفر)",
    },
    PhraseEntry {
        en: "True monochrome · zero tint",
        ar: "أحادي اللون حقيقي · دون أي صبغة",
    },
    PhraseEntry {
        en: "TrueType font file",
        ar: "ملف خط TrueType",
    },
    PhraseEntry {
        en: "Tu",
        ar: "ث",
    },
    PhraseEntry {
        en: "Tue",
        ar: "ثلا",
    },
    PhraseEntry {
        en: "Tuesday",
        ar: "الثلاثاء",
    },
    PhraseEntry {
        en: "Tunisia - Dinar",
        ar: "تونس - دينار",
    },
    PhraseEntry {
        en: "Turbo Boost",
        ar: "Turbo Boost",
    },
    PhraseEntry {
        en: "Turkey - Lira",
        ar: "تركيا - ليرة",
    },
    PhraseEntry {
        en: "Turkish",
        ar: "التركية",
    },
    PhraseEntry {
        en: "Turkmenistan - Manat",
        ar: "تركمانستان - مانات",
    },
    PhraseEntry {
        en: "Turn battery saver on automatically at",
        ar: "تشغيل موفر البطارية تلقائيًا عند",
    },
    PhraseEntry {
        en: "Turn off",
        ar: "إيقاف التشغيل",
    },
    PhraseEntry {
        en: "Turn off the display",
        ar: "إيقاف تشغيل الشاشة",
    },
    PhraseEntry {
        en: "Turn on",
        ar: "تشغيل",
    },
    PhraseEntry {
        en: "Turn on typing helpers and keyboard pointer control.",
        ar: "تشغيل مساعدات الكتابة والتحكم بالمؤشر عبر لوحة المفاتيح.",
    },
    PhraseEntry {
        en: "Turn system icons on or off",
        ar: "تشغيل أيقونات النظام أو إيقافها",
    },
    PhraseEntry {
        en: "Turn touchpad off while typing (palm rejection)",
        ar: "إيقاف لوحة اللمس أثناء الكتابة (رفض راحة اليد)",
    },
    PhraseEntry {
        en: "Turned off",
        ar: "متوقف",
    },
    PhraseEntry {
        en: "Turned off (soft rfkill / airplane mode)",
        ar: "متوقف (حظر برمجي / وضع الطيران)",
    },
    PhraseEntry {
        en: "Turned off by hardware switch (hard rfkill)",
        ar: "متوقف عبر مفتاح العتاد (حظر عتادي)",
    },
    PhraseEntry {
        en: "Turned-off apps",
        ar: "التطبيقات المتوقفة",
    },
    PhraseEntry {
        en: "Twilight Comets",
        ar: "مذنبات الشفق",
    },
    PhraseEntry {
        en: "Twilight Comets: a glowing comet glides across a starry dusk sky.",
        ar: "مذنبات الشفق: مذنب متوهج ينساب عبر سماء شفق مرصعة بالنجوم.",
    },
    PhraseEntry {
        en: "Type",
        ar: "النوع",
    },
    PhraseEntry {
        en: "Type here to search",
        ar: "اكتب هنا للبحث",
    },
    PhraseEntry {
        en: "Type the name of a program, folder, document, or Internet resource, and VemakuiaOS will open it for you.",
        ar: "اكتب اسم برنامج أو مجلد أو مستند أو مورد إنترنت، وسيفتحه VemakuiaOS لك.",
    },
    PhraseEntry {
        en: "Type the name of a program, folder, document, or Internet resource, and it will be opened for you.",
        ar: "اكتب اسم برنامج أو مجلد أو مستند أو مورد إنترنت، وسيُفتح لك.",
    },
    PhraseEntry {
        en: "Type to filter current folder (Esc to close)",
        ar: "اكتب لتصفية المجلد الحالي (Esc للإغلاق)",
    },
    PhraseEntry {
        en: "Type:",
        ar: "النوع:",
    },
    PhraseEntry {
        en: "TypeScript File",
        ar: "ملف TypeScript",
    },
    PhraseEntry {
        en: "Typing",
        ar: "الكتابة",
    },
    PhraseEntry {
        en: "Typing & Keyboard",
        ar: "الكتابة ولوحة المفاتيح",
    },
    PhraseEntry {
        en: "Typing & keyboard layout",
        ar: "الكتابة وتخطيط لوحة المفاتيح",
    },
    PhraseEntry {
        en: "USB",
        ar: "USB",
    },
    PhraseEntry {
        en: "USB Audio",
        ar: "صوت USB",
    },
    PhraseEntry {
        en: "USB Drive",
        ar: "محرك أقراص USB",
    },
    PhraseEntry {
        en: "USB Image Writer",
        ar: "كاتب صور USB",
    },
    PhraseEntry {
        en: "USB Ports",
        ar: "منافذ USB",
    },
    PhraseEntry {
        en: "USB Ports & Controller Cleanliness",
        ar: "نظافة منافذ USB ووحدة التحكم",
    },
    PhraseEntry {
        en: "USB Ports & Controller Cleanliness (Spot shared hubs & CPU-direct ports)",
        ar: "نظافة منافذ USB ووحدة التحكم (اكتشاف الموزعات المشتركة والمنافذ المباشرة للمعالج)",
    },
    PhraseEntry {
        en: "USB bus",
        ar: "ناقل USB",
    },
    PhraseEntry {
        en: "USB controllers & connected devices",
        ar: "وحدات تحكم USB والأجهزة المتصلة",
    },
    PhraseEntry {
        en: "USB mouse",
        ar: "فأرة USB",
    },
    PhraseEntry {
        en: "USB power",
        ar: "طاقة USB",
    },
    PhraseEntry {
        en: "UTF-16 BE",
        ar: "UTF-16 BE",
    },
    PhraseEntry {
        en: "UTF-16 BE (no BOM)",
        ar: "UTF-16 BE (دون BOM)",
    },
    PhraseEntry {
        en: "UTF-16 LE",
        ar: "UTF-16 LE",
    },
    PhraseEntry {
        en: "UTF-16 LE (no BOM)",
        ar: "UTF-16 LE (بدون BOM)",
    },
    PhraseEntry {
        en: "UTF-8 with BOM",
        ar: "UTF-8 مع BOM",
    },
    PhraseEntry {
        en: "Ukraine",
        ar: "أوكرانيا",
    },
    PhraseEntry {
        en: "Ukraine - Hryvnia",
        ar: "أوكرانيا - هريفنيا",
    },
    PhraseEntry {
        en: "Ukrainian",
        ar: "الأوكرانية",
    },
    PhraseEntry {
        en: "Ultra High (0.1s)",
        ar: "عالية جدًا (0.1 ث)",
    },
    PhraseEntry {
        en: "Ultra High (10x / 0.1s)",
        ar: "عالية جدًا (10x / 0.1 ث)",
    },
    PhraseEntry {
        en: "Un-hide all",
        ar: "إظهار الكل",
    },
    PhraseEntry {
        en: "Unavailable",
        ar: "غير متوفر",
    },
    PhraseEntry {
        en: "Uncompressed",
        ar: "غير مضغوط",
    },
    PhraseEntry {
        en: "Under every setting: the file or command it is stored in and how the app picks a change up.",
        ar: "تحت كل إعداد: الملف أو الأمر الذي يُحفظ فيه وكيفية التقاط التطبيق للتغيير.",
    },
    PhraseEntry {
        en: "Undo",
        ar: "تراجع",
    },
    PhraseEntry {
        en: "Undo / redo file action",
        ar: "تراجع / إعادة إجراء الملف",
    },
    PhraseEntry {
        en: "Undo Arrange",
        ar: "تراجع عن الترتيب",
    },
    PhraseEntry {
        en: "Undo Cascade all windows",
        ar: "تراجع عن تتالي النوافذ",
    },
    PhraseEntry {
        en: "Undo Show all windows side by side",
        ar: "تراجع عن عرض النوافذ جنبًا إلى جنب",
    },
    PhraseEntry {
        en: "Undo Show all windows stacked",
        ar: "تراجع عن تكديس النوافذ",
    },
    PhraseEntry {
        en: "Undo arrange",
        ar: "تراجع عن الترتيب",
    },
    PhraseEntry {
        en: "Ungroup",
        ar: "فك التجميع",
    },
    PhraseEntry {
        en: "Ungroup folder",
        ar: "فك تجميع المجلد",
    },
    PhraseEntry {
        en: "Uninstall",
        ar: "إلغاء التثبيت",
    },
    PhraseEntry {
        en: "Uninstall a program",
        ar: "إلغاء تثبيت برنامج",
    },
    PhraseEntry {
        en: "United Arab Emirates - Dirham",
        ar: "الإمارات العربية المتحدة - الدرهم",
    },
    PhraseEntry {
        en: "United Kingdom",
        ar: "المملكة المتحدة",
    },
    PhraseEntry {
        en: "United Kingdom - Pound",
        ar: "المملكة المتحدة - الجنيه",
    },
    PhraseEntry {
        en: "United States",
        ar: "الولايات المتحدة",
    },
    PhraseEntry {
        en: "United States - Dollar",
        ar: "الولايات المتحدة - الدولار",
    },
    PhraseEntry {
        en: "Units preview",
        ar: "معاينة الوحدات",
    },
    PhraseEntry {
        en: "Unknown",
        ar: "غير معروف",
    },
    PhraseEntry {
        en: "Unknown bus speed",
        ar: "سرعة ناقل غير معروفة",
    },
    PhraseEntry {
        en: "Unlimited",
        ar: "غير محدود",
    },
    PhraseEntry {
        en: "Unlimited (Stock)",
        ar: "غير محدود (افتراضي)",
    },
    PhraseEntry {
        en: "Unlock",
        ar: "إلغاء القفل",
    },
    PhraseEntry {
        en: "Unlock Drive...",
        ar: "إلغاء قفل محرك الأقراص...",
    },
    PhraseEntry {
        en: "Unlock manufacturer CPU power throttle (PL1)",
        ar: "إلغاء تقييد طاقة المعالج من الشركة المصنّعة (PL1)",
    },
    PhraseEntry {
        en: "Unlocks via udisks2 + polkit without writing your key to disk.",
        ar: "يفتح القفل عبر udisks2 + polkit دون كتابة مفتاحك على القرص.",
    },
    PhraseEntry {
        en: "Unmount",
        ar: "فصل",
    },
    PhraseEntry {
        en: "Unmute",
        ar: "إلغاء الكتم",
    },
    PhraseEntry {
        en: "Unpin",
        ar: "إزالة التثبيت",
    },
    PhraseEntry {
        en: "Unpin current folder",
        ar: "إزالة تثبيت المجلد الحالي",
    },
    PhraseEntry {
        en: "Unpin from Quick access",
        ar: "إزالة التثبيت من الوصول السريع",
    },
    PhraseEntry {
        en: "Unpin from Start Menu",
        ar: "إزالة التثبيت من قائمة ابدأ",
    },
    PhraseEntry {
        en: "Unpin from taskbar",
        ar: "إزالة التثبيت من شريط المهام",
    },
    PhraseEntry {
        en: "Unsaved Changes",
        ar: "تغييرات غير محفوظة",
    },
    PhraseEntry {
        en: "Until 8:00",
        ar: "حتى 8:00",
    },
    PhraseEntry {
        en: "Until I turn it off",
        ar: "حتى أقوم بإيقافه",
    },
    PhraseEntry {
        en: "Until turned off",
        ar: "حتى يتم إيقافه",
    },
    PhraseEntry {
        en: "Untitled",
        ar: "بلا عنوان",
    },
    PhraseEntry {
        en: "Unverified Link",
        ar: "رابط غير مُتحقق منه",
    },
    PhraseEntry {
        en: "Up one folder (or double-click empty space)",
        ar: "الصعود مجلدًا واحدًا (أو النقر المزدوج على مساحة فارغة)",
    },
    PhraseEntry {
        en: "Up time",
        ar: "مدة التشغيل",
    },
    PhraseEntry {
        en: "Update",
        ar: "تحديث",
    },
    PhraseEntry {
        en: "Update & Security",
        ar: "التحديث والأمان",
    },
    PhraseEntry {
        en: "Update & security",
        ar: "التحديث والأمان",
    },
    PhraseEntry {
        en: "Update rates",
        ar: "تحديث الأسعار",
    },
    PhraseEntry {
        en: "Update speed",
        ar: "سرعة التحديث",
    },
    PhraseEntry {
        en: "Update status",
        ar: "حالة التحديث",
    },
    PhraseEntry {
        en: "Updated (cached)",
        ar: "محدّث (مخبأ)",
    },
    PhraseEntry {
        en: "Updated existing calendar",
        ar: "تم تحديث التقويم الحالي",
    },
    PhraseEntry {
        en: "Updates",
        ar: "التحديثات",
    },
    PhraseEntry {
        en: "Updates are manual; local patches",
        ar: "التحديثات يدوية؛ التصحيحات المحلية",
    },
    PhraseEntry {
        en: "Updates available",
        ar: "تتوفر تحديثات",
    },
    PhraseEntry {
        en: "Updating rates...",
        ar: "جارٍ تحديث الأسعار...",
    },
    PhraseEntry {
        en: "Use AutoPlay for all media and devices",
        ar: "استخدام التشغيل التلقائي لجميع الوسائط والأجهزة",
    },
    PhraseEntry {
        en: "Use Default",
        ar: "استخدام الافتراضي",
    },
    PhraseEntry {
        en: "Use Peek to preview the desktop",
        ar: "استخدام «نظرة خاطفة» لمعاينة سطح المكتب",
    },
    PhraseEntry {
        en: "Use the 24-hour clock",
        ar: "استخدام تنسيق 24 ساعة",
    },
    PhraseEntry {
        en: "Use the classic copy window instead of the modern one",
        ar: "استخدام نافذة النسخ الكلاسيكية بدلًا من الحديثة",
    },
    PhraseEntry {
        en: "Used",
        ar: "المُستخدَم",
    },
    PhraseEntry {
        en: "Used for \"Sunset to sunrise\". Pick a city, or Auto to use the system timezone.",
        ar: "يُستخدم لخيار \"من الغروب إلى الشروق\". اختر مدينة، أو \"تلقائي\" لاستخدام المنطقة الزمنية للنظام.",
    },
    PhraseEntry {
        en: "Used space:",
        ar: "المساحة المستخدمة:",
    },
    PhraseEntry {
        en: "User",
        ar: "المستخدم",
    },
    PhraseEntry {
        en: "User Accounts",
        ar: "حسابات المستخدمين",
    },
    PhraseEntry {
        en: "User Accounts (netplwiz)",
        ar: "حسابات المستخدمين (netplwiz)",
    },
    PhraseEntry {
        en: "User autostart",
        ar: "بدء التشغيل التلقائي للمستخدم",
    },
    PhraseEntry {
        en: "User name",
        ar: "اسم المستخدم",
    },
    PhraseEntry {
        en: "User's Files",
        ar: "ملفات المستخدم",
    },
    PhraseEntry {
        en: "User:",
        ar: "المستخدم:",
    },
    PhraseEntry {
        en: "Username",
        ar: "اسم المستخدم",
    },
    PhraseEntry {
        en: "Username:",
        ar: "اسم المستخدم:",
    },
    PhraseEntry {
        en: "Users",
        ar: "المستخدمون",
    },
    PhraseEntry {
        en: "Utilities",
        ar: "أدوات مساعدة",
    },
    PhraseEntry {
        en: "Utilization",
        ar: "الاستخدام",
    },
    PhraseEntry {
        en: "Uzbekistan - Sum",
        ar: "أوزبكستان - سوم",
    },
    PhraseEntry {
        en: "V4L2 webcam devices (/dev/video*) are opened only while testing.",
        ar: "تُفتح أجهزة كاميرا الويب V4L2‏ (/dev/video*) أثناء الاختبار فقط.",
    },
    PhraseEntry {
        en: "VEMAKUIA Administrative Tools",
        ar: "أدوات VEMAKUIA الإدارية",
    },
    PhraseEntry {
        en: "VEMAKUIA Firewall",
        ar: "جدار حماية VEMAKUIA",
    },
    PhraseEntry {
        en: "VEMAKUIA Firewall with Advanced Security",
        ar: "جدار حماية VEMAKUIA ذو الأمان المتقدم",
    },
    PhraseEntry {
        en: "VEMAKUIA Notification Center",
        ar: "مركز إشعارات VEMAKUIA",
    },
    PhraseEntry {
        en: "VEMAKUIA Obsidian",
        ar: "VEMAKUIA Obsidian",
    },
    PhraseEntry {
        en: "VEMAKUIA Performance Index",
        ar: "مؤشر أداء VEMAKUIA",
    },
    PhraseEntry {
        en: "VEMAKUIA Security",
        ar: "أمان VEMAKUIA",
    },
    PhraseEntry {
        en: "VEMAKUIA Security shows whether this PC is protected, one area at a time.",
        ar: "يعرض أمان VEMAKUIA ما إذا كان هذا الكمبيوتر محمياً، قسماً تلو الآخر.",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings",
        ar: "إعدادات VEMAKUIA",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Appearance",
        ar: "إعدادات VEMAKUIA · المظهر",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Apps",
        ar: "إعدادات VEMAKUIA · التطبيقات",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Devices",
        ar: "إعدادات VEMAKUIA · الأجهزة",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Network",
        ar: "إعدادات VEMAKUIA · الشبكة",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Personalisation",
        ar: "إعدادات VEMAKUIA · التخصيص",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Security",
        ar: "إعدادات VEMAKUIA · الأمان",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · System",
        ar: "إعدادات VEMAKUIA · النظام",
    },
    PhraseEntry {
        en: "VEMAKUIA Settings · Time & Language",
        ar: "إعدادات VEMAKUIA · الوقت واللغة",
    },
    PhraseEntry {
        en: "VEMAKUIA Studio",
        ar: "VEMAKUIA Studio",
    },
    PhraseEntry {
        en: "VEMAKUIA System",
        ar: "نظام VEMAKUIA",
    },
    PhraseEntry {
        en: "VERIFIED 1:1 FLAT — ZERO ACCEL",
        ar: "متحقق 1:1 مسطح — دون تسريع",
    },
    PhraseEntry {
        en: "VPN",
        ar: "VPN",
    },
    PhraseEntry {
        en: "VRAM Clock",
        ar: "تردد VRAM",
    },
    PhraseEntry {
        en: "VRAM idle floor",
        ar: "الحد الأدنى لخمول VRAM",
    },
    PhraseEntry {
        en: "Variable refresh (driver)",
        ar: "التحديث المتغير (برنامج التشغيل)",
    },
    PhraseEntry {
        en: "Variable refresh (monitor)",
        ar: "التحديث المتغير (الشاشة)",
    },
    PhraseEntry {
        en: "Variable refresh rate",
        ar: "معدل التحديث المتغير",
    },
    PhraseEntry {
        en: "Variable refresh rate & Driver",
        ar: "معدل التحديث المتغير وبرنامج التشغيل",
    },
    PhraseEntry {
        en: "Variable refresh rate (Adaptive-Sync / VRR)",
        ar: "معدل التحديث المتغير (Adaptive-Sync / VRR)",
    },
    PhraseEntry {
        en: "Variable refresh rate is not supported on this display.",
        ar: "معدل التحديث المتغير غير مدعوم على هذه الشاشة.",
    },
    PhraseEntry {
        en: "Variable refresh rate is on: can add latency or flicker on some panels.",
        ar: "معدل التحديث المتغير مفعّل: قد يضيف زمن استجابة أو وميضًا في بعض الشاشات.",
    },
    PhraseEntry {
        en: "Variants",
        ar: "التنويعات",
    },
    PhraseEntry {
        en: "Velvet Abyss",
        ar: "هاوية مخملية",
    },
    PhraseEntry {
        en: "VemakuiaOS (Native Rust Shell) — No updates waiting.",
        ar: "VemakuiaOS (واجهة Rust أصلية) — لا توجد تحديثات بانتظار التثبيت.",
    },
    PhraseEntry {
        en: "VemakuiaOS Calculator",
        ar: "حاسبة VemakuiaOS",
    },
    PhraseEntry {
        en: "VemakuiaOS Links",
        ar: "روابط VemakuiaOS",
    },
    PhraseEntry {
        en: "VemakuiaOS Website",
        ar: "موقع VemakuiaOS",
    },
    PhraseEntry {
        en: "VemakuiaOS edition",
        ar: "إصدار VemakuiaOS",
    },
    PhraseEntry {
        en: "VemakuiaOS home page and documentation",
        ar: "الصفحة الرئيسية والوثائق لـ VemakuiaOS",
    },
    PhraseEntry {
        en: "VemakuiaOS · Native Rust X11 / MIT-SHM · FreeType + Fontconfig",
        ar: "VemakuiaOS · واجهة Rust أصلية X11 / MIT-SHM · FreeType + Fontconfig",
    },
    PhraseEntry {
        en: "VemakuiaOS · Public Domain (Unlicense / CC0 1.0)",
        ar: "VemakuiaOS · ملكية عامة (Unlicense / CC0 1.0)",
    },
    PhraseEntry {
        en: "VemakuiaOS — Language Pack Install",
        ar: "VemakuiaOS — تثبيت حزمة اللغة",
    },
    PhraseEntry {
        en: "VemakuiaOS — Native Rust File Explorer",
        ar: "VemakuiaOS — مستكشف ملفات أصلي بـ Rust",
    },
    PhraseEntry {
        en: "VemakuiaOS — Orca Screen Reader Install",
        ar: "VemakuiaOS — تثبيت قارئ الشاشة Orca",
    },
    PhraseEntry {
        en: "VemakuiaOS — Ready",
        ar: "VemakuiaOS — جاهز",
    },
    PhraseEntry {
        en: "Vendor-specific",
        ar: "خاص بالشركة المصنعة",
    },
    PhraseEntry {
        en: "Ventilation",
        ar: "التهوية",
    },
    PhraseEntry {
        en: "Verified",
        ar: "مُتحقَّق منه",
    },
    PhraseEntry {
        en: "Verify link",
        ar: "التحقق من الارتباط",
    },
    PhraseEntry {
        en: "Versioned backups of your files and settings to a folder or a drive, on a schedule or now.",
        ar: "نسخ احتياطية مؤرخة لملفاتك وإعداداتك إلى مجلد أو محرك أقراص، وفق جدول زمني أو الآن.",
    },
    PhraseEntry {
        en: "Vertical Resize",
        ar: "تغيير الحجم رأسيًا",
    },
    PhraseEntry {
        en: "Vertical Scrolling",
        ar: "التمرير الرأسي",
    },
    PhraseEntry {
        en: "Very high",
        ar: "مرتفع جدًا",
    },
    PhraseEntry {
        en: "Very low",
        ar: "منخفض جدًا",
    },
    PhraseEntry {
        en: "Via Hub",
        ar: "عبر موزّع",
    },
    PhraseEntry {
        en: "Video",
        ar: "الفيديو",
    },
    PhraseEntry {
        en: "Video Decode",
        ar: "فك ترميز الفيديو",
    },
    PhraseEntry {
        en: "Video Encode",
        ar: "ترميز الفيديو",
    },
    PhraseEntry {
        en: "Video Enhance",
        ar: "تحسين الفيديو",
    },
    PhraseEntry {
        en: "Video Loop (mpv)",
        ar: "تكرار الفيديو (mpv)",
    },
    PhraseEntry {
        en: "Video codec",
        ar: "مرمّز الفيديو",
    },
    PhraseEntry {
        en: "Video player",
        ar: "مشغل الفيديو",
    },
    PhraseEntry {
        en: "Videos",
        ar: "مقاطع الفيديو",
    },
    PhraseEntry {
        en: "Vietnam - Dong",
        ar: "فيتنام - دونغ",
    },
    PhraseEntry {
        en: "Vietnamese input (Fcitx5 Unikey)",
        ar: "الإدخال الفيتنامي (Fcitx5 Unikey)",
    },
    PhraseEntry {
        en: "View",
        ar: "عرض",
    },
    PhraseEntry {
        en: "View Bluetooth adapters and wireless radio status.",
        ar: "عرض محولات Bluetooth وحالة الراديو اللاسلكي.",
    },
    PhraseEntry {
        en: "View Help",
        ar: "عرض التعليمات",
    },
    PhraseEntry {
        en: "View basic information about your computer",
        ar: "عرض معلومات أساسية حول حاسوبك",
    },
    PhraseEntry {
        en: "View basic information about your computer & ELO rating card.",
        ar: "عرض معلومات أساسية حول حاسوبك وبطاقة تصنيف ELO.",
    },
    PhraseEntry {
        en: "View network adapters and change connection settings.",
        ar: "عرض محولات الشبكة وتغيير إعدادات الاتصال.",
    },
    PhraseEntry {
        en: "View update history",
        ar: "عرض سجل التحديثات",
    },
    PhraseEntry {
        en: "View update history in App Installer",
        ar: "عرض سجل التحديثات في مثبّت التطبيقات",
    },
    PhraseEntry {
        en: "Violet",
        ar: "بنفسجي",
    },
    PhraseEntry {
        en: "Virtualization:",
        ar: "المحاكاة الافتراضية:",
    },
    PhraseEntry {
        en: "Vision & Color Filters",
        ar: "الرؤية وفلاتر الألوان",
    },
    PhraseEntry {
        en: "Visual & Focus Aids",
        ar: "المساعدات البصرية والتركيز",
    },
    PhraseEntry {
        en: "Visual effects",
        ar: "المؤثرات البصرية",
    },
    PhraseEntry {
        en: "Visual effects & animations",
        ar: "المؤثرات البصرية والرسوم المتحركة",
    },
    PhraseEntry {
        en: "Voice & Dictation",
        ar: "الصوت والإملاء",
    },
    PhraseEntry {
        en: "Voice Commands",
        ar: "الأوامر الصوتية",
    },
    PhraseEntry {
        en: "Voice command model",
        ar: "نموذج الأوامر الصوتية",
    },
    PhraseEntry {
        en: "Voice commands (Menu / Super+C)",
        ar: "الأوامر الصوتية (Menu / Super+C)",
    },
    PhraseEntry {
        en: "Volume",
        ar: "مستوى الصوت",
    },
    PhraseEntry {
        en: "Volume (measurement)",
        ar: "الحجم (القياس)",
    },
    PhraseEntry {
        en: "Volume Mixer",
        ar: "مازج الصوت",
    },
    PhraseEntry {
        en: "Volume keys change the volume",
        ar: "مفاتيح الصوت تغيّر مستوى الصوت",
    },
    PhraseEntry {
        en: "Volume step",
        ar: "خطوة مستوى الصوت",
    },
    PhraseEntry {
        en: "WCAG AA Contrast",
        ar: "تباين WCAG AA",
    },
    PhraseEntry {
        en: "WEBP File",
        ar: "ملف WEBP",
    },
    PhraseEntry {
        en: "Wait before every Print snip",
        ar: "الانتظار قبل كل لقطة بمفتاح Print",
    },
    PhraseEntry {
        en: "Wait before the panel shows",
        ar: "الانتظار قبل ظهور اللوحة",
    },
    PhraseEntry {
        en: "Waiting for",
        ar: "في انتظار",
    },
    PhraseEntry {
        en: "Wallpaper",
        ar: "خلفية الشاشة",
    },
    PhraseEntry {
        en: "Waning crescent",
        ar: "هلال آخر الشهر",
    },
    PhraseEntry {
        en: "Waning gibbous",
        ar: "أحدب متناقص",
    },
    PhraseEntry {
        en: "Warm Cream",
        ar: "كريمي دافئ",
    },
    PhraseEntry {
        en: "Warm Light",
        ar: "إضاءة دافئة",
    },
    PhraseEntry {
        en: "Warmer colours at night: less blue light, easier on the eyes in the dark.",
        ar: "ألوان أدفأ ليلاً: ضوء أزرق أقل وأريح للعينين في الظلام.",
    },
    PhraseEntry {
        en: "Warning",
        ar: "تحذير",
    },
    PhraseEntry {
        en: "Warsaw",
        ar: "وارسو",
    },
    PhraseEntry {
        en: "Watts",
        ar: "واط",
    },
    PhraseEntry {
        en: "Wave Sound",
        ar: "صوت Wave",
    },
    PhraseEntry {
        en: "Waxing crescent",
        ar: "هلال متزايد",
    },
    PhraseEntry {
        en: "Waxing gibbous",
        ar: "أحدب متزايد",
    },
    PhraseEntry {
        en: "We",
        ar: "أر",
    },
    PhraseEntry {
        en: "Web",
        ar: "الويب",
    },
    PhraseEntry {
        en: "Web Browser",
        ar: "متصفح الويب",
    },
    PhraseEntry {
        en: "Web browser",
        ar: "متصفح الويب",
    },
    PhraseEntry {
        en: "Web calendar settings",
        ar: "إعدادات تقويم الويب",
    },
    PhraseEntry {
        en: "WebHID / Wine Ready (hidraw read/write)",
        ar: "جاهز لـ WebHID / Wine (قراءة/كتابة hidraw)",
    },
    PhraseEntry {
        en: "WebHID Ready",
        ar: "جاهز لـ WebHID",
    },
    PhraseEntry {
        en: "WebP Image",
        ar: "صورة WebP",
    },
    PhraseEntry {
        en: "Webcam/Video",
        ar: "كاميرا الويب/الفيديو",
    },
    PhraseEntry {
        en: "Website",
        ar: "الموقع الإلكتروني",
    },
    PhraseEntry {
        en: "Wed",
        ar: "أربعاء",
    },
    PhraseEntry {
        en: "Wednesday",
        ar: "الأربعاء",
    },
    PhraseEntry {
        en: "Weeks",
        ar: "أسابيع",
    },
    PhraseEntry {
        en: "Weight and Mass",
        ar: "الوزن والكتلة",
    },
    PhraseEntry {
        en: "Weight and mass",
        ar: "الوزن والكتلة",
    },
    PhraseEntry {
        en: "What to include",
        ar: "ما يتم تضمينه",
    },
    PhraseEntry {
        en: "What to index",
        ar: "ما يتم فهرسته",
    },
    PhraseEntry {
        en: "What's New in VemakuiaOS — Patch Notes",
        ar: "ما الجديد في VemakuiaOS — ملاحظات الإصدار",
    },
    PhraseEntry {
        en: "Wheel",
        ar: "العجلة",
    },
    PhraseEntry {
        en: "Wheel & editor theme",
        ar: "العجلة وسمة المحرر",
    },
    PhraseEntry {
        en: "Wheel rate:",
        ar: "معدل العجلة:",
    },
    PhraseEntry {
        en: "Wheel...",
        ar: "العجلة...",
    },
    PhraseEntry {
        en: "When I close the lid (on battery)",
        ar: "عند إغلاق الغطاء (على البطارية)",
    },
    PhraseEntry {
        en: "When I close the lid (plugged in)",
        ar: "عند إغلاق الغطاء (موصل بالكهرباء)",
    },
    PhraseEntry {
        en: "When I press the power button",
        ar: "عند الضغط على زر التشغيل",
    },
    PhraseEntry {
        en: "When I press the power button (on battery)",
        ar: "عند الضغط على زر التشغيل (على البطارية)",
    },
    PhraseEntry {
        en: "When I press the power button (plugged in)",
        ar: "عند الضغط على زر التشغيل (موصل بالكهرباء)",
    },
    PhraseEntry {
        en: "When I press the sleep button",
        ar: "عند الضغط على زر السكون",
    },
    PhraseEntry {
        en: "When I press the sleep button (on battery)",
        ar: "عند الضغط على زر السكون (على البطارية)",
    },
    PhraseEntry {
        en: "When I press the sleep button (plugged in)",
        ar: "عند الضغط على زر السكون (موصل بالكهرباء)",
    },
    PhraseEntry {
        en: "When I snap a window, show what I can glue next to it",
        ar: "عند محاذاة نافذة، اعرض ما يمكن إلصاقه بجانبها",
    },
    PhraseEntry {
        en: "When a removable drive is plugged in",
        ar: "عند توصيل محرك أقراص قابل للإزالة",
    },
    PhraseEntry {
        en: "When plugged in, PC goes to sleep after",
        ar: "عند التوصيل بالكهرباء، يدخل الكمبيوتر في وضع السكون بعد",
    },
    PhraseEntry {
        en: "When plugged in, turn off after",
        ar: "عند التوصيل بالكهرباء، يتم الإيقاف بعد",
    },
    PhraseEntry {
        en: "When taskbar is full",
        ar: "عند امتلاء شريط المهام",
    },
    PhraseEntry {
        en: "Where the history opens (Win+V, Insert)",
        ar: "موقع فتح السجل (Win+V, Insert)",
    },
    PhraseEntry {
        en: "Which controller your mouse / receiver shares, its polling interval, IRQ and autosuspend state.",
        ar: "وحدة التحكم التي يشاركها الماوس أو المستقبل، وفترة الاستطلاع وIRQ وحالة التعليق التلقائي.",
    },
    PhraseEntry {
        en: "While there are errors",
        ar: "أثناء وجود أخطاء",
    },
    PhraseEntry {
        en: "White",
        ar: "أبيض",
    },
    PhraseEntry {
        en: "White mode is under Personalisation > Colours.",
        ar: "الوضع الأبيض متاح ضمن التخصيص > الألوان.",
    },
    PhraseEntry {
        en: "Wi-Fi",
        ar: "Wi-Fi",
    },
    PhraseEntry {
        en: "Wi-Fi is off",
        ar: "Wi-Fi متوقف",
    },
    PhraseEntry {
        en: "Wi-Fi: Connected",
        ar: "Wi-Fi: متصل",
    },
    PhraseEntry {
        en: "Wide with bit keypad",
        ar: "عريض مع لوحة بتات",
    },
    PhraseEntry {
        en: "Wide: bitwise and shift keys",
        ar: "عريض: مفاتيح البت والإزاحة",
    },
    PhraseEntry {
        en: "Win key",
        ar: "مفتاح Win",
    },
    PhraseEntry {
        en: "Win · Win+S · Win+A · Win+V · Win+R · Win+P · Win+G · Alt+Tab",
        ar: "Win · Win+S · Win+A · Win+V · Win+R · Win+P · Win+G · Alt+Tab",
    },
    PhraseEntry {
        en: "Window",
        ar: "النافذة",
    },
    PhraseEntry {
        en: "Window Frames & Taskbar",
        ar: "إطارات النوافذ وشريط المهام",
    },
    PhraseEntry {
        en: "Window Memory",
        ar: "ذاكرة النوافذ",
    },
    PhraseEntry {
        en: "Window button style",
        ar: "نمط أزرار النافذة",
    },
    PhraseEntry {
        en: "Window buttons",
        ar: "أزرار النافذة",
    },
    PhraseEntry {
        en: "Window buttons on left",
        ar: "أزرار النافذة على اليسار",
    },
    PhraseEntry {
        en: "Window contents",
        ar: "محتويات النافذة",
    },
    PhraseEntry {
        en: "Window contents while dragging & resizing",
        ar: "محتويات النافذة أثناء السحب وتغيير الحجم",
    },
    PhraseEntry {
        en: "Window frames",
        ar: "إطارات النوافذ",
    },
    PhraseEntry {
        en: "Window frames & spring physics",
        ar: "إطارات النوافذ وفيزياء النابض",
    },
    PhraseEntry {
        en: "Window frames: title bar colours, styles and rounded corners",
        ar: "إطارات النوافذ: ألوان شريط العنوان والأنماط والزوايا الدائرية",
    },
    PhraseEntry {
        en: "Window hidden — process still running",
        ar: "النافذة مخفية — العملية لا تزال قيد التشغيل",
    },
    PhraseEntry {
        en: "Window look",
        ar: "مظهر النافذة",
    },
    PhraseEntry {
        en: "Window physics",
        ar: "فيزياء النافذة",
    },
    PhraseEntry {
        en: "Window snapping & gluing",
        ar: "التقاط النوافذ والتصاقها",
    },
    PhraseEntry {
        en: "Wooden PC",
        ar: "حاسوب خشبي",
    },
    PhraseEntry {
        en: "Word Wrap",
        ar: "التفاف النص",
    },
    PhraseEntry {
        en: "Word wrap",
        ar: "التفاف النص",
    },
    PhraseEntry {
        en: "Work, Personal…",
        ar: "العمل، الشخصي…",
    },
    PhraseEntry {
        en: "Workgroup:",
        ar: "مجموعة العمل:",
    },
    PhraseEntry {
        en: "Working in Background",
        ar: "العمل في الخلفية",
    },
    PhraseEntry {
        en: "Wrap around",
        ar: "التفاف البحث",
    },
    PhraseEntry {
        en: "Write",
        ar: "كتابة",
    },
    PhraseEntry {
        en: "Write speed",
        ar: "سرعة الكتابة",
    },
    PhraseEntry {
        en: "Write to USB...",
        ar: "كتابة إلى USB...",
    },
    PhraseEntry {
        en: "X metamode",
        ar: "X metamode",
    },
    PhraseEntry {
        en: "X11 keeps at most 4 layouts at once: remove one to add another.",
        ar: "يحتفظ X11 بأربعة تخطيطات كحد أقصى في وقت واحد: أزل واحداً لإضافة آخر.",
    },
    PhraseEntry {
        en: "XKB options",
        ar: "خيارات XKB",
    },
    PhraseEntry {
        en: "XML Document",
        ar: "مستند XML",
    },
    PhraseEntry {
        en: "YAML File",
        ar: "ملف YAML",
    },
    PhraseEntry {
        en: "Yards",
        ar: "ياردات",
    },
    PhraseEntry {
        en: "Years",
        ar: "سنوات",
    },
    PhraseEntry {
        en: "Yellow",
        ar: "أصفر",
    },
    PhraseEntry {
        en: "Yes",
        ar: "نعم",
    },
    PhraseEntry {
        en: "Yesterday",
        ar: "أمس",
    },
    PhraseEntry {
        en: "Yobibits",
        ar: "يوبيبت",
    },
    PhraseEntry {
        en: "Yobibytes",
        ar: "يوبيبايت",
    },
    PhraseEntry {
        en: "Yottabits",
        ar: "يوتابت",
    },
    PhraseEntry {
        en: "Yottabytes",
        ar: "يوتابايت",
    },
    PhraseEntry {
        en: "You can't create a folder here. Open a folder or a drive first.",
        ar: "لا يمكنك إنشاء مجلد هنا. افتح مجلداً أو محرك أقراص أولاً.",
    },
    PhraseEntry {
        en: "You can't save here. Please choose another location.",
        ar: "لا يمكنك الحفظ هنا. الرجاء اختيار موقع آخر.",
    },
    PhraseEntry {
        en: "You're connected to the Internet",
        ar: "أنت متصل بالإنترنت",
    },
    PhraseEntry {
        en: "You're up to date",
        ar: "نظامك محدّث",
    },
    PhraseEntry {
        en: "Your info",
        ar: "معلوماتك",
    },
    PhraseEntry {
        en: "ZRAM devices",
        ar: "أجهزة ZRAM",
    },
    PhraseEntry {
        en: "Zebibits",
        ar: "زيبيبت",
    },
    PhraseEntry {
        en: "Zebibytes",
        ar: "زيبيبايت",
    },
    PhraseEntry {
        en: "Zen (0.25×)",
        ar: "زين (0.25×)",
    },
    PhraseEntry {
        en: "Zetabits",
        ar: "زيتابت",
    },
    PhraseEntry {
        en: "Zetabytes",
        ar: "زيتابايت",
    },
    PhraseEntry {
        en: "Zoom",
        ar: "تكبير/تصغير",
    },
    PhraseEntry {
        en: "Zoom In",
        ar: "تكبير",
    },
    PhraseEntry {
        en: "Zoom Out",
        ar: "تصغير",
    },
    PhraseEntry {
        en: "^  Fewer details",
        ar: "^  تفاصيل أقل",
    },
    PhraseEntry {
        en: "all lanes locked",
        ar: "كل المسارات مقفلة",
    },
    PhraseEntry {
        en: "all running shell daemons switch live",
        ar: "جميع خدمات الواجهة الخلفية تتحول مباشرة",
    },
    PhraseEntry {
        en: "applied at once",
        ar: "يُطبّق فوراً",
    },
    PhraseEntry {
        en: "applied by the taskbar at once",
        ar: "يُطبّق بواسطة شريط المهام فوراً",
    },
    PhraseEntry {
        en: "at once",
        ar: "فوراً",
    },
    PhraseEntry {
        en: "at once (vemakuia-presets)",
        ar: "فوراً (vemakuia-presets)",
    },
    PhraseEntry {
        en: "at once; lasts until log-off (next login starts with driver default)",
        ar: "فوراً؛ يستمر حتى تسجيل الخروج (يبدأ الدخول التالي بإعداد التعريف الافتراضي)",
    },
    PhraseEntry {
        en: "at the next sign-in and newly opened apps",
        ar: "عند تسجيل الدخول التالي والتطبيقات المفتوحة حديثاً",
    },
    PhraseEntry {
        en: "core unlimited",
        ar: "النواة غير محدودة",
    },
    PhraseEntry {
        en: "floor stock",
        ar: "الحد الأدنى الافتراضي",
    },
    PhraseEntry {
        en: "fps",
        ar: "fps",
    },
    PhraseEntry {
        en: "fully charged",
        ar: "مشحون بالكامل",
    },
    PhraseEntry {
        en: "games started after the next login",
        ar: "الألعاب التي تبدأ بعد تسجيل الدخول التالي",
    },
    PhraseEntry {
        en: "lane lock incomplete",
        ar: "قفل المسارات غير مكتمل",
    },
    PhraseEntry {
        en: "median interval",
        ar: "الفاصل الوسيط",
    },
    PhraseEntry {
        en: "min (0 = never)",
        ar: "دقيقة (0 = أبداً)",
    },
    PhraseEntry {
        en: "min idle",
        ar: "دقائق الخمول",
    },
    PhraseEntry {
        en: "ms",
        ar: "ms",
    },
    PhraseEntry {
        en: "not exposed",
        ar: "غير مكشوف",
    },
    PhraseEntry {
        en: "not installed",
        ar: "غير مثبّت",
    },
    PhraseEntry {
        en: "nvidia-smi (live numbers) + GPU helper (clock policy)",
        ar: "nvidia-smi (أرقام فورية) + مساعد GPU (سياسة التردد)",
    },
    PhraseEntry {
        en: "nvidia-smi, read-only (the GPU helper does not report clocks yet)",
        ar: "nvidia-smi، للقراءة فقط (مساعد GPU لا يبلغ عن الترددات بعد)",
    },
    PhraseEntry {
        en: "on battery",
        ar: "على البطارية",
    },
    PhraseEntry {
        en: "per second",
        ar: "في الثانية",
    },
    PhraseEntry {
        en: "plugged in, not charging",
        ar: "متصل بالشاحن، لا يشحن",
    },
    PhraseEntry {
        en: "pt",
        ar: "نقطة",
    },
    PhraseEntry {
        en: "px",
        ar: "بكسل",
    },
    PhraseEntry {
        en: "s",
        ar: "ث",
    },
    PhraseEntry {
        en: "stock VRAM",
        ar: "ذاكرة VRAM الافتراضية",
    },
    PhraseEntry {
        en: "sysfs, read-only (the helper does not report CPU clocks yet)",
        ar: "sysfs، للقراءة فقط (المساعد لا يبلّغ عن ترددات المعالج بعد)",
    },
    PhraseEntry {
        en: "the desktop applies it at once",
        ar: "يطبّقه سطح المكتب فوراً",
    },
    PhraseEntry {
        en: "the desktop watches the file (live)",
        ar: "يراقب سطح المكتب الملف (مباشر)",
    },
    PhraseEntry {
        en: "v  More details",
        ar: "v  المزيد من التفاصيل",
    },
    PhraseEntry {
        en: "watched live via inotify",
        ar: "مراقب مباشرةً عبر inotify",
    },
    PhraseEntry {
        en: "▸  Details",
        ar: "▸  التفاصيل",
    },
    PhraseEntry {
        en: "▾  Details",
        ar: "▾  التفاصيل",
    },
];
