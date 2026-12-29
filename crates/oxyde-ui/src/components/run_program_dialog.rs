//! Asks what to do with a program being opened: run it, run it in a terminal, display its
//! text or nothing. « Cancel » holds the keyboard first: Enter runs nothing by accident.
use crate::app::run_program::{shown_command, RunAnswer};
use crate::app::OxydeApp;
use crate::components::{
    confirmation::{self, Tone},
    dialog,
    modal::Modal,
};
use crate::elements::button::ButtonVariant;
use crate::format::display_paths;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::platform::{undisguised, ProgramKind, ProgramTerminal, RunBlock};
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;
use oxyde_core::utils::path_text::display;

pub(crate) const ICON: &str = "icons/play.svg";

pub(crate) fn render(
    app: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let Some(prompt) = app.run_program.as_ref() else {
        return div();
    };
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let program = &prompt.program;
    let item = oxyde_core::utils::path_text::decode(&prompt.path);
    let name = item.file_name().unwrap_or(item.as_os_str());
    let mut named = FluentArgs::new();
    named.set("name", undisguised(&display(&name.to_string_lossy())));
    let question = match program.kind {
        ProgramKind::Binary => Message::RunProgramBinary,
        ProgramKind::AppImage => Message::RunProgramAppImage,
        ProgramKind::Script => Message::RunProgramScript,
        ProgramKind::DesktopEntry => Message::RunProgramLauncher,
    };
    let mut details = Vec::new();
    if let Some(folder) = item.parent() {
        let mut place = FluentArgs::new();
        place.set(
            "value",
            undisguised(&display_paths(&folder.to_string_lossy())),
        );
        details.push(confirmation::detail(
            i18n.text_with_args(Message::TooltipLocation, &place),
            theme,
        ));
    }
    // A launcher's name can lie: it is shown beside what runs, and where.
    if let Some(launch) = &program.launch {
        let valued = |message, value: &str| {
            let mut args = FluentArgs::new();
            args.set("value", undisguised(value));
            confirmation::detail(i18n.text_with_args(message, &args), theme)
        };
        if !launch.name.is_empty() {
            details.push(valued(Message::RunProgramName, &launch.name));
        }
        details.push(
            confirmation::panel(theme, theme.accent, i18n.text(Message::RunProgramCommand))
                .child(
                    div()
                        .min_w_0()
                        .font_family("JetBrains Mono")
                        .child(shown_command(&launch.arguments)),
                )
                .into_any_element(),
        );
        if let Some(folder) = &launch.folder {
            details.push(valued(Message::RunProgramFolder, folder));
        }
    }
    let explanation = match program.blocked {
        Some(RunBlock::NoExecVolume) => Some(Message::RunProgramNoExec),
        Some(RunBlock::ReadOnlyVolume) => Some(Message::RunProgramReadOnly),
        Some(RunBlock::Permission) => Some(Message::RunProgramNotAllowed),
        None => program
            .needs_permission
            .then_some(Message::RunProgramPermission),
    };
    if let Some(explanation) = explanation {
        details.push(
            div()
                .mt(rems(0.5))
                .child(confirmation::detail(i18n.text(explanation), theme))
                .into_any_element(),
        );
    }

    let runs = program.blocked.is_none();
    let answer = |answer: RunAnswer| {
        let handle = handle.clone();
        move |_: &mut Window, cx: &mut App| {
            handle.update(cx, |app, cx| app.answer_run_program(answer, cx))
        }
    };
    let mut order = vec![prompt.cancel.clone()];
    let title = if runs {
        Message::RunProgramTitle
    } else {
        Message::RunProgramBlockedTitle
    };
    let mut modal = Modal::new(
        "run-program",
        i18n.text(title),
        confirmation::body(
            ICON,
            Tone::Neutral,
            i18n.text_with_args(question, &named),
            details,
            None,
            theme,
        ),
    )
    .title_icon(ICON)
    .on_close(answer(RunAnswer::Cancel))
    .button(
        dialog::button(
            "run-program-cancel",
            i18n.text(Message::Cancel),
            ButtonVariant::Secondary,
        )
        .focus(&prompt.cancel)
        .on_press(answer(RunAnswer::Cancel)),
    );
    if program.is_text() {
        order.push(prompt.show.clone());
        modal = modal.button(
            dialog::button(
                "run-program-show",
                i18n.text(Message::RunProgramDisplay),
                ButtonVariant::Secondary,
            )
            .focus(&prompt.show)
            .on_press(answer(RunAnswer::Show)),
        );
    }
    if runs && program.terminal != ProgramTerminal::Never {
        // Required, it is the one way to run it.
        let required = program.terminal == ProgramTerminal::Required;
        order.push(prompt.terminal.clone());
        modal = modal.button(
            dialog::button(
                "run-program-terminal",
                i18n.text(Message::RunProgramTerminal),
                if required {
                    Tone::Neutral.variant()
                } else {
                    ButtonVariant::Secondary
                },
            )
            .focus(&prompt.terminal)
            .on_press(answer(RunAnswer::Terminal)),
        );
    }
    if runs && program.terminal != ProgramTerminal::Required {
        order.push(prompt.run.clone());
        let label = if program.needs_permission {
            Message::RunProgramAllowRun
        } else {
            Message::RunProgramRun
        };
        modal = modal.button(
            dialog::button("run-program-run", i18n.text(label), Tone::Neutral.variant())
                .focus(&prompt.run)
                .on_press(answer(RunAnswer::Run)),
        );
    }
    let cancel = answer(RunAnswer::Cancel);
    div()
        .absolute()
        .inset_0()
        .on_key_down(move |event, window, cx| {
            match event.keystroke.key.as_str() {
                "escape" => cancel(window, cx),
                "tab" => dialog::cycle(&order, event.keystroke.modifiers.shift, window, cx),
                _ => {}
            }
            cx.stop_propagation();
        })
        .child(modal)
}
