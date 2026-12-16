use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Stroke, Visuals,
};

pub struct Theme {
    pub bg: Color32,
    pub chrome: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub accent_tint: Color32,
    pub success: Color32,
    pub success_tint: Color32,
    pub warning: Color32,
    pub warning_tint: Color32,
    pub danger: Color32,
    pub danger_fill: Color32,
    pub graph_alpha: f32,
    pub hairline: f32,
    pub radius: u8,
    pub tag_radius: u8,
    pub tag_pad: i8,
    pub tag_height: f32,
    pub pad: i8,
    pub gap: f32,
    pub tight: f32,
    pub body: f32,
    pub small: f32,
    pub title: f32,
    pub kpi: f32,
    pub tracking: f32,
    pub top: f32,
    pub sidebar: f32,
    pub nav: f32,
    pub row: f32,
    pub button: f32,
    pub search: f32,
    pub icon_size: f32,
    pub tray_size: u32,
    pub graph_height: f32,
    pub graph_line: f32,
    pub bar: f32,
    pub selection: f32,
    pub usage_width: f32,
    pub pid_width: f32,
    pub source_width: f32,
    pub startup_button: f32,
    pub tile_height: f32,
    pub drive_list: f32,
    pub drive_bar: f32,
    pub key_width: f32,
    pub content_margin: i8,
    pub window_size: [f32; 2],
    pub window_min: [f32; 2],
    pub shot_pos: [f32; 2],
    pub fonts: [&'static str; 4],
}

pub const T: Theme = Theme {
    bg: Color32::from_rgb(22, 24, 27),
    chrome: Color32::from_rgb(27, 29, 32),
    surface: Color32::from_rgb(33, 36, 40),
    raised: Color32::from_rgb(42, 46, 51),
    border: Color32::from_rgb(47, 52, 58),
    text: Color32::from_rgb(229, 232, 235),
    muted: Color32::from_rgb(138, 144, 153),
    faint: Color32::from_rgb(92, 99, 108),
    accent: Color32::from_rgb(45, 156, 136),
    accent_text: Color32::from_rgb(92, 194, 174),
    accent_tint: Color32::from_rgb(30, 58, 54),
    success: Color32::from_rgb(50, 164, 103),
    success_tint: Color32::from_rgb(29, 58, 42),
    warning: Color32::from_rgb(236, 154, 60),
    warning_tint: Color32::from_rgb(61, 44, 23),
    danger: Color32::from_rgb(231, 106, 110),
    danger_fill: Color32::from_rgb(166, 58, 59),
    graph_alpha: 0.15,
    hairline: 1.0,
    radius: 4,
    tag_radius: 3,
    tag_pad: 6,
    tag_height: 17.0,
    pad: 12,
    gap: 10.0,
    tight: 4.0,
    body: 13.0,
    small: 11.0,
    title: 18.0,
    kpi: 22.0,
    tracking: 0.65,
    top: 44.0,
    sidebar: 190.0,
    nav: 34.0,
    row: 28.0,
    button: 28.0,
    search: 220.0,
    icon_size: 14.0,
    tray_size: 32,
    graph_height: 218.0,
    graph_line: 1.5,
    bar: 3.0,
    selection: 2.0,
    usage_width: 128.0,
    pid_width: 82.0,
    source_width: 192.0,
    startup_button: 88.0,
    tile_height: 46.0,
    drive_list: 340.0,
    drive_bar: 5.0,
    key_width: 150.0,
    content_margin: 14,
    window_size: [1280.0, 800.0],
    window_min: [800.0, 560.0],
    shot_pos: [-4000.0, -4000.0],
    fonts: [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\SegoeIcons.ttf",
        r"C:\Windows\Fonts\segmdl2.ttf",
    ],
};

const SEMIBOLD: &str = "Segoe UI Semibold";
const ICONS: &str = "Segoe Icons";

impl Theme {
    pub fn viewport(background: bool, shot: bool) -> egui::ViewportBuilder {
        let builder = egui::ViewportBuilder::default()
            .with_inner_size(T.window_size)
            .with_min_inner_size(T.window_min)
            .with_visible(!background)
            .with_icon(std::sync::Arc::new(egui::IconData {
                rgba: crate::logo::rgba(64),
                width: 64,
                height: 64,
            }));
        if shot {
            builder.with_position(T.shot_pos)
        } else {
            builder
        }
    }

    pub fn install(self, ctx: &egui::Context) -> bool {
        let mut fonts = FontDefinitions::default();
        let fallback = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(bytes) = std::fs::read(self.fonts[0]) {
            let name = "Segoe UI".to_owned();
            fonts
                .font_data
                .insert(name.clone(), FontData::from_owned(bytes).into());
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, name);
        }
        let mut semibold = fallback;
        if let Ok(bytes) = std::fs::read(self.fonts[1]) {
            fonts
                .font_data
                .insert(SEMIBOLD.into(), FontData::from_owned(bytes).into());
            semibold.insert(0, SEMIBOLD.into());
        }
        fonts
            .families
            .insert(FontFamily::Name(SEMIBOLD.into()), semibold);
        let icons = self.fonts[2..]
            .iter()
            .find_map(|path| std::fs::read(path).ok());
        let has_icons = icons.is_some();
        if let Some(bytes) = icons {
            fonts
                .font_data
                .insert(ICONS.into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);
        }
        ctx.set_fonts(fonts);

        let mut v = Visuals::dark();
        v.override_text_color = Some(self.text);
        v.panel_fill = self.bg;
        v.window_fill = self.surface;
        v.extreme_bg_color = self.raised;
        v.faint_bg_color = self.surface;
        v.window_shadow = egui::epaint::Shadow::NONE;
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.selection.bg_fill = self.accent_tint;
        v.selection.stroke = self.stroke(self.accent);
        v.error_fg_color = self.danger;
        for widget in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            widget.bg_fill = self.raised;
            widget.weak_bg_fill = self.raised;
            widget.bg_stroke = self.stroke(self.border);
            widget.fg_stroke = self.stroke(self.text);
            widget.corner_radius = CornerRadius::same(self.radius);
            widget.expansion = 0.0;
        }
        ctx.set_visuals(v);
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.style_mut_of(egui::Theme::Dark, |style| {
            for (kind, font) in &mut style.text_styles {
                font.size = match kind {
                    egui::TextStyle::Small => self.small,
                    egui::TextStyle::Heading => self.title,
                    _ => self.body,
                };
            }
            style.spacing.item_spacing = egui::vec2(self.gap, self.tight);
            style.spacing.button_padding = egui::vec2(self.gap, self.tight);
            style.spacing.interact_size.y = self.button;
            // Text is part of the control it sits on: clicks go to the row,
            // card or button, never to a text selection.
            style.interaction.selectable_labels = false;
        });
        has_icons
    }

    pub fn stroke(&self, color: Color32) -> Stroke {
        Stroke::new(self.hairline, color)
    }

    pub fn label(&self, text: impl Into<String>) -> RichText {
        RichText::new(text)
            .size(self.small)
            .color(self.muted)
            .extra_letter_spacing(self.tracking)
    }

    pub fn caption(&self, text: impl Into<String>) -> RichText {
        RichText::new(text).size(self.small).color(self.faint)
    }

    pub fn strong(&self, text: impl Into<String>, size: f32) -> RichText {
        RichText::new(text).font(FontId::new(size, FontFamily::Name(SEMIBOLD.into())))
    }

    pub fn icon(&self, glyph: char, color: Color32) -> RichText {
        RichText::new(glyph.to_string())
            .font(FontId::new(self.icon_size, FontFamily::Name(ICONS.into())))
            .color(color)
    }

    pub fn card(&self, fill: Color32) -> Frame {
        Frame::new()
            .inner_margin(Margin::same(self.pad))
            .fill(fill)
            .stroke(self.stroke(self.border))
            .corner_radius(self.radius)
    }

    pub fn chrome(&self) -> Frame {
        Frame::new().fill(self.chrome)
    }
}
