use serde::{Deserialize, Serialize};
use sonic_core::{CameraPreset, RenderMode, StudioPreset, ToneMapping};
use unicode_bidi::{BidiInfo, Level};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    Arabic,
}

impl Language {
    pub fn toggle(self) -> Self {
        match self {
            Language::English => Language::Arabic,
            Language::Arabic => Language::English,
        }
    }

    /// Formats a UI label for `egui`: passes English through untouched; shapes & visually orders Arabic.
    pub fn txt(self, en: &str, ar: &str) -> String {
        match self {
            Language::English => en.to_string(),
            Language::Arabic => shape_arabic_for_egui(ar),
        }
    }

    pub fn format_rtl(self, text: &str) -> String {
        match self {
            Language::English => text.to_string(),
            Language::Arabic => shape_arabic_for_egui(text),
        }
    }

    pub fn render_mode_label(self, mode: RenderMode) -> String {
        match mode {
            RenderMode::LitPbr => self.txt("Lit PBR", "إضاءة واقعية"),
            RenderMode::ClayMatcap => self.txt("Clay Matcap", "صلصال نحتي"),
            RenderMode::Wireframe => self.txt("Wireframe", "شبكة سلكية"),
            RenderMode::Unlit => self.txt("Unlit", "بدون إضاءة"),
            RenderMode::WorldNormals => self.txt("World Normals", "اتجاه الأسطح"),
            RenderMode::Metallic => self.txt("Metallic", "المعدنية"),
            RenderMode::Roughness => self.txt("Roughness", "الخشونة"),
            RenderMode::AmbientOcclusion => self.txt("Ambient Occlusion", "الظل المحيطي"),
        }
    }

    pub fn render_mode_short(self, mode: RenderMode) -> String {
        match mode {
            RenderMode::LitPbr => self.txt("Lit", "واقعي"),
            RenderMode::ClayMatcap => self.txt("Clay Matcap", "صلصال"),
            RenderMode::Wireframe => self.txt("Wireframe", "شبكة"),
            _ => self.render_mode_label(mode),
        }
    }

    pub fn studio_preset_label(self, preset: StudioPreset) -> String {
        match preset {
            StudioPreset::StudioLight => self.txt("Studio Softbox", "استوديو ناعم"),
            StudioPreset::NeutralCad => self.txt("Neutral CAD", "هندسي محايد"),
            StudioPreset::WarmDaylight => self.txt("Warm Daylight", "ضوء نهار دافئ"),
            StudioPreset::DarkDramatic => self.txt("Dark Dramatic", "داكن درامي"),
        }
    }

    pub fn tonemap_label(self, tm: ToneMapping) -> String {
        match tm {
            ToneMapping::KhronosPbrNeutral => self.txt("PBR Neutral", "محايد PBR"),
            ToneMapping::AcesFilmic => self.txt("ACES Filmic", "سينمائي ACES"),
        }
    }

    pub fn camera_preset_label(self, preset: CameraPreset) -> String {
        match preset {
            CameraPreset::Front => self.txt("Front", "أمام"),
            CameraPreset::Back => self.txt("Back", "خلف"),
            CameraPreset::Top => self.txt("Top", "أعلى"),
            CameraPreset::Bottom => self.txt("Bot", "أسفل"),
            CameraPreset::Left => self.txt("Left", "يسار"),
            CameraPreset::Right => self.txt("Right", "يمين"),
            CameraPreset::Iso => self.txt("Iso", "منظور"),
        }
    }
}

/// Contextual Arabic presentation forms: `(isolated, final, initial, medial)`
fn arabic_forms(ch: char) -> Option<(char, char, Option<char>, Option<char>)> {
    Some(match ch {
        '\u{0621}' => ('\u{FE80}', '\u{FE80}', None, None),                         // ء
        '\u{0622}' => ('\u{FE81}', '\u{FE82}', None, None),                         // آ
        '\u{0623}' => ('\u{FE83}', '\u{FE84}', None, None),                         // أ
        '\u{0624}' => ('\u{FE85}', '\u{FE86}', None, None),                         // ؤ
        '\u{0625}' => ('\u{FE87}', '\u{FE88}', None, None),                         // إ
        '\u{0626}' => ('\u{FE89}', '\u{FE8A}', Some('\u{FE8B}'), Some('\u{FE8C}')), // ئ
        '\u{0627}' => ('\u{FE8D}', '\u{FE8E}', None, None),                         // ا
        '\u{0628}' => ('\u{FE8F}', '\u{FE90}', Some('\u{FE91}'), Some('\u{FE92}')), // ب
        '\u{0629}' => ('\u{FE93}', '\u{FE94}', None, None),                         // ة
        '\u{062A}' => ('\u{FE95}', '\u{FE96}', Some('\u{FE97}'), Some('\u{FE98}')), // ت
        '\u{062B}' => ('\u{FE99}', '\u{FE9A}', Some('\u{FE9B}'), Some('\u{FE9C}')), // ث
        '\u{062C}' => ('\u{FE9D}', '\u{FE9E}', Some('\u{FE9F}'), Some('\u{FEA0}')), // ج
        '\u{062D}' => ('\u{FEA1}', '\u{FEA2}', Some('\u{FEA3}'), Some('\u{FEA4}')), // ح
        '\u{062E}' => ('\u{FEA5}', '\u{FEA6}', Some('\u{FEA7}'), Some('\u{FEA8}')), // خ
        '\u{062F}' => ('\u{FEA9}', '\u{FEAA}', None, None),                         // د
        '\u{0630}' => ('\u{FEAB}', '\u{FEAC}', None, None),                         // ذ
        '\u{0631}' => ('\u{FEAD}', '\u{FEAE}', None, None),                         // ر
        '\u{0632}' => ('\u{FEAF}', '\u{FEB0}', None, None),                         // ز
        '\u{0633}' => ('\u{FEB1}', '\u{FEB2}', Some('\u{FEB3}'), Some('\u{FEB4}')), // س
        '\u{0634}' => ('\u{FEB5}', '\u{FEB6}', Some('\u{FEB7}'), Some('\u{FEB8}')), // ش
        '\u{0635}' => ('\u{FEB9}', '\u{FEBA}', Some('\u{FEBB}'), Some('\u{FEBC}')), // ص
        '\u{0636}' => ('\u{FEBD}', '\u{FEBE}', Some('\u{FEBF}'), Some('\u{FEC0}')), // ض
        '\u{0637}' => ('\u{FEC1}', '\u{FEC2}', Some('\u{FEC3}'), Some('\u{FEC4}')), // ط
        '\u{0638}' => ('\u{FEC5}', '\u{FEC6}', Some('\u{FEC7}'), Some('\u{FEC8}')), // ظ
        '\u{0639}' => ('\u{FEC9}', '\u{FECA}', Some('\u{FECB}'), Some('\u{FECC}')), // ع
        '\u{063A}' => ('\u{FECD}', '\u{FECE}', Some('\u{FECF}'), Some('\u{FED0}')), // غ
        '\u{0640}' => ('\u{0640}', '\u{0640}', Some('\u{0640}'), Some('\u{0640}')), // ـ tatweel
        '\u{0641}' => ('\u{FED1}', '\u{FED2}', Some('\u{FED3}'), Some('\u{FED4}')), // ف
        '\u{0642}' => ('\u{FED5}', '\u{FED6}', Some('\u{FED7}'), Some('\u{FED8}')), // ق
        '\u{0643}' => ('\u{FED9}', '\u{FEDA}', Some('\u{FEDB}'), Some('\u{FEDC}')), // ك
        '\u{0644}' => ('\u{FEDD}', '\u{FEDE}', Some('\u{FEDF}'), Some('\u{FEE0}')), // ل
        '\u{0645}' => ('\u{FEE1}', '\u{FEE2}', Some('\u{FEE3}'), Some('\u{FEE4}')), // م
        '\u{0646}' => ('\u{FEE5}', '\u{FEE6}', Some('\u{FEE7}'), Some('\u{FEE8}')), // ن
        '\u{0647}' => ('\u{FEE9}', '\u{FEEA}', Some('\u{FEEB}'), Some('\u{FEEC}')), // ه
        '\u{0648}' => ('\u{FEED}', '\u{FEEE}', None, None),                         // و
        '\u{0649}' => ('\u{FEEF}', '\u{FEF0}', None, None),                         // ى
        '\u{064A}' => ('\u{FEF1}', '\u{FEF2}', Some('\u{FEF3}'), Some('\u{FEF4}')), // ي
        _ => return None,
    })
}

fn is_tashkeel(ch: char) -> bool {
    matches!(ch, '\u{064B}'..='\u{065F}' | '\u{0670}')
}

fn connects_left(ch: char) -> bool {
    arabic_forms(ch).map(|(_, _, init, _)| init.is_some()).unwrap_or(false)
}

fn connects_right(ch: char) -> bool {
    arabic_forms(ch).is_some()
}

fn lam_alef_ligature(alef: char, prev_connects: bool) -> Option<char> {
    Some(match (alef, prev_connects) {
        ('\u{0622}', false) => '\u{FEF5}',
        ('\u{0622}', true) => '\u{FEF6}',
        ('\u{0623}', false) => '\u{FEF7}',
        ('\u{0623}', true) => '\u{FEF8}',
        ('\u{0625}', false) => '\u{FEF9}',
        ('\u{0625}', true) => '\u{FEFA}',
        ('\u{0627}', false) => '\u{FEFB}',
        ('\u{0627}', true) => '\u{FEFC}',
        _ => return None,
    })
}

fn mirror_bracket(ch: char) -> char {
    match ch {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => ch,
    }
}

/// Shapes Arabic letters into connected Presentation Forms-B and reorders BiDi runs for `egui`.
pub fn shape_arabic_for_egui(input: &str) -> String {
    if !input.chars().any(|c| matches!(c, '\u{0600}'..='\u{06FF}')) {
        return input.to_string();
    }

    let chars: Vec<char> = input.chars().collect();
    let mut shaped = String::with_capacity(input.len() * 2);
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if is_tashkeel(ch) {
            i += 1;
            continue;
        }

        // Find previous non-tashkeel char
        let prev_char = (0..i).rev().map(|k| chars[k]).find(|&c| !is_tashkeel(c));
        let prev_conn = prev_char.map(connects_left).unwrap_or(false);

        // Handle Lam + Alef ligatures cleanly
        if ch == '\u{0644}' {
            if let Some(next_idx) = ((i + 1)..chars.len()).find(|&k| !is_tashkeel(chars[k])) {
                if let Some(lig) = lam_alef_ligature(chars[next_idx], prev_conn) {
                    shaped.push(lig);
                    i = next_idx + 1;
                    continue;
                }
            }
        }

        if let Some((iso, fin, init, med)) = arabic_forms(ch) {
            let next_char = ((i + 1)..chars.len())
                .map(|k| chars[k])
                .find(|&c| !is_tashkeel(c));
            let next_conn = next_char.map(connects_right).unwrap_or(false);

            let glyph = match (prev_conn, next_conn, init, med) {
                (true, true, _, Some(m)) => m,
                (false, true, Some(ini), _) => ini,
                (true, false, _, _) => fin,
                (true, true, _, None) => fin,
                _ => iso,
            };
            shaped.push(glyph);
        } else {
            shaped.push(ch);
        }
        i += 1;
    }

    // Keep number + space + Latin unit (e.g. "1.42 m", "3D Sonic Viewer") cohesive as LTR during BiDi
    let mut bidi_input = String::with_capacity(shaped.len() + 16);
    let sc: Vec<char> = shaped.chars().collect();
    for idx in 0..sc.len() {
        let c = sc[idx];
        bidi_input.push(c);
        if c == ' ' && idx > 0 && idx + 1 < sc.len() {
            let prev = sc[idx - 1];
            let next = sc[idx + 1];
            if (prev.is_ascii_alphanumeric() || prev == '.' || prev == ':')
                && next.is_ascii_alphanumeric()
            {
                bidi_input.push('\u{200E}');
            }
        }
    }

    // Apply UAX#9 Unicode BiDi visual reordering so RTL Arabic + LTR English/numbers read naturally
    let bidi = BidiInfo::new(&bidi_input, Some(Level::rtl()));
    let mut out = String::with_capacity(shaped.len());
    for (p_idx, para) in bidi.paragraphs.iter().enumerate() {
        if p_idx > 0 {
            out.push('\n');
        }
        let line = para.range.clone();
        let (levels, runs) = bidi.visual_runs(para, line);
        for run in runs {
            let sub = &bidi_input[run.clone()];
            if levels[run.start].is_rtl() {
                for c in sub.chars().rev() {
                    if c != '\u{200E}' {
                        out.push(mirror_bracket(c));
                    }
                }
            } else {
                for c in sub.chars() {
                    if c != '\u{200E}' {
                        out.push(c);
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_arabic_connected_and_preserves_numbers() {
        let s = shape_arabic_for_egui("الأبعاد: 1.42 m");
        assert!(s.contains("1.42 m"));
        assert!(s.chars().any(|c| ('\u{FE70}'..='\u{FEFF}').contains(&c)));
    }
}
