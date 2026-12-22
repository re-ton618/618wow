//! What the window shows of the app's own update ([`AppUpdate`]): the
//! prompt that opens over it when there is a newer 618wow, and Settings'
//! version row, which checks for one, says inline what came of it, and
//! gives the same answers.

use nsh_base::dialog;
use nsh_core::{LineHeight, prelude::*};

use super::TITLE;
use crate::{
    app_update::{Answer, AppUpdate, State, Step},
    theme::{self, Role},
    ui::{self, Tone},
};

/// The version that runs.
const CURRENT: &str = env!("CARGO_PKG_VERSION");

const PANEL_WIDTH: Points = px(460.0);
/// What the prompt leaves of the window around it.
const PANEL_MARGIN: Points = px(16.0);
const PADDING: Points = px(12.0);
const HEADLINE_TEXT_SIZE: Points = px(13.0);
/// Between the version offered and the one installed.
const INSTALLED_GAP: Points = px(6.0);
const NOTES_MAX_HEIGHT: Points = px(280.0);
const NOTES_GAP: Points = px(6.0);
const NOTES_LINE: LineHeight = LineHeight::Multiple(1.5);
/// A cell's inset in the version row, and between its version and status.
const CELL_PADDING: Points = px(10.0);
/// The tint of the accent that fills with a download.
const FILL_TINT: f32 = 0.1;

/// The prompt, while the update asks for it.
pub(super) fn prompt(update: AppUpdate) -> impl IntoElement {
    let open = computed(move || {
        update
            .state
            .with(|state| state.prompt && state.release.is_some())
    });
    when(open, move || panel(update))
}

fn panel(update: AppUpdate) -> impl IntoElement {
    let state = update.state;
    // What it offers stays while it is open.
    let (version, notes) = state
        .with_untracked(|state| state.release.clone())
        .map(|release| (release.version, release.notes))
        .unwrap_or_default();

    let header = view()
        .w_full()
        .relative()
        .flex_none()
        .child(fill(state))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(INSTALLED_GAP)
                .p(PADDING)
                .text_size(HEADLINE_TEXT_SIZE)
                .child(
                    text(format!("{TITLE} {version} is available"))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(text(format!("({CURRENT} installed)")).text_color(theme::TEXT_MUTED)),
        );

    let notes = scroll()
        .w_full()
        .max_h(NOTES_MAX_HEIGHT)
        .border_t_1()
        .border_color(theme::BORDER)
        .bg(theme::BACKGROUND)
        .child(notes_view(notes.as_deref()));

    let failure = computed(move || state.with(failure));
    let outcome = dynamic(move || {
        let cell = view()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .justify_center()
            .px(CELL_PADDING);
        match failure.get() {
            Some(why) => cell
                .tooltip(ui::hint(move || why.clone()))
                .child(text("Update failed").text_color(theme::DANGER)),
            None => cell.child(
                text(move || state.with(figures))
                    .number_of_lines(1)
                    .tabular_nums()
                    .text_color(theme::TEXT_MUTED),
            ),
        }
    });
    let answers = computed(move || state.with(State::answers));
    let ignore = dynamic(move || {
        let ignore = answers
            .get()
            .iter()
            .find(|&&answer| answer == Answer::Ignore)?;
        Some(
            cell(update, *ignore, "prompt")
                .border_r_1()
                .border_color(theme::BORDER),
        )
    });
    // "Restart later" closes the prompt too; without it, that is its own
    // cell. Nothing is left to press once it installs.
    let rest = dynamic(move || {
        let answers = answers.get();
        let close = (!answers.is_empty() && !answers.contains(&Answer::Later)).then(|| {
            ui::button("Close", Tone::Normal)
                .test_id("prompt-close")
                .on_press(move || update.dismiss())
        });
        close
            .into_iter()
            .chain(
                answers
                    .iter()
                    .filter(|&&answer| answer != Answer::Ignore)
                    .map(|&answer| cell(update, answer, "prompt")),
            )
            .map(|cell| cell.border_l_1().border_color(theme::BORDER))
            .collect::<Vec<_>>()
    });
    let actions = view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .border_t_1()
        .border_color(theme::BORDER)
        .child(ignore)
        .child(outcome)
        .child(rest);

    let panel = view()
        .test_id("update-prompt")
        .w_full()
        .max_w(PANEL_WIDTH)
        .flex_col()
        .bg(theme::PANEL)
        .border_1()
        .border_color(theme::BORDER)
        .text_color(theme::TEXT)
        .child(header)
        .child(notes)
        .child(actions);

    dialog()
        .animation(ModalAnimation::Fade)
        .label("Software update")
        .on_cancel(move || update.dismiss())
        .child(
            view()
                .flex_1()
                .size_full()
                .p(PANEL_MARGIN)
                .items_center()
                .justify_center()
                .child(
                    view()
                        .absolute()
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .bg(theme::BACKDROP)
                        .on_press(move || update.dismiss()),
                )
                .child(panel),
        )
}

/// Settings' row: the app's version and what the last check said, then the
/// cell that checks; with a newer version found, that version (a press
/// opens the prompt, with what changed) and its answers in place of the
/// cell.
pub(super) fn version_row(update: AppUpdate) -> View {
    let state = update.state;
    let offered = computed(move || state.with(|state| state.release.is_some()));
    let status = dynamic(move || {
        if offered.get() {
            offer(update)
        } else {
            verdict(update)
        }
    });
    let answers = computed(move || state.with(State::answers));
    let actions = dynamic(move || {
        let cells = if offered.get() {
            answers
                .get()
                .iter()
                .map(|&answer| cell(update, answer, "app-update"))
                .collect()
        } else {
            vec![
                ui::button("Check for updates", Tone::Normal)
                    .label("Check for a newer 618wow")
                    .test_id("app-update")
                    .disabled(move || state.with(|state| state.step == Step::Checking))
                    .on_press(move || update.check(true)),
            ]
        };
        cells
            .into_iter()
            .map(|cell| cell.flex_none().border_l_1().border_color(theme::BORDER))
            .collect::<Vec<_>>()
    });
    view()
        .test_id("version-row")
        .relative()
        .w_full()
        .flex_none()
        .border_t_1()
        .border_color(theme::BORDER)
        .child(fill(state))
        .child(ui::label_column_row("Version").child(status).child(actions))
}

/// The version that runs, and what came of the last check.
fn verdict(update: AppUpdate) -> View {
    let state = update.state;
    let said = computed(move || state.with(checked));
    let failure = computed(move || state.with(failure));
    let row = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .gap(CELL_PADDING)
        .px(CELL_PADDING)
        .border_l_1()
        .border_color(theme::BORDER)
        .child(text(CURRENT).flex_none().tabular_nums())
        .child(
            text(move || said.get().0)
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_color(move || said.get().1.get()),
        );
    row.child(dynamic(move || {
        // Why it failed, over the row: a tooltip only while there is one.
        failure.get().map(|why| {
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .tooltip(ui::hint(move || why.clone()))
        })
    }))
}

/// The newer version and how far it is, which opens the prompt.
fn offer(update: AppUpdate) -> View {
    let state = update.state;
    ui::button(move || state.with(progress), Tone::Accent)
        .flex_1()
        .min_w(px(0.0))
        .border_l_1()
        .border_color(theme::BORDER)
        .tabular_nums()
        .text_color(move || {
            if state.with(|state| matches!(state.step, Step::Failed(_))) {
                theme::DANGER.get()
            } else {
                theme::ACCENT.get()
            }
        })
        .label("What's new")
        .test_id("app-update-notes")
        .tooltip(ui::hint(move || {
            state
                .with(failure)
                .unwrap_or_else(|| "What's new".to_owned())
        }))
        .on_press(move || update.show())
}

/// The cell that gives `answer`; `place` tells the prompt's from the
/// version row's.
fn cell(update: AppUpdate, answer: Answer, place: &str) -> View {
    let (says, tone, id) = match answer {
        Answer::Ignore => ("Ignore", Tone::Normal, "ignore"),
        Answer::Later => ("Restart later", Tone::Normal, "later"),
        Answer::Now => ("Install now", Tone::Accent, "now"),
        Answer::Page => ("Open download page", Tone::Accent, "page"),
        Answer::Retry => ("Try again", Tone::Accent, "retry"),
    };
    ui::button(says, tone)
        .flex_none()
        .test_id(&format!("{place}-{id}"))
        .on_press(move || update.answer(answer))
}

/// What a download fills its box with, behind what the box says.
fn fill(state: Signal<State>) -> View {
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .w(move || relative(state.with(State::fraction).unwrap_or(0.0)))
        .bg(theme::ACCENT.opacity(FILL_TINT))
}

/// What the last check said, in its color.
fn checked(state: &State) -> (&'static str, Role) {
    match state.step {
        Step::Checking => ("Checking…", theme::TEXT_MUTED),
        Step::Newest => ("Up to date", theme::SUCCESS),
        Step::CheckFailed(_) => ("Couldn't check for updates", theme::WARNING),
        Step::Unavailable => ("Development build", theme::TEXT_MUTED),
        _ => ("", theme::TEXT_MUTED),
    }
}

/// Why the check or the update failed.
fn failure(state: &State) -> Option<String> {
    match &state.step {
        Step::CheckFailed(why) | Step::Failed(why) => Some(why.clone()),
        _ => None,
    }
}

/// The newer version and how far it is, in the version row.
fn progress(state: &State) -> String {
    let version = state
        .release
        .as_ref()
        .map_or("", |release| release.version.as_str());
    match state.step {
        Step::Downloading { .. } => match share(state) {
            Some(share) => format!("Downloading {version}  {share}"),
            None => format!("Downloading {version}…"),
        },
        Step::Ready => format!("{version} installs on restart"),
        Step::Installing => format!("Installing {version}…"),
        Step::Failed(_) => "Update failed".to_owned(),
        _ => format!("{version} available"),
    }
}

/// How far the update is, in the prompt: "3.2 MB of 18.4 MB  17%".
fn figures(state: &State) -> String {
    let megabytes = |bytes: u64| format!("{:.1} MB", bytes as f64 / 1_000_000.0);
    match state.step {
        Step::Downloading {
            received,
            total: Some(total),
        } => format!(
            "{} of {}  {}",
            megabytes(received),
            megabytes(total),
            share(state).unwrap_or_default()
        ),
        Step::Downloading { received, .. } => megabytes(received),
        Step::Ready => "Installs on restart".to_owned(),
        Step::Installing => "Installing…".to_owned(),
        _ => String::new(),
    }
}

/// How much of the update is here: "42%".
fn share(state: &State) -> Option<String> {
    state
        .fraction()
        .map(|fraction| format!("{:.0}%", fraction * 100.0))
}

/// What changed: the notes' headings, their items behind a bullet, and
/// their paragraphs.
fn notes_view(notes: Option<&str>) -> View {
    let column = view().w_full().flex_col().p(PADDING).gap(NOTES_GAP);
    let blocks = notes.map(blocks).unwrap_or_default();
    if blocks.is_empty() {
        return column.child(
            text("No notes were published with this version.").text_color(theme::TEXT_MUTED),
        );
    }
    let line = |said: String| {
        text(said)
            .flex_1()
            .min_w(px(0.0))
            .line_height(NOTES_LINE)
            .selectable(true)
    };
    column.children(
        blocks
            .into_iter()
            .map(|block| match block {
                Block::Heading(said) => view()
                    .w_full()
                    .flex_row()
                    .child(line(said).font_weight(FontWeight::SEMIBOLD)),
                Block::Item(said) => view()
                    .w_full()
                    .flex_row()
                    .gap(NOTES_GAP)
                    .child(text("•").line_height(NOTES_LINE).text_color(theme::ACCENT))
                    .child(line(said)),
                Block::Text(said) => view()
                    .w_full()
                    .flex_row()
                    .child(line(said).text_color(theme::TEXT_MUTED)),
            })
            .collect::<Vec<_>>(),
    )
}

/// A block of the notes.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Block {
    Heading(String),
    Item(String),
    Text(String),
}

/// The blocks of `notes` (Markdown), a line each, without the marks.
fn blocks(notes: &str) -> Vec<Block> {
    notes
        .lines()
        .map(str::trim)
        // Blank lines, and rules.
        .filter(|line| !line.chars().all(|c| matches!(c, '-' | '*' | '_')))
        .map(|line| {
            if line.starts_with('#') {
                Block::Heading(inline(line.trim_start_matches('#').trim()))
            } else if let Some(item) = ["- ", "* ", "+ "]
                .iter()
                .find_map(|bullet| line.strip_prefix(bullet))
            {
                Block::Item(inline(item.trim()))
            } else {
                Block::Text(inline(line))
            }
        })
        .collect()
}

/// `text` without its emphasis and code marks, its links their text.
fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        let link = after[1..]
            .split_once("](")
            .and_then(|(label, tail)| tail.find(')').map(|close| (label, &tail[close + 1..])));
        match link {
            Some((label, tail)) => {
                out.push_str(label);
                rest = tail;
            }
            None => {
                out.push('[');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace("__", "").replace('`', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_read_as_headings_items_and_text_without_their_marks() {
        let notes = "## What's new\n\n- **Faster** scans\n* See [the docs](https://x.y/z) for `nsh`\n---\nThanks [all]!";
        assert_eq!(
            blocks(notes),
            [
                Block::Heading("What's new".into()),
                Block::Item("Faster scans".into()),
                Block::Item("See the docs for nsh".into()),
                Block::Text("Thanks [all]!".into()),
            ]
        );
    }
}
