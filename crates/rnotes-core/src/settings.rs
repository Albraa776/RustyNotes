//! Application settings and enums shared with the UI layer.

use serde::{Deserialize, Serialize};

/// One of the ten built-in themes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    /// Clean, colorful Google-Keep-like theme (default).
    #[default]
    Keep,
    /// Apple-style Liquid Glass (translucent glass panels, animated backdrop).
    LiquidGlass,
    /// Pure black OLED theme with subtle neon accents.
    Oled,
    /// Warm paper notebook.
    Paper,
    /// Dark coffee tones with serif typography.
    Mocha,
    /// Soft light pastel pink.
    Sakura,
    /// Natural green / earthy theme.
    Forest,
    /// Cool blue-grey arctic theme.
    Nord,
    /// Dark cyberpunk neon glow.
    Neon,
    /// Black & white print look.
    Mono,
    /// Aurora: deep night sky with soft teal/violet ribbons (light: frosty mint sky).
    Aurora,
    /// Sunset: warm dusk gradients (light: peach morning).
    Sunset,
    /// Blueprint: technical drawing grid, cyan lines on navy (light: white paper blueprint).
    Blueprint,
    /// Lilac: calm soft purple pastel (light & dark).
    Lilac,
    /// Crimson: bold editorial red & cream (light & dark).
    Crimson,
}

impl ThemeId {
    /// Stable string key (matches serde representation and CSS `data-theme`).
    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Keep => "keep",
            ThemeId::LiquidGlass => "liquid_glass",
            ThemeId::Oled => "oled",
            ThemeId::Paper => "paper",
            ThemeId::Mocha => "mocha",
            ThemeId::Sakura => "sakura",
            ThemeId::Forest => "forest",
            ThemeId::Nord => "nord",
            ThemeId::Neon => "neon",
            ThemeId::Mono => "mono",
            ThemeId::Aurora => "aurora",
            ThemeId::Sunset => "sunset",
            ThemeId::Blueprint => "blueprint",
            ThemeId::Lilac => "lilac",
            ThemeId::Crimson => "crimson",
        }
    }

    /// Arabic display name.
    pub fn name_ar(self) -> &'static str {
        match self {
            ThemeId::Keep => "كيب الافتراضي",
            ThemeId::LiquidGlass => "الزجاج السائل",
            ThemeId::Oled => "أوليد أسود",
            ThemeId::Paper => "ورق دافئ",
            ThemeId::Mocha => "موكا",
            ThemeId::Sakura => "ساكورا",
            ThemeId::Forest => "غابة",
            ThemeId::Nord => "نورد",
            ThemeId::Neon => "نيون",
            ThemeId::Mono => "أبيض وأسود",
            ThemeId::Aurora => "الشفق القطبي",
            ThemeId::Sunset => "الغروب",
            ThemeId::Blueprint => "مخطط هندسي",
            ThemeId::Lilac => "بنفسجي هادئ",
            ThemeId::Crimson => "قرمزي",
        }
    }

    /// All themes in display order.
    pub const ALL: [ThemeId; 15] = [
        ThemeId::Keep,
        ThemeId::LiquidGlass,
        ThemeId::Oled,
        ThemeId::Paper,
        ThemeId::Mocha,
        ThemeId::Sakura,
        ThemeId::Forest,
        ThemeId::Nord,
        ThemeId::Neon,
        ThemeId::Mono,
        ThemeId::Aurora,
        ThemeId::Sunset,
        ThemeId::Blueprint,
        ThemeId::Lilac,
        ThemeId::Crimson,
    ];
}

/// Light / dark / follow system.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DarkMode {
    #[default]
    System,
    Light,
    Dark,
}

/// How notes are laid out in the main list.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    /// Multi-column staggered grid (Google Keep style).
    #[default]
    Masonry,
    /// Full-width comfortable cards with excerpt and media strip.
    Comfortable,
    /// Dense single-line rows for maximum overview.
    Compact,
    /// Large cover-first cards (image / video cover).
    Gallery,
    /// Single column reading layout with larger typography.
    Notebook,
}

/// Card size preference.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// Font size preference.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontSize {
    Small,
    #[default]
    Medium,
    Large,
    XLarge,
}

/// Sort order of the notes list.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortMode {
    #[default]
    UpdatedDesc,
    UpdatedAsc,
    CreatedDesc,
    CreatedAsc,
    TitleAsc,
}

/// Frequency of automatic backups.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BackupFrequency {
    #[default]
    Off,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// Settings for automatic local backups.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct BackupSettings {
    pub enabled: bool,
    pub frequency: BackupFrequency,
    /// Time of day the backup runs (local time).
    pub hour: u8,
    pub minute: u8,
    /// For weekly backups: `0` = Monday … `6` = Sunday.
    pub weekday: u8,
    /// For monthly backups: day of month `1..=31` (clamped to short months).
    pub day_of_month: u8,
    /// For yearly backups: month `1..=12` and day `1..=31`.
    pub month: u8,
    pub month_day: u8,
    /// Retention: how many backups of each kind to keep locally (0 = keep all).
    pub retention_daily: u32,
    pub retention_weekly: u32,
    pub retention_monthly: u32,
    pub retention_yearly: u32,
    pub retention_manual: u32,
    /// How many automatic "safety" snapshots (taken before a restore) to keep.
    pub retention_safety: u32,
    pub last_auto_at: Option<i64>,
    pub last_manual_at: Option<i64>,
    /// Include trashed notes inside snapshots (recommended: true).
    pub include_trashed: bool,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: BackupFrequency::Off,
            hour: 2,
            minute: 0,
            weekday: 4, // Friday
            day_of_month: 1,
            month: 1,
            month_day: 1,
            retention_daily: 7,
            retention_weekly: 8,
            retention_monthly: 12,
            retention_yearly: 0,
            retention_manual: 0,
            retention_safety: 3,
            last_auto_at: None,
            last_manual_at: None,
            include_trashed: true,
        }
    }
}

/// Global quiet hours (silent notifications during this window).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct QuietHours {
    pub enabled: bool,
    /// Minutes from midnight.
    pub start_minute: u16,
    pub end_minute: u16,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            enabled: false,
            start_minute: 22 * 60 + 30,
            end_minute: 7 * 60,
        }
    }
}

/// Settings of the encrypted vault (secrets themselves live in the vault blob).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct VaultSettings {
    /// Whether biometric unlock (fingerprint / device lock) is enabled.
    pub biometric_enabled: bool,
    /// Auto-lock after this many seconds in background (`0` = immediately).
    pub auto_lock_seconds: u32,
    /// Consecutive failed PIN attempts (for throttling).
    pub failed_attempts: u32,
    /// When throttling ends (epoch ms).
    pub locked_until: Option<i64>,
}

/// All application settings, persisted as one JSON document.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    /// UI language: `ar` or `en`.
    pub locale: String,
    pub theme: ThemeId,
    pub dark_mode: DarkMode,
    /// Optional accent color override (hex like `#ffb74d`).
    pub accent: Option<String>,
    pub font_size: FontSize,
    pub view_mode: ViewMode,
    /// Number of columns for Masonry/Gallery: `0` = automatic by width.
    pub grid_columns: u8,
    pub card_size: CardSize,
    pub sort: SortMode,
    /// Days before trashed notes are permanently deleted.
    pub purge_days: u32,
    pub onboarding_done: bool,
    pub backup: BackupSettings,
    pub vault: VaultSettings,
    pub quiet_hours: QuietHours,
    /// Show relative timestamps ("قبل 5 دقائق") instead of absolute dates.
    pub relative_time: bool,
    /// Ask before deleting a note permanently / emptying trash.
    pub confirm_deletes: bool,
    /// Enable clickable link preview cards (needs network).
    pub link_previews: bool,
    /// Last version whose "what's new" was shown.
    pub last_version: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            locale: "ar".to_string(),
            theme: ThemeId::Keep,
            dark_mode: DarkMode::System,
            accent: None,
            font_size: FontSize::Medium,
            view_mode: ViewMode::Masonry,
            grid_columns: 0,
            card_size: CardSize::Medium,
            sort: SortMode::UpdatedDesc,
            purge_days: 30,
            onboarding_done: false,
            backup: BackupSettings::default(),
            vault: VaultSettings::default(),
            quiet_hours: QuietHours::default(),
            relative_time: true,
            confirm_deletes: true,
            link_previews: true,
            last_version: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_unknown_fields() {
        let s = AppSettings {
            theme: ThemeId::LiquidGlass,
            backup: BackupSettings {
                frequency: BackupFrequency::Weekly,
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);

        // Older/newer settings without some fields still parse (serde default).
        let partial: AppSettings = serde_json::from_str(r#"{"theme":"neon"}"#).unwrap();
        assert_eq!(partial.theme, ThemeId::Neon);
        assert_eq!(partial.locale, "ar");
    }

    #[test]
    fn theme_keys_are_unique() {
        let mut keys: Vec<&str> = ThemeId::ALL.iter().map(|t| t.key()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 15);
    }
}
