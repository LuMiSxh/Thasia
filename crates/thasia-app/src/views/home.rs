use crate::app::{AppRoot, Route};
use crate::images;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// The smaller cards under the Convert card.
#[derive(Clone, Copy)]
struct NavLink {
    id: &'static str,
    icon: IconName,
    title: &'static str,
    subtitle: &'static str,
    route: Route,
}

const SECONDARY_LINKS: [NavLink; 2] = [
    NavLink {
        id: "home-card-discover",
        icon: IconName::Search,
        title: "Discover",
        subtitle: "Catalogs/Downloads",
        route: Route::Discover,
    },
    NavLink {
        id: "home-card-settings",
        icon: IconName::Settings,
        title: "Settings",
        subtitle: "Defaults",
        route: Route::Settings,
    },
];

impl AppRoot {
    pub(crate) fn render_home(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.lumi();
        let version = env!("CARGO_PKG_VERSION");
        let primary_mod = if cx.platform_info().is_mac() {
            "⌘"
        } else {
            "Ctrl"
        };
        let pfp = images::pfp_hero_image(self.dark);

        div()
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .when_some(pfp, |this, image| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        // `h-full w-auto`: GPUI sizes an image by its pixels, so the width
                        // follows from the aspect ratio instead.
                        .h_full()
                        .aspect_ratio(images::PFP_ASPECT)
                        .child(img(ImageSource::Render(image)).size_full()),
                )
            })
            // Bottom edge gradient anchoring the content.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(128.))
                    .bg(linear_gradient(
                        0.,
                        linear_color_stop(palette.bg, 0.0),
                        linear_color_stop(palette.bg.opacity(0.0), 1.0),
                    )),
            )
            .child(
                v_flex()
                    .relative()
                    .h_full()
                    .w_full()
                    .max_w(px(576.))
                    .justify_center()
                    .gap_8()
                    .px(px(56.))
                    .py_10()
                    .child(
                        v_flex()
                            .items_start()
                            .gap_2p5()
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(ui::Badge::mono(format!("v{version}")))
                                    .child(ui::RuntimeBadge::new(&self.suwayomi).with_icon())
                                    .when_some(self.available_update.clone(), |row, update| {
                                        row.child(
                                            ui::Button::ghost(
                                                "home-update-available",
                                                format!("Update available: v{}", update.version),
                                            )
                                            .sm()
                                            .trailing_icon(IconName::ExternalLink)
                                            .on_click(
                                                move |_, _, cx| {
                                                    crate::app::update::open_release_page(
                                                        &update, cx,
                                                    );
                                                },
                                            ),
                                        )
                                    }),
                            )
                            .child(
                                ui::tracked_text("Thasia", 72., -0.025)
                                    .line_height(px(72.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(palette.text),
                            )
                            .child(
                                ui::tracked_text("MANGA PROCESSING ENGINE", 11., 0.35)
                                    .line_height(px(16.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(palette.text_muted),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_3()
                            .w_full()
                            .child(self.primary_convert_card(cx))
                            .child(
                                h_flex().gap_3().w_full().children(
                                    SECONDARY_LINKS
                                        .iter()
                                        .map(|link| self.secondary_nav_card(link, cx)),
                                ),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child("Or press")
                            .child(ui::Keycap::new(primary_mod))
                            .child(ui::Keycap::new("2"))
                            .child("to jump straight in"),
                    ),
            )
    }

    fn primary_convert_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let hover_bg = palette.surface;
        let hover_border = palette.accent.opacity(0.6);

        h_flex()
            .id("home-card-convert")
            .group("home-card-convert")
            .relative()
            .w_full()
            .items_center()
            .justify_between()
            .gap_4()
            .p_5()
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(palette.accent.opacity(0.3))
            .bg(palette.raised.opacity(0.85))
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .on_click(cx.listener(|this, _, window, cx| {
                this.navigate(Route::Convert, window, cx);
            }))
            .child(
                h_flex()
                    .relative()
                    .items_center()
                    .gap_4()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .size(px(44.))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(palette.accent.opacity(0.3))
                            .bg(palette.accent.opacity(0.10))
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.accent)
                            .child("ZIP"),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .line_height(px(24.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(palette.text)
                                    .child("Convert local manga"),
                            )
                            .child(
                                div()
                                    .mt_0p5()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(palette.text_muted)
                                    .child("Folder, ZIP, or CBZ into reader-ready output"),
                            ),
                    ),
            )
            .child(
                div()
                    .relative()
                    .text_color(palette.text_muted)
                    .group_hover("home-card-convert", move |s| s.text_color(palette.accent))
                    .child(Icon::from(IconName::ArrowRight).size(px(18.))),
            )
            .into_any_element()
    }

    fn secondary_nav_card(&self, link: &NavLink, cx: &mut Context<Self>) -> AnyElement {
        let NavLink {
            id,
            icon,
            title,
            subtitle,
            route,
        } = *link;
        let palette = cx.lumi();
        let hover_bg = palette.surface;
        let hover_border = palette.accent.opacity(0.4);

        h_flex()
            .id(id)
            .group(id)
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_3()
            .p_3p5()
            .rounded(px(12.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised.opacity(0.80))
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.navigate(route, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .size(px(36.))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.surface)
                    .text_color(palette.text_muted)
                    .group_hover(id, move |s| s.text_color(palette.accent))
                    .child(Icon::from(icon).size(px(16.))),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(palette.text_muted)
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .text_color(palette.border)
                    .group_hover(id, move |s| s.text_color(palette.accent))
                    .child(Icon::from(IconName::ChevronRight).size(px(14.))),
            )
            .into_any_element()
    }
}
