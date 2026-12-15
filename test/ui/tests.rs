use super::*;

#[test]
fn icons_follow_the_theme_and_plugins_keep_their_own() {
    for name in ["git", "branch", "commit", "push", "vcsCommit", "update"] {
        let (light, dark) = (icon_source(name, false), icon_source(name, true));
        assert_ne!(light.uri(), dark.uri(), "{name}: one file per theme");
    }
    // Only a plain file: both themes share it.
    let plain = crate::icon_set::find("cargo/icon").unwrap();
    assert!(plain.variants[1].is_none() && plain.variants[2].is_none());
    assert_eq!(
        crate::icon_set::source("cargo/icon", true).unwrap().uri(),
        crate::icon_set::source("cargo/icon", false).unwrap().uri()
    );
    // A name that exists nowhere falls back to a dot instead of failing.
    assert!(
        icon_source("nope", true)
            .uri()
            .unwrap()
            .contains("moreHorizontal")
    );
    assert!(
        icon_on_accent("project")
            .uri()
            .unwrap()
            .contains("ui-white")
    );
}

#[test]
fn themes_install_and_fonts_resolve() {
    let ctx = egui::Context::default();
    for index in 0..crate::theme::builtin().len() {
        install(&ctx, theme_by_index(index), 14.0);
        assert_eq!(theme(&ctx), theme_by_index(index));
    }
    ctx.run_ui(Default::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label(RichText::new("Projet").font(semibold(13.0)));
            ui.monospace("fn main() {}");
        });
    })
    .drop_without_applying_deltas();
}

/// The components of a theme shape what is drawn: egui's own style, and the size of the
/// widgets of the IDE.
#[test]
fn the_components_of_the_theme_shape_the_widgets() {
    let ctx = egui::Context::default();
    let sizes = |ctx: &egui::Context| {
        let mut sizes = Vec::new();
        ctx.run_ui(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let mut on = true;
                sizes.push(button(ui, "OK").rect.size());
                sizes.push(primary_button(ui, "OK").rect.size());
                sizes.push(checkbox(ui, &mut on, "").rect.size());
                sizes.push(radio(ui, true, "").rect.size());
                sizes.push(search_field(ui, &mut String::new(), "", 100.0).rect.size());
                sizes.push(menu_item(ui, None, "Copy", None, false).rect.size());
                paint_tab(
                    ui,
                    Rect::from_min_size(pos2(0.0, 0.0), vec2(80.0, 28.0)),
                    true,
                    false,
                );
                row(ui, true);
            });
        })
        .drop_without_applying_deltas();
        sizes
    };
    install(&ctx, theme_by_index(0), 14.0);
    let style = ctx.global_style();
    assert_eq!(style.visuals.window_corner_radius, CornerRadius::same(10));
    assert_eq!(style.visuals.menu_corner_radius, CornerRadius::same(8));
    assert_eq!(style.spacing.scroll.bar_width, 8.0);
    let before = sizes(&ctx);
    assert_eq!(before[0], vec2(72.0, 28.0), "today's button");
    assert_eq!(before[2], vec2(16.0, 22.0), "today's checkbox");
    assert_eq!(before[3], vec2(24.0, 22.0), "today's radio button");
    assert_eq!((before[4].y, before[5].y), (28.0, 28.0));

    let custom = crate::theme::parse(
        r##"{"components": {
            "button": { "height": 40, "min_width": 120 },
            "primary_button": { "height": 36 },
            "checkbox": { "size": 24 },
            "radio": { "size": 20 },
            "field": { "height": 34 },
            "menu": { "item_height": 32, "radius": 2 },
            "window": { "radius": 0, "margin": 20 },
            "control": { "radius": 9 },
            "scrollbar": { "width": 14 }
        }}"##,
        "custom",
    )
    .unwrap();
    assert!(custom.warnings.is_empty(), "{:?}", custom.warnings);
    install(&ctx, custom.theme, 14.0);
    let style = ctx.global_style();
    assert_eq!(style.visuals.window_corner_radius, CornerRadius::same(0));
    assert_eq!(style.visuals.menu_corner_radius, CornerRadius::same(2));
    assert_eq!(
        style.visuals.widgets.inactive.corner_radius,
        CornerRadius::same(9)
    );
    assert_eq!(style.spacing.window_margin, egui::Margin::same(20));
    assert_eq!(style.spacing.scroll.bar_width, 14.0);
    let after = sizes(&ctx);
    assert_eq!(after[0], vec2(120.0, 40.0));
    assert_eq!(after[1].y, 36.0);
    assert_eq!(after[2], vec2(24.0, 30.0));
    assert_eq!(after[3], vec2(28.0, 26.0));
    assert_eq!((after[4].y, after[5].y), (34.0, 32.0));
}
