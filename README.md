<div align="center">

# 📝 RustyNotes

**ملاحظاتك… بخصوصية تامة — تطبيق ملاحظات أندرويد مفتوح المصدر مكتوب بـ Rust 100%**

[![Android CI](https://github.com/Albraa776/RustyNotes/actions/workflows/android.yml/badge.svg)](https://github.com/Albraa776/RustyNotes/actions/workflows/android.yml)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-blue.svg)](LICENSE)
![Platform](https://img.shields.io/badge/Android-7.0%2B%20(API%2024%2B)-3ddc84?logo=android&logoColor=white)

</div>

---

## 🇸🇦 نظرة عامة

**RustyNotes** تطبيق ملاحظات عصري لأندرويد مستوحى من سهولة Google Keep، لكنه يتفوق عليه: يعمل **بدون إنترنت**، بياناتك تبقى على جهازك، الكود كله مفتوح ومكتوب بلغة **Rust**، والبناء يتم **سحابياً بالكامل** عبر GitHub Actions.

### ✨ المزايا
- 📝 **محرر غني بصيغة Markdown** مع شريط أدوات واختصارات كتابة فورية (عناوين، عريض، مائل، قوائم، قوائم تحقق، اقتباسات، جداول، بلوكات كود ملوّنة) و**حماية كاملة لبلوكات الكود** (لصق خام، نسخ حرفي، بدون أي معالجة تلقائية).
- 🎨 **10 ثيمات مختلفة** (Keep/Material، Liquid Glass، Midnight OLED، Paper، Mocha، Sakura، Forest، Nord، Neon، Mono) + خطوط عربية مفتوحة + لون تمييز.
- 🗂️ **5 أوضاع عرض** (شبكة Masonry، قائمة مريحة، قائمة مضغوطة، معرض/أغلفة، دفتر/قراءة).
- 🔐 **خزنة مشفّرة** (Argon2id + XChaCha20-Poly1305) برمز سري من 9 أرقام على الأقل + بصمة/قفل الهاتف — ومشمولة مشفّرة في النسخ الاحتياطية.
- ⏰ **منبّه خاص لكل ملاحظة**: مرة واحدة، متكرر (دقيقة/ساعة/يوم/أسبوع/شهر/سنة)، نغمات من الجهاز أو ملف صوتي محلي، اهتزاز، غفوة، تكرار حتى التأكيد، وضع «يرن حتى الإيقاف».
- 📦 **نسخ احتياطي تلقائي ذكي** بمنبّه خلفي صامت (يومي/أسبوعي/شهري/سنوي) — كل نسخة ملف `.rnotes` مستقل كامل، مع **معاينة أي نسخة بواجهة التطبيق** واستعادة ملاحظة واحدة فقط أو استعادة كاملة.
- 🖼️ **صور وفيديو** بالأصل دون إعادة ضغط + معاينات مصغّرة + عارض بملء الشاشة.
- 🏷️ **هاشتاجات `#`** تتحول لتصنيفات، **منشنات `@`** لربط الملاحظات ببعضها مع «مذكور في»، **روابط زرقاء** قابلة للنقر مع بطاقات وسائط مصغّرة.
- 🗑️ أرشيف + **مهملات بمحو تلقائي بعد 30 يوماً** + تذكيرات + قوالب ملاحظات (جاهزة وقابلة للتخصيص) + استيراد من Google Keep + تصدير أي ملاحظة كملف `.md`.
- 🧩 تكاملات أندرويد: ويدجت الشاشة الرئيسية، اختصارات التطبيق، استقبال المشاركة من أي تطبيق، فتح ملفات `.rnotes` مباشرة.

### 📱 المتطلبات
- **أندرويد 7.0 (API 24) فما فوق** — حتى آخر الإصدارات الحالية والمستقبلية.
- لا يحتاج حساباً ولا اتصالاً بالإنترنت.

### ⬇️ التحميل
- **Nightly (أحدث بناء تلقائي):** من صفحة [Releases](../../releases/tag/nightly) — حمّل `RustyNotes.apk` وثبّته.
- **الإصدارات الرسمية:** من صفحة [Releases](../../releases).

### 🏗️ البناء (سحابي 100%)
لا يوجد أي بناء محلي. كل دفعة إلى `main` تشغّل [GitHub Actions](.github/workflows/android.yml) الذي:
1. يشغّل `cargo fmt --check` و`cargo clippy` واختبارات `rnotes-core`.
2. يجهّز Android SDK/NDK وأهداف Rust ثم يبني التطبيق بـ `dx build --platform android --release`.
3. ينشر APK في إصدار `nightly`، وعند إنشاء وسم `v*` ينشر إصداراً رسمياً.

### 🧱 البنية
```
.
├── src/                  تطبيق Dioxus (واجهة Rust → WebView)
├── assets/               CSS، الخطوط، الأيقونات
├── crates/rnotes-core/   النواة المستقلة عن المنصة (تخزين، بحث، نسخ احتياطي، تشفير، Markdown)
├── android/              جسر Kotlin الصغير (منبهات، ملفات، بصمة، ويدجت…)
├── Dioxus.toml           إعدادات التطبيق (Android: minSdk 24، targetSdk 36)
└── .github/workflows/    البناء والتوزيع السحابي
```

### 📄 الرخصة
هذا المشروع مرخّص تحت **[GNU General Public License v3.0](LICENSE)** — مفتوح المصدر بالكامل، وأي تعديل أو توزيع يجب أن يبقى مفتوح المصدر.

---

## 🇬🇧 Overview

**RustyNotes** is a private, offline-first, open-source notes app for Android (7.0+, API 24 → latest & future releases), written entirely in **Rust** with [Dioxus 0.7](https://dioxuslabs.com) and built **100% in the cloud** with GitHub Actions.

**Highlights:** Markdown rich editor with strict code protection · 10 distinct themes (incl. a Liquid Glass theme) · 5 note layouts · encrypted vault (Argon2id + XChaCha20-Poly1305, 9+ digit PIN, biometric unlock, included encrypted in backups) · per-note alarms with custom ringtones, snooze, repeat-until-acknowledged and ring-until-stopped mode · silent scheduled self-contained `.rnotes` backups with full read-only preview and single-note restore · original-quality image/video attachments · hashtags, note mentions with backlinks, blue clickable links with media cards · archive, 30-day auto-purge trash, reminders, templates, Google Keep import and `.md` export · home-screen widget, app shortcuts and share-target integration.

**Download:** grab `RustyNotes.apk` from the [nightly release](../../releases/tag/nightly) or any tagged [release](../../releases).

**License:** [GPL-3.0](LICENSE).
