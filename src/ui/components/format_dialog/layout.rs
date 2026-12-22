//! The stick drawn under the drive as one rectangle cut into its partitions, each by its
//! share of the disk, as Disk Management draws a disk; what the format erases is tinted
//! like the warning.
use crate::ui::app::drive_format::FormatPrompt;
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::format::format_size;
use crate::ui::i18n::{I18n, Message};
use crate::ui::theme::OxydeTheme;
use gpui::{prelude::*, *};
use oxyde_platform_api::commands::volume_format::layout::{slots, DiskPartition, Slot};

/// What a partition box reads first: its volume's name, else its table name.
fn title(partition: &DiskPartition, i18n: &I18n) -> String {
    match (&partition.letter, partition.label.is_empty()) {
        (Some(letter), false) => format!("{} ({letter})", partition.label),
        (Some(letter), true) => letter.clone(),
        (None, false) => partition.label.clone(),
        (None, true) if !partition.name.is_empty() => partition.name.clone(),
        (None, true) => i18n.text(Message::FormatLayoutPartition).to_string(),
    }
}

/// The bar once the partitions are read, its empty frame while they are.
pub(super) fn bar(prompt: &FormatPrompt, i18n: &I18n, theme: OxydeTheme) -> Option<Div> {
    let Some(target) = &prompt.target else {
        return prompt.read_error.is_none().then(|| frame(theme));
    };
    if target.partitions.is_empty() {
        return None;
    }
    let slots = slots(target.disk_bytes, &target.partitions);
    let total = slots.iter().map(Slot::bytes).sum::<u64>().max(1) as f32;
    // A whole-disk reset erases every partition, a format only its own.
    let reset = prompt.partitions.is_some();
    let language = i18n.language();
    let boxes = slots.iter().enumerate().map(|(index, slot)| {
        let size = format_size(slot.bytes(), false, true, language);
        let (heading, detail, erased) = match slot {
            Slot::Partition(partition) => {
                let detail = match &partition.file_system {
                    Some(system) => format!("{size} · {system}"),
                    None => size,
                };
                (title(partition, i18n), detail, reset || partition.current)
            }
            Slot::Free(_) => (
                i18n.text(Message::FormatLayoutFree).to_string(),
                size,
                false,
            ),
        };
        let free = matches!(slot, Slot::Free(_));
        // A narrow partition cuts its text: the tooltip gives it whole.
        let tooltip = Tooltip::with_meta(heading.clone(), detail.clone());
        div()
            .id(("format-layout", index))
            .native_tooltip(tooltip)
            .flex()
            .flex_col()
            .justify_center()
            .flex_basis(relative(slot.bytes() as f32 / total))
            .flex_shrink(1.0)
            .min_w(rems(3.0))
            .px(rems(0.5))
            .overflow_hidden()
            // A line between two partitions cuts the rectangle.
            .when(index > 0, |this| {
                this.border_l_1().border_color(theme.border)
            })
            .map(|this| {
                if erased {
                    this.bg(theme.warning_background)
                        .text_color(theme.warning_text)
                } else if free {
                    this.text_color(theme.text_muted)
                } else {
                    this.bg(theme.badge_surface).text_color(theme.text)
                }
            })
            .child(
                div()
                    .text_size(rems(0.75))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(heading),
            )
            .child(
                div()
                    .text_size(rems(0.6875))
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(!erased, |this| this.text_color(theme.text_muted))
                    .child(detail),
            )
    });
    Some(frame(theme).children(boxes))
}

fn frame(theme: OxydeTheme) -> Div {
    div()
        .flex()
        .w_full()
        .h(rems(3.0))
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
}
