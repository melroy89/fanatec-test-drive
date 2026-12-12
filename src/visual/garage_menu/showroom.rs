//! Course selector, car finishes and trackside inspection controls.
use super::*;

#[derive(Component)]
pub(in crate::visual) struct Tray;
#[derive(Component)]
pub(in crate::visual) struct RouteImage;
#[derive(Component)]
pub(in crate::visual) enum Caption {
    Course,
    Paint,
}

pub(super) fn keycap(c: &mut ChildSpawnerCommands, font: &Handle<Font>, key: &str, accent: Color) {
    c.spawn((
        text(font, key, 16., accent),
        Node {
            min_width: px(33),
            padding: UiRect::axes(px(6), px(2)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        TextLayout::justify(Justify::Center),
        BorderColor::all(accent.with_alpha(0.52)),
    ));
}

pub(super) fn course(c: &mut ChildSpawnerCommands, font: &Handle<Font>, bold: &Handle<Font>) {
    c.spawn((
        Row(Some(Page::Drive), Action::Key(KeyCode::F2)),
        Node {
            height: px(157),
            padding: UiRect::axes(px(22), px(10)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            margin: UiRect::bottom(px(7)),
            border: UiRect::left(px(4)),
            ..default()
        },
        BackgroundColor(TILE),
        BorderColor::all(ACCENT),
    ))
    .with_children(|row| {
        row.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(1),
            ..default()
        })
        .with_children(|info| {
            info.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(12),
                ..default()
            })
            .with_children(|keys| {
                keycap(keys, font, "F2", ACCENT);
                keys.spawn(text(font, "COURSE", 17., ACCENT));
            });
            info.spawn((
                Value(Action::Key(KeyCode::F2)),
                text(bold, "", 42., Color::WHITE),
            ));
            info.spawn((Caption::Course, text(font, "", 20., PALE)));
        });
        row.spawn((
            RouteImage,
            ImageNode::default(),
            Node {
                width: px(142),
                height: px(142),
                margin: UiRect::right(px(18)),
                ..default()
            },
        ));
    });
}

pub(super) fn setup(
    c: &mut Commands,
    font: &Handle<Font>,
    bold: &Handle<Font>,
    art: &Handle<Image>,
) {
    c.spawn((
        Panel,
        GlobalZIndex(9),
        graphic(art, [443., 249., 580., 518.]),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: px(1070),
            height: percent(100),
            display: Display::None,
            ..default()
        },
    ));
    c.spawn((
        Tray, GlobalZIndex(10),
        UiTransform::from_translation(Val2::px(-316.,0.)),
        Node {
            position_type:PositionType::Absolute,left:percent(70),bottom:px(42),
            width:px(632),flex_direction:FlexDirection::Column,
            display:Display::None,
            border:UiRect::top(px(2)), ..default()
        },
        BorderColor::all(Color::srgba(0.87,0.9,0.96,0.36)),
        BackgroundColor(Color::srgba(0.028,0.044,0.064,0.90)),
    )).with_children(|section| {
        section.spawn(Node {
            align_items:AlignItems::Center,column_gap:px(7),padding:UiRect::axes(px(22),px(14)), ..default()
        }).with_children(|swatches| {
            swatches.spawn(Node {
                width:px(197),flex_direction:FlexDirection::Column,row_gap:px(0), ..default()
            }).with_children(|title|{
                title.spawn(Node {column_gap:px(10), align_items:AlignItems::Center,..default()}).with_children(|keys|{
                    keycap(keys,font,"L",PALE);
                    keys.spawn(text(font,"BODY PAINT",16., PALE));
                });
                title.spawn((Caption::Paint, text(bold,"",26.,Color::WHITE)));
            });
            for paint in coachwork::PAINTS {
                swatches.spawn((
                    Row(Some(Page::Drive),Action::Paint(paint)),
                    Node {width:px(48),height:px(48),padding:UiRect::all(px(3)),..default()},
                    BackgroundColor(Color::NONE)
                )).with_children(|chip|{
                    chip.spawn((
                        Node {width:percent(100),height:percent(100),border:UiRect::all(px(2)),..default()},
                        BorderColor::all(INK), BackgroundColor(paint.color()),
                    ));
                });
            }
        });
        section.spawn((
            Node {
                padding:UiRect::axes(px(22),px(9)),border:UiRect::top(px(1)),..default()
            },
            BorderColor::all(Color::srgba(0.65,0.71,0.78,0.2)),
            text(font,"Drag to rotate          /          Scroll to zoom          /          Right-click to reset",17.,PALE),
            TextLayout::justify(Justify::Center),
        ));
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
            Caption::Paint => view.paint.name.to_uppercase(),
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
