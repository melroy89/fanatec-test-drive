//! The title uses the garage pause path so the lap clock and wheel stay idle.
use super::*;
use club::*;

#[derive(Component)]
pub(super) struct Title;

#[derive(Component)]
pub(super) struct Start;

pub(super) fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    view: Res<View>,
    session: NonSend<Session>,
) {
    if !view.title {
        return;
    }
    let font = assets.load(DISPLAY);
    let course = instruments::course_name(session.car.track).trim_end_matches(" Circuit");
    let mode = if session.car.track.open_lane() {
        "TEST RUN"
    } else {
        "TIME TRIAL"
    };
    commands
        .spawn((
            Title,
            GlobalZIndex(100),
            Node {
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(PINE),
        ))
        .with_children(|root| {
            root.spawn((
                ImageNode::new(assets.load("alpine/title.png")),
                Node {
                    width: px(1920),
                    height: px(1080),
                    flex_shrink: 0.,
                    ..default()
                },
            ))
            .with_children(|poster| {
                poster.spawn((
                    text(
                        &font,
                        &format!("{}   /   {mode}", course.to_uppercase()),
                        24.,
                        CREAM,
                    ),
                    rect(986., 936., 445., 48.),
                    TextLayout::no_wrap(),
                ));
                poster
                    .spawn((
                        Start,
                        Node {
                            border_radius: BorderRadius::MAX,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            ..rect(1451., 914., 338., 70.)
                        },
                        BackgroundColor(GOLD),
                    ))
                    .with_children(|button| {
                        button.spawn(text(&font, "PRESS ENTER TO DRIVE", 22., PINE));
                    });
            });
        });
}

pub(super) fn update(
    mut commands: Commands,
    mut view: ResMut<View>,
    mut session: NonSendMut<Session>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    title: Single<Entity, With<Title>>,
    start: Single<
        (
            &ComputedNode,
            &bevy::ui::UiGlobalTransform,
            &mut BackgroundColor,
        ),
        With<Start>,
    >,
    mut exit: MessageWriter<AppExit>,
) {
    if session.cancel.load(Ordering::Relaxed) || keys.just_pressed(KeyCode::Escape) || session.done
    {
        exit.write(AppExit::Success);
        return;
    }
    let (node, transform, mut color) = start.into_inner();
    let hover = window
        .physical_cursor_position()
        .is_some_and(|p| node.contains_point(*transform, p));
    color.0 = if hover { CREAM } else { GOLD };
    if !window.focused {
        return;
    }
    if keys.just_pressed(KeyCode::KeyG) {
        view.open_garage(&mut session);
    } else if keys.just_pressed(KeyCode::Enter)
        || keys.just_pressed(KeyCode::NumpadEnter)
        || (hover && mouse.just_pressed(MouseButton::Left))
    {
        if let Err(error) = session.resume() {
            let _ = session.disarm();
            session.detail = error.to_string();
            session.done = true;
            exit.write(AppExit::Error(std::num::NonZeroU8::MIN));
            return;
        }
    } else {
        return;
    }
    view.title = false;
    commands.entity(*title).despawn();
}
