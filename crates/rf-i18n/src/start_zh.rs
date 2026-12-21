//! The Start library has new texts that the generated Chinese locales do not yet carry.
//! Only fill their gaps so the maintained locale files take precedence when updated.

use std::collections::HashMap;

use super::key_id;

// Turkish source, Simplified Chinese, Traditional Chinese.
const TEXTS: &[(&str, &str, &str)] = &[
    ("Klasöre taşı…", "移动到文件夹…", "移到資料夾…"),
    ("Başlat grubunu yeniden adlandır", "重命名开始菜单分组", "重新命名開始功能表群組"),
    ("Başlat kısayolu ekle…", "添加快捷方式…", "新增捷徑…"),
    ("Programlar ve kısayollar", "程序和快捷方式", "程式與捷徑"),
    ("Bu kısayol zaten ekli veya geçerli değil.", "此快捷方式已添加或无效。", "此捷徑已新增或無效。"),
    ("Tüm uygulamalardan gizle", "从所有应用中隐藏", "從所有應用程式中隱藏"),
    ("Başlat kısayolunu kaldır", "从开始菜单移除快捷方式", "從開始功能表移除捷徑"),
    ("Gizli uygulamalar", "隐藏的应用", "隱藏的應用程式"),
    ("Gizli uygulama yok.", "没有隐藏的应用。", "沒有隱藏的應用程式。"),
    ("Yeni bir klasör adı veya mevcut bir klasörün adını yazın.", "输入新建或现有文件夹的名称。", "輸入新建或現有資料夾的名稱。"),
    ("Grup adı gerekli.", "请输入分组名称。", "請輸入群組名稱。"),
    ("Windows Başlat klasörlerini içe aktar", "导入 Windows 开始菜单分组", "匯入 Windows 開始功能表群組"),
    ("Windows Başlat klasörleri içe aktarılıyor…", "正在导入 Windows 开始菜单分组…", "正在匯入 Windows 開始功能表群組…"),
    ("İçe aktarılacak Windows Başlat klasörü bulunamadı.", "未找到可导入的 Windows 开始菜单分组。", "找不到可匯入的 Windows 開始功能表群組。"),
    ("Windows Başlat klasörleri içe aktarıldı.", "已导入 Windows 开始菜单分组。", "已匯入 Windows 開始功能表群組。"),
];

pub(super) fn fill_gaps(code: &str, table: &mut HashMap<u32, &'static str>) {
    let traditional = match code {
        "zh-Hans" => false,
        "zh-Hant" => true,
        _ => return,
    };
    for &(key, hans, hant) in TEXTS {
        table.entry(key_id(key)).or_insert(if traditional { hant } else { hans });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lang;

    #[test]
    fn start_library_texts_are_chinese_in_both_chinese_locales() {
        for code in ["zh-Hans", "zh-Hant"] {
            let Lang::Other(i) = Lang::from_code(code) else { panic!("missing locale {code}") };
            let table = crate::table(i).unwrap();
            for &(key, _, _) in TEXTS {
                assert!(crate::EN.contains_key(key), "missing English source for {key:?}");
                let shown = table.get(&key_id(key)).unwrap_or_else(|| panic!("{code} is missing {key:?}"));
                assert!(shown.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)), "{code}: {key:?} displayed as {shown:?}");
            }
        }
    }

    #[test]
    fn start_library_supplements_but_does_not_replace_generated_translations() {
        let id = key_id("Başlat kısayolu ekle…");
        let mut table = HashMap::new();
        fill_gaps("de-DE", &mut table);
        assert!(table.is_empty());
        fill_gaps("zh-Hans", &mut table);
        assert_eq!(table[&id], "添加快捷方式…");

        let mut table = HashMap::from([(id, "加入捷徑…")]);
        fill_gaps("zh-Hant", &mut table);
        assert_eq!(table[&id], "加入捷徑…");
        assert_eq!(table[&key_id("Tüm uygulamalardan gizle")], "從所有應用程式中隱藏");
    }
}
