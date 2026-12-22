use crate::EditorTheme;
use egui::Color32;

pub fn theme() -> EditorTheme {
    EditorTheme {
        background: Color32::BLACK,
        foreground: Color32::WHITE,
        gutter_background: Color32::BLACK,
        gutter_foreground: Color32::GRAY,
        gutter_active: Color32::WHITE,
        current_line: Color32::from_gray(20),
        selection: Color32::BLUE,
        caret: Color32::WHITE,
        match_background: Color32::YELLOW,
        match_active: Color32::ORANGE,
        bracket: Color32::GREEN,
        whitespace: Color32::DARK_GRAY,
        bookmark: Color32::RED,
        token: |_| Color32::LIGHT_BLUE,
    }
}
