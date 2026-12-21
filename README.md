<div align="center">

<img src="android/icon-source.png" width="112" alt="RustyNotes icon">

# RustyNotes · ملاحظات

**ملاحظاتك… بخصوصية تامة — تطبيق ملاحظات أندرويد مفتوح المصدر مكتوب بـ Rust 100%**

[![Android CI](https://github.com/Albraa776/RustyNotes/actions/workflows/android.yml/badge.svg)](https://github.com/Albraa776/RustyNotes/actions/workflows/android.yml)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/Android-7.0%2B%20(API%2024%2B)-3ddc84?logo=android&logoColor=white)
![Built in the cloud](https://img.shields.io/badge/Build-100%25%20GitHub%20Actions-2088ff?logo=githubactions&logoColor=white)

</div>

---

## 🇸🇦 نظرة عامة

**RustyNotes** تطبيق ملاحظات خاص لأندرويد مستوحى من سهولة Google Keep: يعمل **بدون إنترنت**، بياناتك تبقى على جهازك، الكود كله **مفتوح المصدر** ومكتوب بـ **Rust** (الواجهة بـ Dioxus 0.7 والنواة بـ redb)، والبناء يتم **سحابياً 100%** عبر GitHub Actions — لا يوجد أي بناء محلي.

> ⚠️ **حالة المشروع:** قيد التطوير النشط (النسخة 0.1.0). أحدث APK متاح دائماً في إصدار [nightly](../../releases/tag/nightly).

### ✨ المزايا

- 📝 **محرر Markdown غني** بشريط أدوات (عناوين، عريض، مائل، يتوسطه خط، قوائم، قوائم تحقق، اقتباسات، جداول، روابط، بلوكات كود ملوّنة): تُفتح الملاحظة تلقائياً في **معاينة تفاعلية** (مربعات التحقق والروابط والوسوم تعمل مباشرة) مع زر **«تحرير»** فقط للتعديل، والكتابة في وضع التحرير تلتف داخل حدود الشاشة دائماً.
- 🔒 **حماية الكود:** بلوكات الكود لا تُمسّ — لصق خام، زر **نسخ** ينسخ الكود الأصلي حرفياً بمسافاته، تلوين نحوي بـ `syntect` (Rust خالص)، وزر نسخ يظهر داخل كل بلوك.
- 🎨 **15 ثيماً مختلفاً** (كيب الافتراضي، **الزجاج السائل Liquid Glass**، أوليد أسود، ورق دافئ، موكا، ساكورا، غابة، نورد، نيون، أبيض وأسود، الشفق القطبي، الغروب، مخطط هندسي، بنفسجي هادئ، قرمزي) — كل الثيمات تدعم الوضع الفاتح والداكن والتلقائي، مع **لون تمييز مخصص لأي لون** (منتقٍ مدمج بمنزلقات HSV وحقل Hex)، و**4 أحجام خط واضحة**، و12 لوناً للبطاقات.
- 🗂️ **5 أوضاع عرض**: شبكة Masonry، قائمة مريحة، قائمة مضغوطة، معرض/أغلفة، دفتر/قراءة (مع 1–3 أعمدة).
- 🏷️ **تصنيفات** + **هاشتاجات `#`** تلقائية + **منشنات `@`** لربط الملاحظات (مع «مذكور في») + **روابط زرقاء قابلة للنقر** وبطاقات معاينة مصغّرة (YouTube/صور/فيديو) + فتح الروابط بالمتصفح.
- 🔐 **خزنة مشفّرة**: رمز سري من **9 أرقام فأكثر** (بدون أي استعادة — الحماية حقيقية)، تشفير **Argon2id + XChaCha20-Poly1305** لكل المحتوى والوسائط، فتح سريع بالبصمة/قفل الهاتف مع رجوع إلزامي للرمز عند الفشل، قفل تلقائي، و**الخزنة تُضمَّن مشفّرة داخل كل نسخة احتياطية**.
- ⏰ **منبّه لكل ملاحظة**: مرة واحدة، كل X دقيقة/ساعة/يوم/أسبوع/شهر/سنة، أيام محددة من الأسبوع، يوم من الشهر، آخر يوم بالشهر، تاريخ سنوي + اختصارات (بعد 10 دقائق، الليلة 9م، غداً 8ص، يومياً، أيام العمل) + نغمة من الجهاز أو **ملف صوتي محلي** + 7 أنماط اهتزاز + غفوة + **تكرار حتى التأكيد** + وضع **«يرن حتى الإيقاف»** + إخفاء محتوى ملاحظات الخزنة في الإشعار.
- 📦 **نسخ احتياطي تلقائي بمنبّه خلفي صامت** (يومي/أسبوعي/شهري/سنوي + الوقت + اليوم): كل نسخة ملف `.rnotes` **مستقل كامل** باسم تاريخها، بضغط Deflate وبصمة BLAKE3، مع احتفاظ GFS، ومعاينة أي نسخة **بواجهة التطبيق كاملة** (قراءة فقط + بحث)، و**استعادة ملاحظة واحدة فقط** ✨ أو استعادة كاملة (تأخذ نسخة أمان أولاً)، وتصدير/فتح ملف نسخة كامل مع الوسائط.
- 🖼️ **صور وفيديو** بالأصل الكامل دون إعادة ضغط + مصغّرات + عارض + إرفاق من الجهاز.
- 🗑️ **أرشيف** + **مهملات بمحو تلقائي بعد 30 يوماً** (مع عدّاد).
- 🧩 **قوالب ملاحظات** جاهزة (اجتماع، تسوق، يوميات، دراسة، أفكار…) + **قوالبك الخاصة** (إنشاء/تعديل/حذف من أي ملاحظة).
- 📥 **استيراد من Google Keep** (ملف Takeout ZIP) + **تصدير أي ملاحظة كملف `.md`** (أو ZIP مع الوسائط) + مشاركة النص.
- 🔗 **تكاملات أندرويد**: استقبال المشاركة من أي تطبيق (نص/رابط/صور/فيديو)، فتح ملفات `.rnotes` مباشرة، تبويب «قريباً» للمنبهات والنسخة القادمة، **زر الرجوع يعود إلى الرئيسية أولاً** ولا يخرج إلا منها، ومنتقيات **وقت/تاريخ/لون مدمجة بهوية التطبيق** (لا نوافذ أندرويد القديمة).
- 🌐 **واجهة عربية وإنجليزية** بتبديل فوري (RTL/LTR) مع دعم كامل للنصوص المختلطة، وترجمة شاملة لكل الشاشات والقوائم مع الحفاظ على محتوى الملاحظات كما كُتب.

### 🚧 قيد العمل / خارطة الطريق
- ويدجت الشاشة الرئيسية + اختصارات التطبيق (الضغط الطويل على الأيقونة).
- جدولة «التنبيه المسبق» للمنبهات في الطبقة الأصلية (الحقل موجود في النموذج).
- تقويم شهري في تبويب «قريباً» (حالياً قائمة مجمّعة).
- مزامنة سحابية (غير مخططة عمداً — الخصوصية أولاً؛ النقل عبر ملف النسخة).

### 📱 المتطلبات
- **أندرويد 7.0 (API 24) فما فوق** — حتى آخر الإصدارات الحالية (Android 16 / API 36) والمستقبلية (targetSdk 36).
- **معماريات 64-بت فقط** (rm64-v8a للهواتف + x86_64 للمحاكيات) — حزمة Dioxus 0.7 لا تدعم أندرويد 32-بت.
- WebView حديث (يُحدَّث تلقائياً عبر Play Store على معظم الأجهزة).
- لا يحتاج حساباً ولا اتصالاً بالإنترنت (سوى لفتح الروابط وبطاقات المعاينة).

### ⬇️ التحميل
- **Nightly (أحدث بناء تلقائي):** من صفحة [Releases — nightly](../../releases/tag/nightly) — حمّل `RustyNotes.apk` وثبّته.
- **الإصدارات الرسمية:** من صفحة [Releases](../../releases) (عند إنشاء وسوم `v*`).

### 🏗️ البناء (سحابي 100%)
لا يوجد أي بناء محلي. كل دفعة إلى `main` تشغّل [GitHub Actions](.github/workflows/android.yml) الذي:
1. يشغّل `cargo clippy` و`cargo test -p rnotes-core` و`cargo fmt --check`.
2. يجهّز Android SDK 36 + NDK r29 + أهداف Rust ثم يبني بـ `dx build --platform android --release` (Rust → WASM/WebView + Kotlin bridge → Gradle → APK).
3. ينشر APK في إصدار `nightly`، وعند إنشاء وسم `v*` ينشر إصداراً رسمياً.

### 🧱 البنية
```
.
├── src/                    تطبيق Dioxus (الواجهة + منطق التطبيق + جسر المنصة)
│   ├── main.rs             نقطة الدخول + جسر JS (النقر على المهام/النسخ/الروابط…)
│   ├── state.rs            الحالة (Signals) + كل الإجراءات
│   ├── storage.rs          مسارات البيانات، النسخ الاحتياطية، الوسائط، استيراد Keep
│   ├── media_server.rs     خادم HTTP محلي (127.0.0.1) لعرض الصور والفيديو في WebView
│   ├── platform/           جسر JNI إلى Kotlin (ومنصة سطح مكتب بديلة)
│   └── ui/                 الشاشات: الرئيسية، المحرر، النسخ، الخزنة، الإعدادات، الأوراق
├── crates/rnotes-core/     النواة المستقلة عن المنصة (Rust خالص، مُختبَرة بالكامل)
│   ├── model.rs            الملاحظات، المنبهات، الوسائط، القوالب
│   ├── store.rs            التخزين (redb 5) + الفهرسة + الإحصاءات
│   ├── search.rs           بحث عربي مُطبَّع + مرشحات + ترتيب
│   ├── markup.rs           هاشتاجات/روابط/منشنات/قوائم تحقق (مع تجاهل الكود)
│   ├── markdown.rs         Markdown → HTML + تلوين نحوي (pulldown-cmark + syntect)
│   ├── alarm.rs            حساب مواعيد التكرار والمناطق الزمنية
│   ├── backup.rs           تنسيق ‎.rnotes‎ + الاحتفاظ GFS + جدولة النسخ
│   ├── crypto.rs / vault.rs  Argon2id + XChaCha20-Poly1305
│   └── keep_import.rs      استيراد Google Keep Takeout
├── android/                جسر Kotlin (MainActivity + مستقبلات المنبهات + خدمة الرنين) + AndroidManifest.xml
├── assets/                 main.css + app.css (الثيمات العشرة وتنسيقات الواجهة)
├── vendor/tao/             نسخة tao 0.34.8 مُرقّعة لدعم أندرويد 7–10 (إصلاح getCurrentWindowMetrics)
├── Dioxus.toml             إعدادات التطبيق (minSdk 24، targetSdk 36، الاعتماديات)
└── .github/workflows/      البناء والتوزيع السحابي
```

### 📄 الرخصة
هذا المشروع مرخّص تحت **[GNU General Public License v3.0](LICENSE)** — مفتوح المصدر بالكامل، وأي تعديل أو توزيع يجب أن يبقى مفتوح المصدر.

---

## 🇬🇧 Overview

**RustyNotes** is a private, offline-first, open-source notes app for Android 7.0+ (API 24 → latest & future releases), written entirely in **Rust** ([Dioxus 0.7](https://dioxuslabs.com) UI + `redb` storage + `pulldown-cmark`/`syntect` Markdown) with a small Kotlin OS bridge, and built **100% in the cloud** with GitHub Actions.

**Highlights:** Markdown editor with toolbar & formatted preview · strict code protection (raw paste, exact copy button, syntax highlighting) · 10 distinct themes incl. a Liquid Glass theme · 5 note layouts · encrypted vault (Argon2id + XChaCha20-Poly1305, 9+ digit PIN, biometric quick unlock with PIN fallback, encrypted vault inside every backup) · per-note alarms (once, interval, weekly/monthly/yearly rules, local audio files, 7 vibration patterns, snooze, repeat-until-acknowledged, ring-until-stopped) · silent scheduled self-contained `.rnotes` backups with full-UI read-only preview, single-note restore and full bundle export/import · original-quality image/video attachments · hashtags, note mentions, blue clickable links with YouTube/image preview cards · archive, 30-day auto-purge trash, upcoming view, templates (built-in + custom), Google Keep Takeout import and `.md`/ZIP export · Android share-target & `.rnotes` file opening.

**Download:** grab `RustyNotes.apk` from the [nightly release](../../releases/tag/nightly) or any tagged [release](../../releases).

**License:** [GPL-3.0](LICENSE).
