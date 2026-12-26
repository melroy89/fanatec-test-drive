//! Alpine Club palette and typography. Sizes are logical pixels on a 1920 × 1080 canvas.
use super::*;

pub(crate) const PINE: Color = Color::srgb_u8(16, 41, 50);
pub(crate) const CREAM: Color = Color::srgb_u8(255, 244, 217);
pub(crate) const GOLD: Color = Color::srgb_u8(255, 182, 39);
pub(crate) const VERMILION: Color = Color::srgb_u8(238, 73, 50);
pub(crate) const PARCHMENT: Color = Color::srgb_u8(249, 233, 197);
pub(crate) const MINT: Color = Color::srgb_u8(116, 249, 181);
pub(crate) const DISPLAY: &str = "alpine/Lato-Black.ttf";
pub(crate) const LABEL: &str = "alpine/BarlowSemiCondensed-SemiBold.ttf";

pub(crate) fn text(font: &Handle<Font>, value: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(w),
        height: px(h),
        ..default()
    }
}
