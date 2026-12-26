//! Course selector, car finishes and trackside inspection controls.
use super::*;

#[derive(Component)]
pub(in crate::visual) struct Tray;
#[derive(Component)]
pub(in crate::visual) struct RouteImage;
#[derive(Component)]
pub(in crate::visual) enum Caption {
    Course,
    Index,
    Paint,
}

pub(super) fn keycap(c: &mut ChildSpawnerCommands, font: &Handle<Font>, key: &str, accent: Color) {
    c.spawn((
        text(font, key, 19., accent),
        TextLayout::justify(Justify::Center),
        Node {
            min_width: px(40),
            padding: UiRect::axes(px(6), px(2)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BorderColor::all(accent.with_alpha(0.55)),
        BackgroundColor(accent.with_alpha(0.07)),
    ));
}

pub(super) fn course(c: &mut ChildSpawnerCommands, font: &Handle<Font>, bold: &Handle<Font>) {
    c.spawn((
        Row(Some(Page::Drive), Action::Key(KeyCode::F2)),
        Node {
            height: px(192),
            margin: UiRect {
                left: px(-30),
                right: px(-30),
                bottom: px(10),
                ..default()
            },
            padding: UiRect::horizontal(px(30)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            border_radius: BorderRadius::top(px(22)),
            ..default()
        },
        BackgroundColor(PARCHMENT),
    ))
    .with_children(|row| {
        row.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            ..default()
        })
        .with_children(|info| {
            info.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(14),
                ..default()
            })
            .with_children(|keys| {
                keycap(keys, font, "F2", PINE);
                keys.spawn((Caption::Index, text(font, "", 20., PINE)));
            });
            info.spawn((
                Value(Action::Key(KeyCode::F2)),
                text(bold, "", 56., PINE),
                TextLayout::no_wrap(),
            ));
            info.spawn((
                Caption::Course,
                text(font, "", 22., PINE),
                TextLayout::no_wrap(),
            ));
        });
        row.spawn((
            RouteImage,
            ImageNode::default(),
            Node {
                width: px(148),
                height: px(148),
                ..default()
            },
        ));
        for (top, tint) in [(180., VERMILION), (187., GOLD)] {
            row.spawn((rect(0., top, 698., 5.), BackgroundColor(tint)));
        }
    });
}

pub(super) fn setup(c: &mut Commands, font: &Handle<Font>, bold: &Handle<Font>) {
    c.spawn((
        Panel,
        GlobalZIndex(9),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: px(815),
            height: percent(100),
            display: Display::None,
            ..default()
        },
        BackgroundColor(PINE),
    ))
    .with_children(|panel| {
        for (x, color) in [(795., GOLD), (807., VERMILION)] {
            panel.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(x),
                    width: px(8),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(color),
            ));
        }
    });
    c.spawn((
        Tray,
        GlobalZIndex(10),
        UiTransform::from_translation(Val2::px(-405., 0.)),
        Node {
            position_type: PositionType::Absolute,
            left: percent(70),
            bottom: px(19),
            width: px(810),
            padding: UiRect::horizontal(px(42)),
            flex_direction: FlexDirection::Column,
            display: Display::None,
            border_radius: BorderRadius::all(px(26)),
            ..default()
        },
        BackgroundColor(PINE),
    ))
    .with_children(|section| {
        paint_controls(section, font, bold);
        let hint = "Drag to rotate     /     Scroll to zoom     /     Right-click to reset";
        section.spawn((
            Node {
                padding: UiRect::vertical(px(16)),
                border: UiRect::top(px(1)),
                ..default()
            },
            BorderColor::all(CREAM.with_alpha(0.2)),
            text(font, hint, 20., CREAM),
            TextLayout::justify(Justify::Center),
        ));
    });
}

fn paint_controls(section: &mut ChildSpawnerCommands, font: &Handle<Font>, bold: &Handle<Font>) {
    section
        .spawn(Node {
            height: px(105),
            align_items: AlignItems::Center,
            column_gap: px(11),
            ..default()
        })
        .with_children(|swatches| {
            keycap(swatches, font, "L", CREAM);
            swatches
                .spawn(Node {
                    width: px(198),
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|title| {
                    title.spawn(text(font, "BODY PAINT", 18., GOLD));
                    title.spawn((
                        Caption::Paint,
                        text(bold, "", 25., CREAM),
                        TextLayout::no_wrap(),
                    ));
                });
            for paint in coachwork::PAINTS {
                swatches
                    .spawn((
                        Row(Some(Page::Drive), Action::Paint(paint)),
                        Node {
                            width: px(50),
                            height: px(50),
                            padding: UiRect::all(px(4)),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    ))
                    .with_children(|chip| {
                        chip.spawn((
                            Node {
                                width: percent(100),
                                height: percent(100),
                                border: UiRect::all(px(3)),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                            BorderColor::all(PINE),
                            BackgroundColor(paint.color()),
                        ));
                    });
            }
        });
}

pub(in crate::visual) fn preview(
    menu: Res<Menu>,
    view: Res<View>,
    maps: Res<instruments::CourseMaps>,
    mut tray: Single<&mut Node, With<Tray>>,
    mut route: Single<&mut ImageNode, With<RouteImage>>,
    mut captions: Query<(&Caption, &mut Text)>,
) {
    if !view.garage || menu.page != Page::Drive {
        tray.display = Display::None;
        return;
    }
    tray.display = Display::Flex;
    let Some(set) = &view.settings else { return };
    let map = maps.get(set.track);
    if route.image != map.image {
        route.image = map.image.clone();
    }
    for (field, mut label) in &mut captions {
        let value = match field {
            Caption::Paint => view.paint.name.to_owned(),
            Caption::Index => format!(
                "COURSE   {:02} / 05",
                match set.track {
                    Track::Circuit => 1,
                    Track::Handling => 2,
                    Track::Proving => 3,
                    Track::Classic => 4,
                    Track::ClubOval => 5,
                }
            ),
            Caption::Course => {
                let description = match set.track {
                    Track::Circuit => "Mixed surfaces and slalom",
                    Track::Handling => "Linked arcs and a hairpin",
                    Track::Proving => "Straight with ice sections",
                    Track::Classic => "Road circuit with linked esses",
                    Track::ClubOval => "Four turns and two straights",
                };
                let metres = if map.distance >= 1000. {
                    format!("{:.2} km", map.distance / 1000.)
                } else {
                    format!("{:.0} m", map.distance)
                };
                format!("{metres}     /     {description}")
            }
        };
        if label.0 != value {
            label.0 = value;
        }
    }
}
