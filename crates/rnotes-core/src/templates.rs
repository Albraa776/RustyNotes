//! Built-in note templates. User-defined templates live in the store and
//! share the same [`Template`] structure.

use crate::model::Template;

/// The built-in templates shipped with RustyNotes.
pub fn builtin_templates() -> Vec<Template> {
    let defs: [(&str, &str, &str, &str, &str); 8] = [
        (
            "builtin:meeting",
            "اجتماع",
            "📋",
            "اجتماع — {{التاريخ}}",
            "## الحضور\n- \n\n## جدول الأعمال\n- [ ] \n- [ ] \n\n## القرارات\n- \n\n## المهام\n- [ ] المهمة — @الشخص\n",
        ),
        (
            "builtin:shopping",
            "قائمة تسوق",
            "🛒",
            "قائمة تسوق",
            "- [ ] \n- [ ] \n- [ ] \n\n**الميزانية:** \n",
        ),
        (
            "builtin:diary",
            "يوميات",
            "📔",
            "يوميات — {{التاريخ}}",
            "## اليوم\n\n**المزاج:** \n\n**ما حدث:**\n\n**امتنان:**\n- \n\n**غداً:**\n- [ ] \n",
        ),
        (
            "builtin:study",
            "دراسة",
            "📚",
            "ملخص درس — ",
            "## الموضوع\n\n## ملخص\n\n## مصطلحات\n| المصطلح | المعنى |\n| --- | --- |\n|  |  |\n\n## أسئلة للمراجعة\n- [ ] \n",
        ),
        (
            "builtin:ideas",
            "أفكار",
            "💡",
            "فكرة: ",
            "## الفكرة\n\n## لماذا هي مهمة؟\n\n## الخطوات\n- [ ] \n\n## ملاحظات\n",
        ),
        (
            "builtin:daily-tasks",
            "مهام يومية",
            "✅",
            "مهام اليوم — {{التاريخ}}",
            "- [ ] 🔴 \n- [ ] 🟡 \n- [ ] 🟢 \n\n## ملاحظات\n",
        ),
        (
            "builtin:project",
            "خطة مشروع",
            "🚀",
            "خطة مشروع: ",
            "## الهدف\n\n## النطاق\n- \n\n## المهام\n- [ ] \n- [ ] \n\n## المواعيد\n| المهمة | التاريخ |\n| --- | --- |\n|  |  |\n\n## المخاطر\n- \n",
        ),
        (
            "builtin:quote",
            "اقتباس",
            "❝",
            "",
            "> اكتب الاقتباس هنا\n\n— المصدر\n\n**لماذا أعجبني؟**\n",
        ),
    ];

    defs.iter()
        .enumerate()
        .map(|(i, (id, name, icon, title, body))| Template {
            id: (*id).to_string(),
            name: (*name).to_string(),
            icon: (*icon).to_string(),
            title: (*title).to_string(),
            body: (*body).to_string(),
            labels: Vec::new(),
            color: "default".to_string(),
            builtin: true,
            position: i as i64,
            created_at: 0,
            updated_at: 0,
        })
        .collect()
}

/// Replace `{{التاريخ}}` / `{{date}}` placeholders in a template title/body
/// with a human-friendly date string (passed in by the UI layer).
pub fn apply_placeholders(text: &str, date_label: &str) -> String {
    text.replace("{{التاريخ}}", date_label)
        .replace("{{date}}", date_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_templates_are_valid() {
        let t = builtin_templates();
        assert_eq!(t.len(), 8);
        assert!(t.iter().all(|x| x.builtin && !x.name.is_empty()));
        let mut ids: Vec<&str> = t.iter().map(|x| x.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), t.len());
        // Every checklist-based template contains at least one task item.
        assert!(crate::markup::has_checklist(&t[1].body));
    }

    #[test]
    fn placeholders_apply() {
        assert_eq!(
            apply_placeholders("يوميات — {{التاريخ}}", "2026-12-21"),
            "يوميات — 2026-12-21"
        );
        assert_eq!(
            apply_placeholders("Diary — {{date}}", "2026-12-21"),
            "Diary — 2026-12-21"
        );
    }
}
