//! RustyNotes — application entry point.
//!
//! A private, offline, open-source notes app for Android written in Rust.
//! The UI is built with Dioxus 0.7 (native Rust driven WebView renderer),
//! the core logic lives in `rnotes-core` (redb storage, backup engine,
//! vault crypto, Markdown) and a small Kotlin bridge handles OS integration.

mod media_server;
mod platform;
mod state;
mod storage;
mod ui;

use dioxus::prelude::*;

use state::{App, Screen, Sheet};
use ui::Icon;

const MAIN_CSS: Asset = asset!("/assets/main.css");
const APP_CSS: Asset = asset!("/assets/app.css");

fn main() {
    // Serve user media (images / thumbnails / videos) to the WebView from a
    // loopback-only HTTP server.
    if let Some(url) = media_server::start() {
        platform::set_media_base_url(url);
    }
    dioxus::launch(Root);
}

/// JavaScript bridge installed once in the WebView. It delegates clicks
/// inside rendered Markdown (task checkboxes, copy buttons, hashtags,
/// mentions, links, images), reports the system color scheme and provides
/// textarea insertion helpers for the formatting toolbar.
const BRIDGE_JS: &str = r#"
(function () {
  if (window.__rnBridgeInstalled) { return; }
  window.__rnBridgeInstalled = true;
  const q = [];
  let wake = null;
  const push = (m) => {
    q.push(m);
    if (wake) { const w = wake; wake = null; w(); }
  };
  window.__rnPush = push;

  // System color scheme
  try {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    push({ t: 'system_theme', dark: mq.matches });
    mq.addEventListener('change', (e) => push({ t: 'system_theme', dark: e.matches }));
  } catch (e) {}

  document.addEventListener('click', (e) => {
    const t = e.target;
    if (!t || !t.closest) { return; }

    const box = t.closest('.task-box');
    if (box) {
      e.preventDefault(); e.stopPropagation();
      const host = box.closest('[data-note-id]');
      push({
        t: 'task',
        i: parseInt(box.getAttribute('data-task-index') || '0', 10),
        note: host ? (host.getAttribute('data-note-id') || '') : '',
        vault: host ? host.getAttribute('data-vault') === '1' : false
      });
      return;
    }

    const copy = t.closest('[data-copy-code]');
    if (copy) {
      e.preventDefault(); e.stopPropagation();
      const card = copy.closest('.code-card');
      const code = card ? card.querySelector('.code-body') : null;
      const text = code ? code.innerText.replace(/\n$/, '') : '';
      const done = () => {
        copy.textContent = '✓ تم';
        push({ t: 'copied' });
        setTimeout(() => { copy.textContent = 'نسخ'; }, 1400);
      };
      const fallback = () => {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed'; ta.style.opacity = '0';
        document.body.appendChild(ta); ta.select();
        try { document.execCommand('copy'); } catch (_) {}
        document.body.removeChild(ta);
        done();
      };
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(done).catch(fallback);
      } else { fallback(); }
      return;
    }

    const tag = t.closest('.rn-tag');
    if (tag) {
      e.preventDefault(); e.stopPropagation();
      push({ t: 'tag', tag: tag.getAttribute('data-tag') || '' });
      return;
    }

    const men = t.closest('.mention');
    if (men) {
      e.preventDefault(); e.stopPropagation();
      push({ t: 'note', id: men.getAttribute('data-note-id') || '' });
      return;
    }

    const link = t.closest('a.rn-link');
    if (link) {
      e.preventDefault(); e.stopPropagation();
      const href = link.getAttribute('href') || '';
      if (href && href !== '#') { push({ t: 'link', url: href }); }
      return;
    }

    const img = t.closest('img.md-img');
    if (img) {
      e.preventDefault(); e.stopPropagation();
      push({ t: 'media', name: img.getAttribute('data-media') || '', src: img.getAttribute('src') || '' });
      return;
    }
  }, true);

  // Formatting toolbar helpers (operate on the live textarea and notify Dioxus).
  const rnTa = () => document.getElementById('rn-body');
  const rnFire = (ta) => { ta.dispatchEvent(new Event('input', { bubbles: true })); };
  window.rnInsertInline = function (before, after, ph) {
    const ta = rnTa(); if (!ta) { return; }
    const s = ta.selectionStart || 0, e = ta.selectionEnd || 0;
    const v = ta.value;
    const sel = v.slice(s, e) || ph;
    ta.value = v.slice(0, s) + before + sel + after + v.slice(e);
    const ns = s + before.length, ne = ns + sel.length;
    ta.focus(); ta.selectionStart = ns; ta.selectionEnd = ne; rnFire(ta);
  };
  window.rnInsertLine = function (prefix) {
    const ta = rnTa(); if (!ta) { return; }
    const s = ta.selectionStart || 0, e = ta.selectionEnd || 0;
    const v = ta.value;
    const ls = v.lastIndexOf('\n', s - 1) + 1;
    let le = v.indexOf('\n', e); if (le === -1) { le = v.length; }
    const block = v.slice(ls, le);
    if (block.startsWith(prefix)) { return; }
    const lines = block.split('\n').map((l) => prefix + l).join('\n');
    ta.value = v.slice(0, ls) + lines + v.slice(le);
    const pos = ls + lines.length;
    ta.focus(); ta.selectionStart = pos; ta.selectionEnd = pos; rnFire(ta);
  };
  window.rnInsertBlock = function (before, after) {
    const ta = rnTa(); if (!ta) { return; }
    const s = ta.selectionStart || 0, e = ta.selectionEnd || 0;
    const v = ta.value;
    const sel = v.slice(s, e);
    const pre = (s > 0 && v[s - 1] !== '\n') ? '\n' : '';
    const ins = pre + before + sel + after + '\n';
    ta.value = v.slice(0, s) + ins + v.slice(e);
    const pos = s + pre.length + before.length + sel.length;
    ta.focus(); ta.selectionStart = pos; ta.selectionEnd = pos; rnFire(ta);
  };

  // ════════════════════════════════════════════════════════════════════
  // UI language layer: the Rust UI renders Arabic; when English is selected
  // this pass translates text nodes & attributes in place (and keeps doing
  // so as Dioxus updates the DOM). Note content containers are never touched.
  // ════════════════════════════════════════════════════════════════════
  window.__rnLang = 'ar';
  const RN_AR = /[\u0600-\u06FF]/;
  const RN_DICT = {
    "الإشعارات وساعات الهدوء": "Notifications & quiet hours",
    "البيانات والإحصاءات": "Data & statistics",
    "الخزنة": "Vault",
    "المظهر والثيمات": "Appearance & themes",
    "النسخ الاحتياطي التلقائي": "Automatic backup",
    "الوضع الليلي": "Dark mode",
    "حجم الخط": "Font size",
    "حول التطبيق": "About",
    "خزنة مشفّرة": "Encrypted vault",
    "صور وفيديو": "Photos & video",
    "طريقة عرض الملاحظات": "Notes layout",
    "فتح سريع بالبصمة / قفل الهاتف": "Quick unlock with fingerprint / device lock",
    "لون التمييز": "Accent color",
    "محرر Markdown": "Markdown editor",
    "منبهات لكل ملاحظة": "Alarms for every note",
    "نسخ تلقائي صامت": "Silent auto backups",
    "15 ثيمات": "15 themes",
    "اللغة": "Language",
    "لغة الواجهة": "Interface language",
    "العربية": "Arabic",
    "الإنجليزية": "English",
    "لون مخصص": "Custom color",
    "إعادة التعيين": "Reset",
    "لون مخصص…": "Custom color…",
    "الواجهة بالعربية (RTL) مع دعم كامل للنصوص المختلطة.": "Arabic interface (RTL) with full mixed-text support.",
    "كل الثيمات تعمل بالوضع الفاتح والداكن.": "All themes work in both light and dark mode.",
    "أرجواني": "Magenta",
    "نيلي": "Indigo",
    "زمردي": "Emerald",
    "ليموني": "Lime",
    "معاينة حية": "Live preview",
    "تتحدث مباشرة أثناء الكتابة": "Updates live as you type",
    "10 دقائق": "10 minutes",
    "15 دقيقة": "15 minutes",
    "30 دقيقة": "30 minutes",
    "5 دقائق": "5 minutes",
    "آخر نسخة": "Last backup",
    "آخر يوم بالشهر": "Last day of month",
    "آخر يوم من كل شهر": "Last day of every month",
    "أبجدياً (أ – ي)": "Alphabetical (A – Z)",
    "أبريل": "April",
    "أغسطس": "August",
    "أكتوبر": "October",
    "ديسمبر": "December",
    "سبتمبر": "September",
    "فبراير": "February",
    "مارس": "March",
    "مايو": "May",
    "نوفمبر": "November",
    "يناير": "January",
    "يوليو": "July",
    "يونيو": "June",
    "الاثنين": "Monday",
    "الثلاثاء": "Tuesday",
    "الأربعاء": "Wednesday",
    "الخميس": "Thursday",
    "الجمعة": "Friday",
    "السبت": "Saturday",
    "الأحد": "Sunday",
    "اثنين": "Mon",
    "ثلاثاء": "Tue",
    "أربعاء": "Wed",
    "خميس": "Thu",
    "جمعة": "Fri",
    "سبت": "Sat",
    "أحد": "Sun",
    "ن": "M",
    "ث": "T",
    "ر": "W",
    "خ": "T",
    "ج": "F",
    "س": "S",
    "ح": "S",
    "أحمر": "Red",
    "أخضر": "Green",
    "أزرق": "Blue",
    "أزرق داكن": "Dark blue",
    "أصفر": "Yellow",
    "برتقالي": "Orange",
    "بنفسجي": "Purple",
    "بني": "Brown",
    "تركواز": "Teal",
    "رمادي": "Gray",
    "سماوي": "Sky blue",
    "صغير": "Small",
    "كهرماني": "Amber",
    "مرجاني": "Coral",
    "وردي": "Pink",
    "نعناعي": "Mint",
    "أبيض وأسود": "Black & white",
    "كيب الافتراضي": "Keep (default)",
    "الزجاج السائل": "Liquid Glass",
    "أوليد أسود": "OLED Black",
    "ورق دافئ": "Warm Paper",
    "موكا": "Mocha",
    "ساكورا": "Sakura",
    "غابة": "Forest",
    "نورد": "Nord",
    "نيون": "Neon",
    "الشفق القطبي": "Aurora",
    "الغروب": "Sunset",
    "مخطط هندسي": "Blueprint",
    "بنفسجي هادئ": "Lilac",
    "قرمزي": "Crimson",
    "أُخرجت الملاحظة من الخزنة": "Note moved out of the vault",
    "أدخل الرمز": "Enter the PIN",
    "أدخل رمز الخزنة (9 أرقام على الأقل) لعرض ملاحظات الخزنة داخل هذه النسخة.": "Enter the vault PIN (9+ digits) to view vault notes in this snapshot.",
    "أدخل رمز الخزنة لفتح ملاحظاتها.": "Enter the vault PIN to unlock its notes.",
    "أرشفة": "Archive",
    "أُرفق الوسيط بالملاحظة": "Media attached to the note",
    "أعد كتابة الرمز": "Re-enter the PIN",
    "أكبر": "Largest",
    "أُلغي الحفظ": "Save cancelled",
    "أمس": "Yesterday",
    "أنشئ رمز الخزنة أولاً": "Create the vault PIN first",
    "أنشئ ملاحظة هنا أو انقل ملاحظة موجودة إلى الخزنة من قائمة «⋮» الخاصة بها.": "Create a note here, or move an existing note into the vault from its ⋮ menu.",
    "أُنشئت الخزنة 🔐": "Vault created 🔐",
    "أُنشئت النسخة المستحقة الآن ✓": "Due backup created now ✓",
    "أهلاً بك في RustyNotes 🎉": "Welcome to RustyNotes 🎉",
    "أو أدخل الرمز": "or enter the PIN",
    "أُوقف الفتح بالبصمة": "Biometric unlock disabled",
    "أُوقف النسخ التلقائي": "Automatic backup disabled",
    "أيام الأسبوع": "Days of week",
    "أيام العمل": "Weekdays",
    "أيام العمل 8 ص": "Weekdays 8 AM",
    "إجمالي الحجم": "Total size",
    "إخراج من الخزنة": "Move out of vault",
    "إذن الإشعارات غير مفعّل": "Notification permission is off",
    "إرفاق": "Attach",
    "إرفاق وسائط": "Attach media",
    "إزالة من الملاحظة": "Remove from note",
    "إضافة": "Add",
    "إغلاق المعاينة": "Close preview",
    "إفراغ المهملات": "Empty trash",
    "إلغاء": "Cancel",
    "إلغاء الأرشفة": "Unarchive",
    "إلغاء التثبيت": "Unpin",
    "إنشاء الخزنة": "Create vault",
    "إنشاء النسخة المستحقة الآن": "Create the due backup now",
    "إنشاء نسخة الآن": "Back up now",
    "إيقاف": "Off",
    "ابحث داخل النسخة…": "Search inside snapshot…",
    "ابحث في الملاحظات…": "Search notes…",
    "ابدأ الاستخدام": "Get started",
    "ابدأ الكتابة وسيُحفظ تلقائياً": "Start typing — it saves automatically",
    "اختر الدورية والوقت. يعمل المنبّه في الخلفية بصمت تام دون أي إشعار أو إزعاج، ويمكنك تغيير ذلك لاحقاً من الإعدادات.": "Choose how often and when. The alarm runs silently in the background with no notification or interruption; you can change this later in Settings.",
    "اختر مكان الحفظ": "Choose where to save",
    "اختر مكان حفظ ملف MD": "Choose where to save the MD file",
    "اختر مكان حفظ ملف ZIP": "Choose where to save the ZIP file",
    "اختر مكان حفظ ملف النسخة": "Choose where to save the snapshot file",
    "اختر ملف ‎.rnotes‎": "Choose a .rnotes file",
    "اختر ملف Google Takeout ZIP": "Choose a Google Takeout ZIP file",
    "اختر ملفاً صوتياً من الجهاز": "Choose an audio file from the device",
    "اختيار صور أو فيديوهات من الجهاز": "Pick photos or videos from the device",
    "اختيار ملف صوتي": "Pick audio file",
    "استعادة": "Restore",
    "استعادة الملاحظة إلى خزنتي": "Restore note into my vault",
    "استعادة هذه الملاحظة فقط": "Restore this note only",
    "استُعيدت الملاحظة إلى ملاحظاتك الحالية ✓": "Note restored to your current notes ✓",
    "استيراد ملف نسخة": "Import snapshot file",
    "استيراد من Google Keep": "Import from Google Keep",
    "اسم القالب": "Template name",
    "اضغط + لإنشاء أول نسخة، أو فعّل النسخ التلقائي من الإعدادات.": "Tap + to create your first backup, or enable automatic backup in Settings.",
    "افتح أي ملاحظة واضغط أيقونة الجرس لضبط منبه خاص بها.": "Open any note and tap the bell icon to set its own alarm.",
    "افتح الخزنة أولاً": "Unlock the vault first",
    "افتح الخزنة في RustyNotes": "Unlock the vault in RustyNotes",
    "افتح خزنتك أولاً لاستعادة ملاحظة إليها": "Unlock your vault first to restore a note into it",
    "افتح قفل خزنة النسخة أولاً": "Unlock the snapshot vault first",
    "افتراضي": "Default",
    "افتراضية": "Default",
    "اقتباس": "Quote",
    "اكتب هنا… يدعم Markdown ‎# عنوان، **عريض**، `كود`، - [ ] مهمة": "Write here… supports Markdown: ## heading, **bold**, `code`, - [ ] task",
    "الآن": "now",
    "الأحدث إنشاءً": "Newest created",
    "الأحدث تعديلاً": "Recently updated",
    "الأرشيف": "Archive",
    "الأقدم إنشاءً": "Oldest created",
    "الأقدم تعديلاً": "Least recently updated",
    "الأيقونة (رمز تعبيري)": "Icon (emoji)",
    "الإعدادات": "Settings",
    "البصمة غير متاحة على هذا الجهاز — يبقى رمز التطبيق (9 أرقام فأكثر) هو الحماية.": "Biometrics are unavailable on this device — the app PIN (9+ digits) remains the protection.",
    "البصمة غير مدعومة على هذا الجهاز": "Biometrics are not supported on this device",
    "التاريخ": "Date",
    "التالي": "Next",
    "الترتيب": "Sort",
    "الترتيب والتصفية": "Sort & filter",
    "التصنيفات": "Labels",
    "التكرار": "Repeat",
    "التوقف عند إكمال كل عناصر قائمة التحقق": "Stop when every checklist item is completed",
    "الخزنة غير مهيأة": "Vault is not set up",
    "الخزنة فارغة": "The vault is empty",
    "الخزنة مقفلة": "Vault locked",
    "الخزنة مهيأة ومشفّرة (Argon2id + XChaCha20-Poly1305)": "Vault is set up and encrypted (Argon2id + XChaCha20-Poly1305)",
    "الخطوة 2 من 2": "Step 2 of 2",
    "الدورية": "Frequency",
    "الرمز الجديد (9+ أرقام)": "New PIN (9+ digits)",
    "الرمز الحالي": "Current PIN",
    "الرمز الحالي غير صحيح": "Current PIN is incorrect",
    "الرمزان الجديدان غير متطابقين": "The new PINs do not match",
    "السماح بالإشعارات": "Allow notifications",
    "الشهر": "Month",
    "الشهر / اليوم": "Month / day",
    "العنوان": "Title",
    "العنوان المبدئي (يمكن استخدام {{التاريخ}})": "Initial title (you can use {{التاريخ}})",
    "اللون": "Color",
    "الليلة 9 م": "Tonight 9 PM",
    "المزيد": "More",
    "المستودع على GitHub": "Repository on GitHub",
    "الملاحظات": "Notes",
    "الملاحظة غير موجودة في هذه النسخة": "Note not found in this snapshot",
    "الملاحظة غير موجودة في هذه النسخة.": "Note not found in this snapshot.",
    "الملف ليس نسخة احتياطية صالحة": "Not a valid backup file",
    "المهملات": "Trash",
    "المهملات فارغة": "Trash is empty",
    "النسخ": "Backups",
    "النسخ الاحتياطي": "Backup",
    "النسخ التلقائي متوقف": "Auto backup is off",
    "النسخ محلية على جهازك. يمكنك تصدير أي نسخة كملف واحد ونقلها لأي هاتف فيه RustyNotes.": "Backups are local on your device. You can export any snapshot as one file and move it to any phone with RustyNotes.",
    "النسخة الاحتياطية التلقائية": "Automatic backup",
    "النسخة القادمة": "Next backup",
    "النسخة الكاملة (بدون فيديو — الأخف)": "Full snapshot (no video — smallest)",
    "النسخة الكاملة مع كل الوسائط (بما فيها الفيديو)": "Full snapshot with all media (including video)",
    "الوقت": "Time",
    "الوقت المحدد في الماضي — اختر وقتاً قادماً": "The chosen time is in the past — pick a future time",
    "اليوم": "Today",
    "بدون": "None",
    "بطاقات معاينة الروابط والوسائط": "Link & media preview cards",
    "بعد 10 دقائق": "In 10 minutes",
    "بعد ساعة": "In 1 hour",
    "بلوك كود": "Code block",
    "بها وسائط": "With media",
    "تأكيد الاستعادة": "Confirm restore",
    "تأكيد الحذف": "Confirm delete",
    "تأكيد الحذف النهائي": "Confirm permanent delete",
    "تأكيد الرمز": "Confirm PIN",
    "تأكيد الرمز الجديد": "Confirm new PIN",
    "تبديل طريقة العرض": "Switch layout",
    "تثبيت": "Pin",
    "تحرير": "Edit",
    "تُحفظ الصور والفيديوهات بأصلها الكامل دون إعادة ضغط، وتبقى مرتبطة بالملاحظة.": "Photos and videos are stored at original quality without recompression and stay linked to the note.",
    "تحقق": "Checklist",
    "ترتيب وتصفية": "Sort & filter",
    "تسطير": "Strikethrough",
    "تشغيل النسخ التلقائي (بمنبّه صامت في الخلفية)": "Enable automatic backup (silent background alarm)",
    "تصدير MD مع الوسائط": "Export MD + media",
    "تصدير MD مع الوسائط (ZIP)": "Export MD + media (ZIP)",
    "تصدير كملف Markdown (.md)": "Export as Markdown (.md)",
    "تصدير كملف MD": "Export as MD",
    "تصدير نسخة كاملة": "Export full snapshot",
    "تصفية حسب التصنيف": "Filter by label",
    "تصفية حسب النوع": "Filter by type",
    "تصنيف": "Label",
    "تصنيف جديد…": "New label…",
    "تصنيفات": "Labels",
    "تطبيق ملاحظات خاص يعمل دون إنترنت، مكتوب بلغة Rust 100% (Dioxus + redb)، مفتوح المصدر بالكامل تحت رخصة GPL-3.0.": "A private offline notes app written 100% in Rust (Dioxus + redb), fully open source under GPL-3.0.",
    "تعديل": "Edit",
    "تعديل الجدول": "Edit schedule",
    "تعديل القالب": "Edit template",
    "تعذّر إنشاء النسخة الاحتياطية": "Could not create the backup",
    "تعذّر استيراد الملف — تأكد أنه ملف Takeout ZIP": "Import failed — make sure it is a Takeout ZIP file",
    "تعذّر النقل إلى الخزنة": "Could not move to the vault",
    "تعذّر حفظ الخزنة": "Could not save the vault",
    "تعذّر حفظ الملاحظة": "Could not save the note",
    "تعذّر قراءة الملف": "Could not read the file",
    "تعذّر قراءة ملف النسخة": "Could not read the snapshot file",
    "تغيير رمز الخزنة": "Change vault PIN",
    "تلقائي": "System",
    "تم": "Done",
    "تم إفراغ المهملات": "Trash emptied",
    "تم تصدير الملاحظة ✓": "Note exported ✓",
    "تم تصدير النسخة الكاملة ✓": "Full snapshot exported ✓",
    "تم تغيير رمز الخزنة ✓": "Vault PIN changed ✓",
    "تم حذف النسخة": "Backup deleted",
    "تم حفظ القالب": "Template saved",
    "تم حفظ المنبه": "Alarm saved",
    "تم نسخ الكود ✓": "Code copied ✓",
    "تم نسخ الملاحظة": "Note duplicated",
    "تمت الاستعادة بنجاح ✓ (نسخة الأمان محفوظة بالنسخ)": "Restored successfully ✓ (a safety snapshot was kept)",
    "تنبيه مسبق": "Pre-alert",
    "تنبيه مهم: لا يوجد «نسيت الرمز». إن نسيته فلن تتمكن من فتح الخزنة نهائياً — ولا حتى من النسخ الاحتياطية. احفظ رمزك في مكان آمن.": "Important: there is no “forgot PIN”. If you lose it, the vault can never be opened again — not even from backups. Keep your PIN somewhere safe.",
    "جاهز": "Built-in",
    "جدول": "Table",
    "حجم البطاقات": "Card size",
    "حذف القالب": "Delete template",
    "حذف المنبه": "Delete alarm",
    "حذف النسخة": "Delete backup",
    "حذف نهائي": "Delete forever",
    "حُذفت الملاحظة": "Note deleted",
    "حُذفت الملاحظة من الخزنة": "Note removed from the vault",
    "حفظ الرمز الجديد": "Save new PIN",
    "حفظ القالب": "Save template",
    "حفظ المنبه": "Save alarm",
    "حفظ كقالب": "Save as template",
    "خزنة RustyNotes": "RustyNotes Vault",
    "خزنة هذه النسخة مقفلة": "This snapshot's vault is locked",
    "خفيف": "Light",
    "خيارات": "Options",
    "خيارات الخزنة": "Vault options",
    "خيارات الملاحظة": "Note options",
    "خيارات ذكية": "Smart options",
    "داكن": "Dark",
    "دفتر": "Notebook",
    "دقيقة": "minute",
    "رابط": "Link",
    "رجوع": "Back",
    "رجوع إلى القائمة": "Back to list",
    "رخصة GPL-3.0": "GPL-3.0 license",
    "رمز الخزنة": "Vault PIN",
    "رمز الخزنة غير صحيح": "Incorrect vault PIN",
    "رمز غير صحيح": "Incorrect PIN",
    "ساعات الهدوء (تنبيهات صامتة)": "Quiet hours (silent alerts)",
    "ساعات الهدوء مفعّلة: سيصل التنبيه صامتاً خلال ساعات الهدوء.": "Quiet hours are on: alerts arrive silently during those hours.",
    "ساعة": "hour",
    "ستُستبدل كل ملاحظاتك الحالية بمحتوى هذه النسخة. سنأخذ نسخة أمان من وضعك الحالي أولاً.": "All your current notes will be replaced with this snapshot. A safety backup of your current state will be taken first.",
    "سجّل «حفظ باسم» ثم اختر مكاناً (الملفات، Google Drive، أي تطبيق…). الملف الناتج مستقل تماماً ويمكن فتحه على أي هاتف فيه RustyNotes.": "Use “Save as” and pick a location (Files, Google Drive, any app…). The resulting file is fully self-contained and opens on any phone with RustyNotes.",
    "سنة": "year",
    "سنوي": "Yearly",
    "سنوياً": "Yearly",
    "سيُستخدم الملف الصوتي المحلي الذي اخترته لهذا المنبه.": "The local audio file you picked will be used for this alarm.",
    "شبكة": "Grid",
    "شهر": "month",
    "شهري": "Monthly",
    "شهرياً": "Monthly",
    "صامت": "Silent",
    "صورة": "Image",
    "صيغة غير مدعومة أو ملف تالف": "Unsupported format or corrupted file",
    "طرق": "Knock",
    "عدد الأعمدة": "Columns",
    "عدد الأعمدة (الشبكة)": "Columns (grid)",
    "عدد النسخ": "Backups",
    "عرض الوقت النسبي (قبل 5 دقائق)": "Show relative times (5 minutes ago)",
    "عريض": "Bold",
    "عليه منبه": "Has alarm",
    "عنوان": "Heading",
    "عنوان الملاحظة": "Note title",
    "عنوان مختصر للمنبه (اختياري) — مثال: اتصل بأحمد": "Short alarm caption (optional) — e.g. Call Ahmed",
    "غداً 8 ص": "Tomorrow 8 AM",
    "غير مجدولة": "Not scheduled",
    "فاتح": "Light",
    "فاصل": "Divider",
    "فتح الخزنة": "Open vault",
    "فتح بالبصمة / قفل الهاتف": "Unlock with fingerprint / device lock",
    "فتح خزنة النسخة": "Unlock snapshot vault",
    "فتح ملف نسخة (.rnotes)": "Open snapshot file (.rnotes)",
    "فُتحت النسخة — تصفّحها أو استعدها": "Snapshot opened — browse or restore it",
    "فُعّل الفتح بالبصمة — عند عدم التعرف سيُطلب الرمز": "Biometric unlock enabled — the PIN is requested if it fails",
    "فُعّل النسخ التلقائي ✓": "Automatic backup enabled ✓",
    "فعّله من الإعدادات لإنشاء نسخ دورية تلقائية": "Enable it in Settings to create automatic periodic backups",
    "في المهملات": "In trash",
    "فيديو": "Video",
    "فيه رابط": "Has link",
    "فيه صور": "Has images",
    "فيه فيديو": "Has video",
    "فيه وسائط": "Has media",
    "قائمة": "List",
    "قائمة تحقق": "Checklist",
    "قالب جديد": "New template",
    "قالبي": "My template",
    "قبل 15 دقيقة": "15 minutes before",
    "قبل 30 دقيقة": "30 minutes before",
    "قبل 5 دقائق": "5 minutes before",
    "قبل ساعة": "1 hour before",
    "قريباً": "Upcoming",
    "قفل الخزنة": "Lock vault",
    "قُفلت الخزنة 🔒": "Vault locked 🔒",
    "قلب": "Heartbeat",
    "قوالب الملاحظات": "Note templates",
    "قوي": "Strong",
    "كبير": "Large",
    "كل": "Every",
    "كل 10 دقائق": "Every 10 minutes",
    "كل 15 دقيقة": "Every 15 minutes",
    "كل 30 دقيقة": "Every 30 minutes",
    "كل 5 دقائق": "Every 5 minutes",
    "كل دقيقة": "Every minute",
    "كل ساعة": "Every hour",
    "كل فترة": "Interval",
    "كل ما تكتبه يبقى على جهازك، خاصاً وآمناً.": "Everything you write stays on your device — private and secure.",
    "كل نسخة ملف ‎.rnotes‎ مستقل يحتوي كل ملاحظاتك (وخزنتك مشفّرة). الوسائط تُحفظ مرة واحدة فقط، وزر «تصدير نسخة كاملة» يجمعها في ملف واحد للنقل لأي جهاز.": "Each backup is a self-contained .rnotes file with all your notes (and your vault, encrypted). Media is stored once; “Export full snapshot” bundles it into one file for moving to another device.",
    "كلمة": "Words",
    "كله": "All",
    "كود": "Code",
    "لا توجد تصنيفات بعد. أضف تصنيفاً أو اكتب #وسم داخل الملاحظة.": "No labels yet. Add one here or type a #tag inside a note.",
    "لا توجد ملاحظات": "No notes",
    "لا توجد ملاحظات بعد — اضغط + لإنشاء أول ملاحظة": "No notes yet — tap + to create your first note",
    "لا توجد ملاحظات في هذا القسم": "No notes in this section",
    "لا توجد ملاحظات مؤرشفة": "No archived notes",
    "لا توجد منبهات قادمة": "No upcoming alarms",
    "لا توجد نتائج مطابقة": "No matching results",
    "لا توجد نسخ احتياطية بعد": "No backups yet",
    "لا توجد نسخة مفتوحة": "No snapshot is open",
    "لا يتجاوز التطبيق الوضع الصامت إلا إذا سمحت له بذلك من إعدادات النظام.": "The app only overrides silent mode if you allow it in system settings.",
    "لا يمكن استعادة الرمز — هذه هي حماية الخزنة. إن نسيته فقدت محتوى الخزنة نهائياً.": "The PIN cannot be recovered — that is the vault's protection. If you forget it, the vault contents are lost forever.",
    "لا يوجد محتوى للمعاينة بعد.": "Nothing to preview yet.",
    "لا يوجد نص.": "No text.",
    "لاحقاً (إيقاف)": "Later (off)",
    "لاستعادة ملاحظة من خزنة النسخة: افتح خزنتك الحالية أولاً (قسم الخزنة) ثم عد إلى هنا.": "To restore a note from the snapshot vault: unlock your current vault first (Vault tab), then come back.",
    "لم تتم بعد": "Not yet",
    "لم تُنشئ الخزنة بعد": "Vault not created yet",
    "لم يُحفظ": "Unsaved",
    "لن تظهر إشعارات المنبهات بدون إذن الإشعارات": "Alarm notifications will not appear without notification permission",
    "لون": "Color",
    "لون البطاقة": "Card color",
    "مؤرشفة": "Archived",
    "مائل": "Italic",
    "متوسط": "Medium",
    "متى نأخذ نسخة احتياطية تلقائية؟": "When should automatic backups run?",
    "مثال: ملخص كتاب": "e.g. Book summary",
    "محتوى الخزنة تالف": "Vault content is corrupted",
    "محتوى القالب (Markdown)": "Template content (Markdown)",
    "محفوظ ✓": "Saved ✓",
    "مدة الغفوة": "Snooze duration",
    "مرة واحدة": "Once",
    "مرحباً بك في RustyNotes": "Welcome to RustyNotes",
    "مريح": "Comfortable",
    "مسح التصفية": "Clear filters",
    "مشاركة النص": "Share text",
    "مضغوط": "Compact",
    "معاينة": "Preview",
    "معاينة للقراءة فقط": "Read-only preview",
    "معرض": "Gallery",
    "ملاحظاتك الحسّاسة تُشفَّر على جهازك (Argon2id + XChaCha20-Poly1305) ولا يفتحها إلا رمزك السري.": "Your sensitive notes are encrypted on your device (Argon2id + XChaCha20-Poly1305) and only your PIN unlocks them.",
    "ملاحظاتك كلها على جهازك: محرر غني بحماية للكود، خزنة مشفّرة، منبهات ذكية، ونسخ احتياطي تلقائي — بدون إنترنت وبدون حسابات.": "All your notes stay on your device: a rich editor with code protection, an encrypted vault, smart alarms and automatic backups — no internet, no accounts.",
    "ملاحظة": "Note",
    "ملاحظة بدون عنوان": "Untitled note",
    "ملاحظة جديدة": "New note",
    "ملاحظة جديدة في الخزنة": "New note in the vault",
    "ملاحظة فارغة": "Blank note",
    "ملاحظة في الخزنة 🔒": "Vault note 🔒",
    "ملاحظة نشطة": "Active notes",
    "ملف النسخة غير صالح": "Invalid snapshot file",
    "ملف تالف أو غير معروف": "Corrupted or unknown file",
    "من / إلى": "From / to",
    "من كل شهر (يُضبط لآخر يوم في الأشهر الأقصر)": "of each month (clamped in shorter months)",
    "منبه الملاحظة": "Note alarm",
    "منبّه الملاحظة": "Note alarm",
    "منبه نشط": "Active alarms",
    "منبهات ملاحظاتك ونشاط النسخ الاحتياطي القادم.": "Your note alarms and the next automatic backup.",
    "نبض": "Pulse",
    "نسخ الملاحظة": "Duplicate note",
    "نسخة مستوردة": "Imported snapshot",
    "نسيت الرمز؟": "Forgot PIN?",
    "نص": "Plain text",
    "نغمة": "Ringtone",
    "نغمة التنبيه": "Alarm sound",
    "نغمة الجهاز الافتراضية": "Device default sound",
    "نقل إلى الخزنة": "Move to vault",
    "نقل إلى المهملات": "Move to trash",
    "نُقلت إلى المهملات": "Moved to trash",
    "نُقلت الملاحظة إلى الخزنة 🔐": "Note moved to the vault 🔐",
    "نُقلت الملاحظة إلى المهملات": "Note moved to trash",
    "نمط الاهتزاز": "Vibration pattern",
    "هذه الملاحظة داخل الخزنة المشفّرة — تُحفظ مشفّرة في النسخ الاحتياطية.": "This note lives in the encrypted vault — saved encrypted in backups.",
    "هذه الملاحظة داخل الخزنة: ستُشفَّر الوسائط المرفقة وتُضمَّن مشفّرة في النسخ الاحتياطية.": "This note is in the vault: attached media is encrypted and included encrypted in backups.",
    "هذه النسخة لا تحتوي خزنة": "This snapshot has no vault",
    "وسائط": "Media",
    "وضع المعاينة للقراءة فقط": "Preview mode is read-only",
    "وضع المنبه: يرن حتى الإيقاف": "Alarm mode: ring until stopped",
    "وقت النسخ": "Backup time",
    "يجب أن يتكون الرمز الجديد من 9 أرقام على الأقل": "The new PIN must be at least 9 digits",
    "يجب أن يتكون الرمز من 9 أرقام على الأقل": "The PIN must be at least 9 digits",
    "يحفظ…": "Saving…",
    "يعمل على أندرويد 7.0 (API 24) فأحدث الإصدارات. بدون تتبّع، بدون حسابات، بدون سحابة.": "Runs on Android 7.0 (API 24) and up to the latest releases. No tracking, no accounts, no cloud.",
    "يوتيوب": "YouTube",
    "يوم": "day",
    "يوم الأسبوع": "Day of week",
    "يوم الشهر": "Day of month",
    "يوم الشهر (1–31)": "Day of month (1–31)",
    "يوم من الشهر": "Day of month",
    "يومي": "Daily",
    "يومياً": "Daily",
    "يومياً 8 ص": "Daily 8 AM"
  };
  const RN_RULES = [
    [/^(\\d{1,2}:\\d{2})\\s*م$/, "$1 PM"],
    [/^(\\d{1,2}:\\d{2})\\s*ص$/, "$1 AM"],
    [/^اليوم (\\d{1,2}:\\d{2} (?:AM|PM))$/, "Today $1"],
    [/^غداً (\\d{1,2}:\\d{2} (?:AM|PM))$/, "Tomorrow $1"],
    [/^(\\d{1,2}) (\\S+) (\\d{4})، (\\d{1,2}:\\d{2} (?:AM|PM))$/, "$1 $2 $3, $4"],
    [/^قبل (\\d+) دقيقة$/, "$1 min ago"],
    [/^قبل (\\d+) ساعة$/, "$1 h ago"],
    [/^قبل (\\d+) أيام$/, "$1 days ago"],
    [/^بعد (\\d+) دقيقة$/, "in $1 min"],
    [/^بعد (\\d+) ساعة و(\\d+) دقيقة$/, "in $1 h $2 min"],
    [/^بعد (\\d+) ساعة$/, "in $1 h"],
    [/^بعد (\\d+) يوم$/, "in $1 days"],
    [/^بعد (\\d+) شهر$/, "in $1 months"],
    [/^بعد (\\d+) سنة$/, "in $1 years"],
    [/^\\+(\\d+) عناصر أخرى$/, "+$1 more items"],
    [/^(\\d+) ملاحظة$/, "$1 notes"],
    [/^(\\d+) تصنيفات$/, "$1 labels"],
    [/^(\\d+) نسخة احتياطية محلية$/, "$1 local backups"],
    [/^إدارة النسخ \\((.+)\\)$/, "Manage backups ($1)"],
    [/^تم إنشاء نسخة يدوية \\((.+)\\)$/, "Manual backup created ($1)"],
    [/^تم استيراد (\\d+) ملاحظة \\((\\d+) وسائط\\) من Google Keep$/, "Imported $1 notes ($2 media) from Google Keep"],
    [/^تم استيراد (\\d+) ملاحظة$/, "Imported $1 notes"],
    [/^النسخ التلقائي: يومي$/, "Auto backup: Daily"],
    [/^النسخ التلقائي: أسبوعي$/, "Auto backup: Weekly"],
    [/^النسخ التلقائي: شهري$/, "Auto backup: Monthly"],
    [/^النسخ التلقائي: سنوي$/, "Auto backup: Yearly"],
    [/^النسخ التلقائي: إيقاف$/, "Auto backup: Off"],
    [/^(\\d+) رقماً$/, "$1 digits"],
    [/^رمز خاطئ — انتظر (\\d+) ثانية$/, "Wrong PIN — wait $1 seconds"],
    [/^محاولات كثيرة خاطئة — انتظر (\\d+) ثانية$/, "Too many attempts — wait $1 seconds"],
    [/^أول تنبيه: (.+) \\((.+)\\)$/, "First alert: $1 ($2)"],
    [/^إعادة التنبيه كل (\\d+) دقيقة حتى التأكيد$/, "Re-alert every $1 minutes until acknowledged"],
    [/^كل (\\d+) دقيقة$/, "Every $1 minutes"],
    [/^كل (\\d+) ساعة$/, "Every $1 hours"],
    [/^كل (\\d+) يوم$/, "Every $1 days"],
    [/^كل (\\d+) أسبوع$/, "Every $1 weeks"],
    [/^كل (\\d+) شهر$/, "Every $1 months"],
    [/^كل (\\d+) سنة$/, "Every $1 years"],
    [/^يوم (\\d+) من كل شهر$/, "Day $1 of each month"],
    [/^سنوياً في (\\d+)\\/(\\d+)$/, "Yearly on $2/$1"],
    [/^كل يوم (?:ال)?(اثنين|ثلاثاء|أربعاء|خميس|جمعة|سبت|أحد)(?:، (?:ال)?(اثنين|ثلاثاء|أربعاء|خميس|جمعة|سبت|أحد))?.*$/, "Weekly on selected days"],
    [/^تُحذف الملاحظات في المهملات نهائياً تلقائياً بعد (\\d+) يوماً\\.$/, "Trashed notes are permanently deleted automatically after $1 days."],
    [/^الترتيب: (.+)$/, "Sort: $1"],
    [/^(\\(\\d+\\) )?.*$/i, null]
  ];
  RN_RULES.pop();
  const RN_MONTHS = { "يناير": "January", "فبراير": "February", "مارس": "March", "أبريل": "April", "مايو": "May", "يونيو": "June", "يوليو": "July", "أغسطس": "August", "سبتمبر": "September", "أكتوبر": "October", "نوفمبر": "November", "ديسمبر": "December" };

  function rnTranslate(raw) {
    if (!raw || !RN_AR.test(raw)) { return raw; }
    const m = raw.match(/^(\\s*)([\\s\\S]*?)(\\s*)$/);
    const lead = m[1], core = m[2], trail = m[3];
    let out = RN_DICT[core];
    if (out === undefined) {
      out = core;
      for (const [re, rep] of RN_RULES) {
        if (re.test(out)) { out = out.replace(re, rep); }
      }
      for (const k in RN_MONTHS) {
        if (out.indexOf(k) !== -1) { out = out.split(k).join(RN_MONTHS[k]); }
      }
      // General trailing time conversion for compound strings.
      out = out.replace(/(\\d{1,2}:\\d{2})\\s*م(?![\\u0600-\\u06FF])/g, "$1 PM").replace(/(\\d{1,2}:\\d{2})\\s*ص(?![\\u0600-\\u06FF])/g, "$1 AM");
    }
    return lead + out + trail;
  }

  const RN_SKIP = '.md, .card-title, .card-excerpt, .card-title *, .tpl-name, .about-name, .preview-note-title, .preview-title, textarea, .search-input, .editor-title, script, style';
  const RN_ATTRS = ['placeholder', 'title', 'aria-label'];
  let rnTranslating = false;
  let rnObserver = null;
  let rnScheduled = false;

  function rnTranslateTree(root) {
    if (window.__rnLang !== 'en' || rnTranslating || !root) { return; }
    rnTranslating = true;
    try {
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
        acceptNode(node) {
          const el = node.parentElement;
          if (!el) { return NodeFilter.FILTER_REJECT; }
          if (el.closest(RN_SKIP)) { return NodeFilter.FILTER_REJECT; }
          return NodeFilter.FILTER_ACCEPT;
        }
      });
      let n;
      while ((n = walker.nextNode())) {
        const v = n.nodeValue;
        if (v && RN_AR.test(v)) {
          const t = rnTranslate(v);
          if (t !== v) { n.nodeValue = t; }
        }
      }
      // Placeholder card titles ("Untitled note" / "Media") are app text.
      root.querySelectorAll('.card-title').forEach((el) => {
        const tx = (el.textContent || '').trim();
        if (tx === 'ملاحظة بدون عنوان') { el.textContent = 'Untitled note'; }
        else if (tx === 'وسائط') { el.textContent = 'Media'; }
      });
      root.querySelectorAll('[placeholder],[title],[aria-label]').forEach((el) => {
        if (el.closest && el.closest(RN_SKIP) && el.tagName !== 'TEXTAREA') { return; }
        for (const a of RN_ATTRS) {
          const v = el.getAttribute(a);
          if (v && RN_AR.test(v)) {
            const t = rnTranslate(v);
            if (t !== v) { el.setAttribute(a, t); }
          }
        }
      });
    } catch (e) {}
    rnTranslating = false;
  }

  function rnScheduleTranslate() {
    if (window.__rnLang !== 'en' || rnScheduled) { return; }
    rnScheduled = true;
    setTimeout(() => {
      rnScheduled = false;
      if (window.__rnLang === 'en') {
        rnTranslating = true;
        const root = document.querySelector('.app') || document.body;
        rnTranslating = false;
        rnTranslateTree(root);
      }
    }, 20);
  }

  window.rnSetLang = function (lang) {
    window.__rnLang = lang === 'en' ? 'en' : 'ar';
    try {
      document.documentElement.lang = window.__rnLang;
      document.documentElement.dir = window.__rnLang === 'en' ? 'ltr' : 'rtl';
    } catch (e) {}
    if (window.__rnLang === 'en') {
      if (!rnObserver) {
        rnObserver = new MutationObserver(() => rnScheduleTranslate());
        rnObserver.observe(document.body, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['placeholder', 'title', 'aria-label'] });
      }
      rnScheduleTranslate();
    } else if (rnObserver) {
      rnObserver.disconnect();
      rnObserver = null;
    }
    rnPositionIndicators();
  };

  // Pick up the current language as soon as the app root exists (covers the
  // case where the language was already English at startup).
  let rnInitTries = 0;
  const rnInitLang = () => {
    const el = document.querySelector('.app');
    if (el) {
      window.rnSetLang(el.getAttribute('data-lang') || 'ar');
    } else if (rnInitTries++ < 60) {
      setTimeout(rnInitLang, 100);
    }
  };
  rnInitLang();

  // ════════════════════════════════════════════════════════════════════
  // Sliding active indicators for the bottom navigation and scope pills.
  // ════════════════════════════════════════════════════════════════════
  function rnEnsureIndicator(container, cls) {
    let ind = null;
    for (const c of container.children) {
      if (c.classList && c.classList.contains(cls)) { ind = c; break; }
    }
    if (!ind) {
      ind = document.createElement('span');
      ind.className = cls;
      ind.setAttribute('aria-hidden', 'true');
      container.insertBefore(ind, container.firstChild);
    }
    return ind;
  }

  function rnMoveIndicator(container, cls, activeSel) {
    const active = container.querySelector(activeSel);
    if (!active) { return; }
    const ind = rnEnsureIndicator(container, cls);
    const cr = container.getBoundingClientRect();
    const ar = active.getBoundingClientRect();
    if (ar.width === 0) { return; }
    const x = ar.left - cr.left - (container.clientLeft || 0);
    const y = ar.top - cr.top - (container.clientTop || 0);
    if (!ind.dataset.placed) {
      ind.style.transition = 'none';
      ind.style.transform = 'translate(' + x + 'px,' + y + 'px)';
      ind.style.width = ar.width + 'px';
      ind.style.height = ar.height + 'px';
      ind.style.opacity = '1';
      void ind.offsetWidth;
      ind.style.transition = '';
      ind.dataset.placed = '1';
      return;
    }
    ind.style.transform = 'translate(' + x + 'px,' + y + 'px)';
    ind.style.width = ar.width + 'px';
    ind.style.height = ar.height + 'px';
    ind.style.opacity = '1';
  }

  function rnPositionIndicators() {
    try {
      document.querySelectorAll('.bottom-nav').forEach((c) => rnMoveIndicator(c, 'nav-indicator', '.nav-tab.active'));
      document.querySelectorAll('.scope-tabs').forEach((c) => rnMoveIndicator(c, 'scope-indicator', '.scope-pill.active'));
    } catch (e) {}
  }
  let rnIndScheduled = false;
  function rnScheduleIndicators() {
    if (rnIndScheduled) { return; }
    rnIndScheduled = true;
    setTimeout(() => { rnIndScheduled = false; rnPositionIndicators(); }, 35);
  }
  try {
    new MutationObserver(() => rnScheduleIndicators()).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] });
  } catch (e) {}
  window.addEventListener('resize', () => rnScheduleIndicators());
  setTimeout(rnPositionIndicators, 400);

  // Deliver queued messages to Rust.
  (async () => {
    for (;;) {
      while (q.length) { dioxus.send(q.shift()); }
      await new Promise((resolve) => {
        if (q.length) { resolve(); return; }
        wake = resolve;
      });
    }
  })();
})();
"#;

#[component]
fn Root() -> Element {
    let mut app = use_context_provider(App::new);

    // Boot once: load data, purge expired trash, catch-up backups.
    use_future(move || async move {
        state::boot(app);
    });

    // Ticker + native event pump (~3 times per second).
    use_future(move || async move {
        loop {
            let res = document::eval("await new Promise(r => setTimeout(r, 320)); return 1;").await;
            if res.is_err() {
                // The page may not be ready yet; retry shortly.
                continue;
            }
            state::process_events(app);
            app.tick.set(app.tick().wrapping_add(1));
        }
    });

    // DOM event bridge.
    use_future(move || async move {
        let mut eval = document::eval(BRIDGE_JS);
        loop {
            match eval.recv::<serde_json::Value>().await {
                Ok(v) => handle_dom_event(app, v),
                Err(_) => break,
            }
        }
    });

    let settings = app.settings();
    let system_dark = app.system_dark();
    let dark = ui::effective_dark(&settings, system_dark);
    let theme = settings.theme.key();
    let mode = if dark { "dark" } else { "light" };
    let font = match settings.font_size {
        rnotes_core::settings::FontSize::Small => "sm",
        rnotes_core::settings::FontSize::Medium => "md",
        rnotes_core::settings::FontSize::Large => "lg",
        rnotes_core::settings::FontSize::XLarge => "xl",
    };
    let locale = settings.locale.clone();
    let is_en = locale == "en";
    let dir = if is_en { "ltr" } else { "rtl" };
    let lang_attr = if is_en { "en" } else { "ar" };
    let accent_style = ui::accent_style(&settings.accent);
    let app_key = locale.clone();
    let screen = app.screen();
    let editor_open = app.editor().is_some();
    let preview_open = app.preview().is_some();
    let sheet = app.sheet();
    let lightbox_src = app.lightbox();
    let onboarding = !settings.onboarding_done;
    let toast_msg = app.toast().map(|(m, _)| m);
    let show_toast = toast_msg.is_some();
    let toast_text = toast_msg.unwrap_or_default();
    let show_nav = !onboarding && !editor_open && !preview_open;
    let template_edit_open = app.template_edit().is_some();

    // Back button policy: exit the app only from the Home root.
    platform::set_at_root(state::is_at_root(app));

    // Keep the JavaScript language layer in sync (English translation pass +
    // LTR direction). Runs on mount and whenever the locale changes.
    use_effect(move || {
        let loc = app.settings.read().locale.clone();
        let js_loc = if loc == "en" { "en" } else { "ar" };
        let js = format!("window.rnSetLang ? window.rnSetLang('{js_loc}') : null;");
        spawn(async move {
            let _ = document::eval(&js).await;
        });
    });

    rsx! {
        document::Title { "RustyNotes" }
        document::Meta { name: "theme-color", content: "#0b0f14" }
        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" }
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        document::Link { rel: "stylesheet", href: APP_CSS }

        div {
            class: "app",
            "data-theme": "{theme}",
            "data-mode": "{mode}",
            "data-font": "{font}",
            "data-lang": "{lang_attr}",
            dir: "{dir}",
            lang: "{lang_attr}",
            style: "{accent_style}",

            div { class: "app-bg" }
            div { class: "app-shell", key: "{app_key}",
                {screen_view(screen, onboarding, editor_open, preview_open)}
                if show_nav {
                    BottomNav { active: screen }
                }
            }

            if onboarding {
                ui::settings::OnboardingOverlay {}
            }
            if editor_open {
                ui::editor::EditorOverlay {}
            }
            if preview_open {
                ui::backups::PreviewOverlay {}
            }
            {sheet_view(sheet)}
            if template_edit_open {
                ui::sheets::TemplateEditSheet {}
            }
            if let Some(src) = lightbox_src {
                Lightbox { src }
            }
            if show_toast {
                div { class: "toast", "{toast_text}" }
            }
        }
    }
}

fn screen_view(screen: Screen, onboarding: bool, editor_open: bool, preview_open: bool) -> Element {
    if onboarding {
        return rsx! {};
    }
    // When an overlay is open we keep rendering the current screen underneath.
    let _ = (editor_open, preview_open);
    match screen {
        Screen::Home => rsx! { ui::home::HomeView {} },
        Screen::Upcoming => rsx! { ui::home::UpcomingView {} },
        Screen::Backups => rsx! { ui::backups::BackupsView {} },
        Screen::Vault => rsx! { ui::vault::VaultView {} },
        Screen::Settings => rsx! { ui::settings::SettingsView {} },
    }
}

fn sheet_view(sheet: Sheet) -> Element {
    match sheet {
        Sheet::None => rsx! {},
        Sheet::Colors => rsx! { ui::sheets::ColorsSheet {} },
        Sheet::Labels => rsx! { ui::sheets::LabelsSheet {} },
        Sheet::Alarm => rsx! { ui::editor::AlarmSheet {} },
        Sheet::Templates => rsx! { ui::sheets::TemplatesSheet {} },
        Sheet::SortFilter => rsx! { ui::sheets::SortFilterSheet {} },
        Sheet::Attachments => rsx! { ui::editor::AttachmentsSheet {} },
        Sheet::ExportNote => rsx! { ui::editor::EditorMenuSheet {} },
        Sheet::BackupExport => rsx! { ui::backups::BackupExportSheet {} },
        Sheet::NoteActions => rsx! { ui::sheets::NoteActionsSheet {} },
        Sheet::VaultMenu => rsx! {},
    }
}

#[component]
fn BottomNav(active: Screen) -> Element {
    let mut app = use_context::<App>();
    let tabs: [(Screen, &'static str, &'static str); 5] = [
        (Screen::Home, "notebook", "الملاحظات"),
        (Screen::Upcoming, "clock", "قريباً"),
        (Screen::Backups, "save", "النسخ"),
        (Screen::Vault, "shield", "الخزنة"),
        (Screen::Settings, "settings", "الإعدادات"),
    ];
    rsx! {
        nav { class: "bottom-nav",
            for (tab, icon, label) in tabs.iter() {
                NavTab { key: "{label}", tab: *tab, icon: *icon, label: *label, active: active == *tab }
            }
        }
    }
}

#[component]
fn NavTab(tab: Screen, icon: &'static str, label: &'static str, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "nav-tab active" } else { "nav-tab" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                // Leaving a screen closes transient sheets.
                app.sheet.set(Sheet::None);
                app.screen.set(tab);
                if tab == Screen::Backups {
                    state::refresh_backups(app);
                }
                if tab == Screen::Upcoming {
                    state::refresh_upcoming(app);
                }
            },
            Icon { name: icon, size: 22 }
            span { class: "nav-label", "{label}" }
        }
    }
}

#[component]
fn Lightbox(src: String) -> Element {
    let mut app = use_context::<App>();
    rsx! {
        div { class: "lightbox", onclick: move |_| app.lightbox.set(None),
            img { src: "{src}", alt: "" }
            button { class: "lightbox-close", onclick: move |_| app.lightbox.set(None), Icon { name: "close", size: 24 } }
        }
    }
}

fn handle_dom_event(mut app: App, v: serde_json::Value) {
    let kind = v.get("t").and_then(|x| x.as_str()).unwrap_or("");
    match kind {
        "task" => {
            let note = v
                .get("note")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let index = v.get("i").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let vault = v.get("vault").and_then(|x| x.as_bool()).unwrap_or(false);
            // Editor preview: toggle inside the draft note.
            if let Some(mut ed) = app.editor() {
                if ed.note.id == note {
                    if let Some(new_body) =
                        rnotes_core::markup::toggle_checklist_item(&ed.note.body, index)
                    {
                        ed.note.body = new_body;
                        ed.dirty = true;
                        app.editor.set(Some(ed));
                    }
                    return;
                }
            }
            if app.preview().is_some() {
                state::toast(app, "وضع المعاينة للقراءة فقط");
                return;
            }
            if !note.is_empty() {
                state::toggle_task_live(app, &note, index, vault);
            }
        }
        "tag" => {
            let tag = v
                .get("tag")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(mut p) = app.preview() {
                p.query = tag;
                p.open_note = None;
                app.preview.set(Some(p));
            } else {
                app.screen.set(Screen::Home);
                app.scope.set(rnotes_core::search::NoteScope::Active);
                app.query.set(tag);
            }
        }
        "note" => {
            let id = v
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(mut p) = app.preview() {
                p.open_note = Some(id);
                p.view = state::EditorView::Preview;
                app.preview.set(Some(p));
            } else if !id.is_empty() {
                state::open_editor_existing(app, &id);
            }
        }
        "link" => {
            let url = v
                .get("url")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if url.starts_with("http://")
                || url.starts_with("https://")
                || url.starts_with("mailto:")
            {
                platform::open_url(&url);
            }
        }
        "media" => {
            let src = v
                .get("src")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if !src.is_empty() {
                app.lightbox.set(Some(src));
            }
        }
        "copied" => {
            state::toast(app, "تم نسخ الكود ✓");
        }
        "system_theme" => {
            if let Some(d) = v.get("dark").and_then(|x| x.as_bool()) {
                app.system_dark.set(d);
            }
        }
        _ => {}
    }
}
