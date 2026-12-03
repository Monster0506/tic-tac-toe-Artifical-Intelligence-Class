//! Presenter window: N during the slides opens a second window (drag it to your own
//! screen) with this slide's speaker notes, its time budget, the talk clock and what
//! comes next. The projector keeps showing only the 3D slides. N again, or closing the
//! window, puts it away. Ctrl + and Ctrl - zoom its text, Ctrl 0 resets.

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::window::{WindowRef, WindowResolution};

use crate::present::{Deck, Mode};
use crate::slides::{SLIDES, talk_seconds};
use crate::theme::{ACCENT_INK, BG, FAINT, MUTED, RED_INK, TEXT, ui_font};

#[derive(Resource, Default)]
struct Presenter {
    window: Option<Entity>,
    /// The window's camera and UI root: not children of the window (a UI root under a
    /// non-UI parent is never laid out), so they are despawned with it by hand.
    parts: Vec<Entity>,
    /// When the talk clock started (first time the slides opened).
    started: Option<f32>,
    /// When the current slide was first shown, and which slide that was.
    slide_started: f32,
    slide: usize,
    /// Text zoom in steps of `ZOOM_STEP`; 0 is the design size. Kept while the window
    /// is away, so reopening it keeps the presenter's choice.
    zoom: i32,
}

const ZOOM_STEP: f32 = 1.1;
const ZOOM_RANGE: std::ops::RangeInclusive<i32> = -6..=12;

impl Presenter {
    fn zoom(&self) -> f32 {
        ZOOM_STEP.powi(self.zoom)
    }
}

#[derive(Component)]
enum Readout {
    Slide,
    Clock,
    SlideClock,
    Notes,
    Next,
}

impl Readout {
    /// Font size at zoom 0.
    const fn size(&self) -> f32 {
        match self {
            Self::Slide => 22.0,
            Self::Clock => 30.0,
            Self::SlideClock | Self::Next => 18.0,
            Self::Notes => 24.0,
        }
    }
}

pub struct PresenterPlugin;

impl Plugin for PresenterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Presenter>()
            .add_systems(OnEnter(Mode::Slides), start_clock)
            .add_systems(Update, (toggle, zoom, track_slide, update).chain().run_if(in_state(Mode::Slides)))
            // Check the previous window before toggle reserves a new entity. Its Window
            // component is not queryable until Bevy flushes toggle's spawn commands.
            .add_systems(Update, forget_closed.before(toggle));
    }
}

fn start_clock(time: Res<Time>, mut presenter: ResMut<Presenter>) {
    let now = time.elapsed_secs();
    presenter.started.get_or_insert(now);
}

fn text(readout: Readout, zoom: f32, colour: Color) -> impl Bundle {
    (
        Text::default(),
        TextFont {
            font: ui_font(),
            font_size: FontSize::Px(readout.size() * zoom),
            ..default()
        },
        TextColor(colour),
        readout,
    )
}

fn toggle(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>, mut presenter: ResMut<Presenter>, mut opened: Local<bool>) {
    // Developer aid: C4_NOTES_SHOT opens the window by itself (for screenshots).
    let auto = !*opened && std::env::var("C4_NOTES_SHOT").is_ok();
    *opened = true;
    if !keys.just_pressed(KeyCode::KeyN) && !auto {
        return;
    }
    if let Some(window) = presenter.window.take() {
        commands.entity(window).despawn();
        for part in presenter.parts.drain(..) {
            commands.entity(part).despawn();
        }
        return;
    }
    let window = commands
        .spawn(Window {
            title: "Presenter notes".to_owned(),
            resolution: WindowResolution::new(900, 620),
            ..default()
        })
        .id();
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                clear_color: ClearColorConfig::Custom(BG),
                ..default()
            },
            RenderTarget::Window(WindowRef::Entity(window)),
        ))
        .id();
    let zoom = presenter.zoom();
    let root = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(24)),
                row_gap: px(14),
                ..default()
            },
            UiTargetCamera(camera),
        ))
        .with_children(|root| {
            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            })
            .with_children(|top| {
                top.spawn(text(Readout::Slide, zoom, ACCENT_INK));
                // One line at any zoom: the slide title beside it wraps instead.
                top.spawn((text(Readout::Clock, zoom, TEXT), TextLayout::no_wrap()));
            });
            root.spawn(text(Readout::SlideClock, zoom, MUTED));
            root.spawn((text(Readout::Notes, zoom, TEXT), Node { flex_grow: 1.0, ..default() }));
            root.spawn(text(Readout::Next, zoom, FAINT));
        })
        .id();
    presenter.window = Some(window);
    presenter.parts = vec![camera, root];
}

/// Ctrl + / Ctrl - (main row or keypad) zoom the notes text; Ctrl 0 resets it.
fn zoom(keys: Res<ButtonInput<KeyCode>>, mut presenter: ResMut<Presenter>) {
    if !keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        return;
    }
    let step = if keys.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]) {
        presenter.zoom + 1
    } else if keys.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]) {
        presenter.zoom - 1
    } else if keys.any_just_pressed([KeyCode::Digit0, KeyCode::Numpad0]) {
        0
    } else {
        return;
    };
    let step = step.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
    if presenter.zoom != step {
        presenter.zoom = step;
    }
}

/// Restarts the slide timer whenever the slide changes. R (back to the first slide)
/// restarts the talk clock too.
fn track_slide(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, deck: Res<Deck>, mut presenter: ResMut<Presenter>) {
    if keys.just_pressed(KeyCode::KeyR) {
        let now = time.elapsed_secs();
        presenter.started = Some(now);
        presenter.slide_started = now;
        presenter.slide = 0;
    }
    if presenter.slide != deck.index {
        presenter.slide = deck.index;
        presenter.slide_started = time.elapsed_secs();
    }
}

fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.0).floor();
    let minutes = (whole / 60.0).floor();
    format!("{minutes:.0}:{:02.0}", whole - minutes * 60.0)
}

fn update(
    time: Res<Time>,
    deck: Res<Deck>,
    presenter: Res<Presenter>,
    mut texts: Query<(&Readout, &mut Text, &mut TextColor, &mut TextFont)>,
) {
    if presenter.window.is_none() {
        return;
    }
    let now = time.elapsed_secs();
    let slide = &SLIDES[deck.index];
    let on_slide = now - presenter.slide_started;
    let total = presenter.started.map_or(0.0, |started| now - started);
    // Where the talk should be by the start of this slide.
    let planned: u32 = SLIDES[..deck.index].iter().map(|slide| slide.seconds()).sum();
    let budget = f32::from(u16::try_from(slide.seconds()).unwrap_or(u16::MAX));
    let zoom = presenter.zoom();
    for (readout, mut text, mut colour, mut font) in &mut texts {
        let (value, tint) = match readout {
            Readout::Slide => (
                format!(
                    "{} / {}   {}    \u{b7}    step {} of {}",
                    deck.index + 1,
                    SLIDES.len(),
                    slide.title,
                    deck.beat + 1,
                    slide.beats.len()
                ),
                ACCENT_INK,
            ),
            Readout::Clock => {
                let talk = f32::from(u16::try_from(talk_seconds()).unwrap_or(u16::MAX));
                let late = total > talk;
                (format!("{} / {}", clock(total), clock(talk)), if late { RED_INK } else { TEXT })
            }
            Readout::SlideClock => {
                let over = on_slide > budget;
                let ahead = f32::from(u16::try_from(planned).unwrap_or(u16::MAX)) - (total - on_slide);
                let pace = if ahead >= 0.0 { format!("{} ahead of plan", clock(ahead)) } else { format!("{} behind plan", clock(-ahead)) };
                (
                    format!("this slide {} of {}    \u{b7}    {pace}", clock(on_slide), clock(budget)),
                    if over { RED_INK } else { MUTED },
                )
            }
            Readout::Notes => (
                slide.beats.get(deck.beat).map_or_else(String::new, |beat| beat.say.to_owned()),
                TEXT,
            ),
            Readout::Next => (
                match slide.beats.get(deck.beat + 1) {
                    Some(beat) => format!("next press: {}", beat.say),
                    None => SLIDES.get(deck.index + 1).map_or_else(
                        || "next press: back to the arena".to_owned(),
                        |next| format!("next press: new slide, {}", next.title),
                    ),
                },
                FAINT,
            ),
        };
        if text.0 != value {
            text.0 = value;
        }
        if colour.0 != tint {
            colour.0 = tint;
        }
        let size = FontSize::Px(readout.size() * zoom);
        if font.font_size != size {
            font.font_size = size;
        }
    }
}

/// The window may be closed with its own close button.
fn forget_closed(mut commands: Commands, mut presenter: ResMut<Presenter>, windows: Query<(), With<Window>>) {
    if let Some(window) = presenter.window
        && windows.get(window).is_err()
    {
        presenter.window = None;
        for part in presenter.parts.drain(..) {
            commands.entity(part).despawn();
        }
    }
}
