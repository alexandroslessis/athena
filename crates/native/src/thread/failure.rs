//! A failed turn in plain words (CP12.12): what happened, what Athena did about it (tried again,
//! went to the fallback model) and what the user can do, with a button where there is one ("Open
//! Providers", "Retry"), and the provider's own text under "Details", with Copy.
//!
//! The sorting of provider errors is `athena_core::transcript::error_surface`, as the editor
//! agent's; the words are this interface's. A failure no provider made (a limit of the runtime, an
//! interrupted request) is a short sentence already and is shown as it is. "Retry" is the turn's
//! own ([`ThreadModel::retry`]), offered here instead of under the reply.
//!
//! t3code: none (its error is the raw text in a banner over the conversation).

use athena_core::transcript::error_surface;
use athena_llm::conversation::message::MessageErrorKind;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    assets::IconName,
    component::{ActiveTheme as _, Sizable as _, Size as KitSize},
    div,
    prelude::FluentBuilder as _,
    px,
};

use super::OpenScreen;
use super::cards;
use super::edge::{ICON_BOX, ICON_GAP};
use super::model::ThreadModel;
use crate::design::{
    Button,
    button::{self, Variant},
    details::details_toggle,
    icons::icon,
    tokens::{TextWeight as _, radius, text},
};
use crate::dev::ProbeExt as _;
use crate::theme::DesignTheme as _;

/// A provider's text this short and on one line needs no "Details".
const SHORT: usize = 160;

/// A failed turn, as it is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What happened.
    pub title: SharedString,
    /// What Athena did about it.
    pub did: Option<SharedString>,
    /// What the user can do.
    pub hint: Option<SharedString>,
    /// The provider's or the runtime's own text, under "Details"; empty when there is no more.
    pub raw: SharedString,
    /// Whether "Retry" is offered here.
    pub retry: bool,
    /// Whether "Open Providers" is.
    pub providers: bool,
}

/// What Athena did about a failure before the turn ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Did {
    /// The tries after the first.
    pub retries: usize,
    pub fell_back: bool,
}

impl Did {
    fn words(self) -> Option<SharedString> {
        let tried = (self.retries > 0).then(|| format!("Athena tried {} times.", self.retries + 1));
        let fell = self
            .fell_back
            .then(|| "It had switched to the fallback model.".to_string());
        let words: Vec<String> = tried.into_iter().chain(fell).collect();
        (!words.is_empty()).then(|| words.join(" ").into())
    }
}

impl Failure {
    /// The failure with the class `kind` (none: no provider made it) and the text `raw`.
    pub fn of(kind: Option<MessageErrorKind>, raw: &str, did: Did) -> Self {
        let raw = raw.trim();
        let Some(kind) = kind else {
            let short = !raw.is_empty() && !raw.contains('\n') && raw.chars().count() <= SHORT;
            return Self {
                title: if short {
                    raw.to_string().into()
                } else {
                    "The turn failed.".into()
                },
                did: did.words(),
                // How a long account begins is said in sight, as all of it was.
                hint: (!short).then(|| first_words(raw)).flatten(),
                raw: if short {
                    SharedString::default()
                } else {
                    raw.to_string().into()
                },
                retry: true,
                providers: false,
            };
        };
        let surface = error_surface(kind, raw);
        let (title, hint, retry, providers) = match surface.code {
            "auth" => (
                "The provider refused the API key.",
                "Check the key in Providers, then retry.",
                true,
                true,
            ),
            "billing" => (
                "The provider account is out of credit.",
                "Top up the account or pick another provider, then retry.",
                true,
                true,
            ),
            "rate_limit" if !surface.retryable => (
                "The provider's usage limit is reached.",
                "The limit resets on its own. Pick another provider to go on now.",
                true,
                true,
            ),
            "rate_limit" => (
                "The provider is limiting requests.",
                "Wait a moment, then retry.",
                true,
                false,
            ),
            "server_error" => (
                "The provider had an internal error.",
                "Wait a moment, then retry.",
                true,
                false,
            ),
            "timeout" => (
                "The provider could not be reached.",
                "Check the connection and the address in Providers, then retry.",
                true,
                true,
            ),
            // The same request fails the same way again.
            "context_overflow" => (
                "The conversation is too long for this model.",
                "Type /compact to shorten it, or start a new thread.",
                false,
                false,
            ),
            _ => (
                "The request failed.",
                "Retry, or pick another provider.",
                true,
                true,
            ),
        };
        Self {
            title: title.into(),
            did: did.words(),
            hint: Some(hint.into()),
            raw: raw.to_string().into(),
            retry,
            providers,
        }
    }

    /// Everything it says, as plain text (the right-click "Copy").
    pub fn plain(&self) -> String {
        [
            Some(&self.title),
            self.did.as_ref(),
            self.hint.as_ref(),
            Some(&self.raw).filter(|raw| !raw.is_empty()),
        ]
        .into_iter()
        .flatten()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n")
    }
}

/// How a long text begins: its first line, or as much of it as [`SHORT`] letters.
fn first_words(raw: &str) -> Option<SharedString> {
    let line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut words: String = line.chars().take(SHORT).collect();
    if words.len() < line.len() {
        words.push('\u{2026}');
    }
    Some(words.into())
}

/// The failure row `key`, with its "Details" `open` or not.
pub fn row(
    model: &Entity<ThreadModel>,
    key: u64,
    failure: &Failure,
    open: bool,
    cx: &App,
) -> AnyElement {
    let palette = cx.design_theme().palette;
    let mono = cx.theme().mono_font_family.clone();
    let block = cards::card_block(model, "notice", key, cx);
    let red = palette.destructive_foreground.hsla();
    let muted = palette.muted_foreground.hsla();
    let ix = key as usize;
    let line = |id: &'static str, part: &'static str, words: &SharedString| {
        div()
            .id((id, ix))
            .min_w_0()
            .child(block.text(part, words.clone()))
            .probe_text(words.clone())
    };
    // The newest turn's footer is what Retry re-runs.
    let footer = failure
        .retry
        .then(|| model.read(cx).retry_footer_of(key))
        .flatten();
    let actions = (failure.providers || footer.is_some() || !failure.raw.is_empty()).then(|| {
        let (retry, toggle) = (model.clone(), model.clone());
        div()
            .id(("failure-actions", ix))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pt(px(4.))
            .when(failure.providers, |d| {
                d.child(
                    Button::new(("failure-providers", ix), "Open Providers")
                        .variant(Variant::Outline)
                        .size(button::Size::Xs)
                        .on_click(|_, window, cx| {
                            let open = OpenScreen {
                                screen: "providers".into(),
                                target: String::new(),
                            };
                            window.dispatch_action(Box::new(open), cx);
                        }),
                )
            })
            .when_some(footer, |d, footer| {
                d.child(
                    Button::new(("failure-retry", ix), "Retry")
                        .icon(IconName::RotateCcw)
                        .variant(Variant::Outline)
                        .size(button::Size::Xs)
                        .on_click(move |_, _, cx| retry.update(cx, |m, cx| m.retry(footer, cx))),
                )
            })
            .when(!failure.raw.is_empty(), |d| {
                d.child(
                    details_toggle(("failure-details", ix), open, &palette)
                        // With no button before it, its pad lines up with the text above.
                        .when(!failure.providers && footer.is_none(), |d| d.ml(px(-4.)))
                        .on_click(move |_, _, cx| {
                            toggle.update(cx, |m, cx| m.toggle_notice(key, cx))
                        })
                        .probe(),
                )
            })
            .probe()
    });
    let raw = failure.raw.clone();
    let details = (open && !raw.is_empty()).then(|| {
        let copied = raw.clone();
        div()
            .id(("failure-raw", ix))
            .flex()
            .items_start()
            .gap(px(8.))
            .mt(px(4.))
            .p(px(8.))
            .rounded(radius::MD)
            .border_1()
            .border_color(palette.border.hsla())
            .text_color(muted)
            .text_size(text::XS.size())
            .line_height(text::XS.line_height())
            .child(
                div()
                    .id(("failure-raw-text", ix))
                    .flex_1()
                    .min_w_0()
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .font_family(mono)
                    .child(block.text("raw", raw))
                    .probe(),
            )
            .child(
                Button::new(("failure-copy", ix), "Copy")
                    .icon(IconName::Copy)
                    .variant(Variant::GhostMuted)
                    .size(button::Size::Xs)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()))
                    }),
            )
            .probe()
    });
    let whole = model.clone();
    let body = div()
        .id(("failure", ix))
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(text::SM.size())
        .line_height(text::SM.line_height())
        .child(
            div()
                .id(("failure-icon", ix))
                .w(px(ICON_BOX))
                .mr(px(ICON_GAP - 6.))
                .flex_shrink_0()
                // Centred on the first line at every text size (CP12.14, look 1).
                .h(text::SM.line_height())
                .flex()
                .items_center()
                .child(
                    icon(IconName::CircleAlert)
                        .with_size(KitSize::Size(px(14.)))
                        .text_color(red),
                )
                .probe(),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    line("failure-title", "title", &failure.title)
                        .weight_medium()
                        .text_color(red),
                )
                .when_some(failure.did.as_ref(), |d, did| {
                    d.child(line("failure-did", "did", did).text_color(muted))
                })
                .when_some(failure.hint.as_ref(), |d, hint| {
                    d.child(line("failure-hint", "hint", hint).text_color(muted))
                })
                .children(actions)
                .children(details),
        );
    crate::menu::copyable(body, move |cx| whole.read(cx).copy_text(key, cx))
        .probe()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use MessageErrorKind as K;

    #[core::prelude::v1::test]
    fn each_class_says_what_happened_and_offers_what_can_help() {
        for (kind, title, retry, providers) in [
            (K::Authentication, "refused the API key", true, true),
            (K::CreditsExhausted, "out of credit", true, true),
            (K::RateLimit, "limiting requests", true, false),
            (K::ServerError, "internal error", true, false),
            (K::Network, "could not be reached", true, true),
            (K::ContextLengthExceeded, "too long", false, false),
            (K::Other, "request failed", true, true),
        ] {
            let failure = Failure::of(Some(kind), "please try again in 1s", Did::default());
            assert!(failure.title.contains(title), "{kind:?}: {}", failure.title);
            assert_eq!((failure.retry, failure.providers), (retry, providers), "{kind:?}");
            assert!(failure.hint.is_some(), "{kind:?}");
            assert_eq!(failure.raw.as_ref(), "please try again in 1s");
            assert_eq!(failure.did, None);
        }
    }

    #[core::prelude::v1::test]
    fn what_athena_did_is_said() {
        let did = Did {
            retries: 3,
            fell_back: true,
        };
        let failure = Failure::of(Some(K::ServerError), "busy", did);
        assert_eq!(
            failure.did.as_deref(),
            Some("Athena tried 4 times. It had switched to the fallback model.")
        );
        assert!(failure.plain().ends_with("busy"), "{}", failure.plain());
    }

    #[core::prelude::v1::test]
    fn a_failure_no_provider_made_is_shown_as_it_is_when_short() {
        let failure = Failure::of(None, "The turn hit its step limit.", Did::default());
        assert_eq!(failure.title.as_ref(), "The turn hit its step limit.");
        assert!(failure.raw.is_empty());
        let failure = Failure::of(None, "panicked at\nsrc/x.rs", Did::default());
        assert_eq!(failure.title.as_ref(), "The turn failed.");
        assert_eq!(failure.hint.as_deref(), Some("panicked at"), "said without Details");
        assert_eq!(failure.raw.as_ref(), "panicked at\nsrc/x.rs");
        let long = "x".repeat(SHORT + 1);
        let failure = Failure::of(None, &long, Did::default());
        assert_eq!(failure.hint, Some(format!("{}\u{2026}", "x".repeat(SHORT)).into()));
        assert_eq!(failure.raw.as_ref(), long);
        assert_eq!(Failure::of(None, "", Did::default()).title.as_ref(), "The turn failed.");
    }
}
