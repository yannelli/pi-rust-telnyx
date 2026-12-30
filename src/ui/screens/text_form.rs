use pi_ext_sdk::KeyInput;

use crate::ui::card::Hint;
use crate::ui::field::TextField;
use crate::ui::keys::pressed;
use crate::ui::paint::Tone;
use crate::ui::screen::{Cx, Screen, Step};

type Submit = Box<dyn FnMut(&str, &mut Cx) -> Step + Send>;

/// One text field on its own screen. Enter hands a valid value to `submit`.
pub struct TextForm {
    title: String,
    field: TextField,
    help: Option<&'static str>,
    submit: Submit,
}

impl TextForm {
    pub fn new(
        title: impl Into<String>,
        field: TextField,
        submit: impl FnMut(&str, &mut Cx) -> Step + Send + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            field,
            help: None,
            submit: Box::new(submit),
        }
    }

    pub fn help(mut self, help: &'static str) -> Self {
        self.help = Some(help);
        self
    }
}

impl Screen for TextForm {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn body(&mut self, cx: &Cx, width: usize) -> Vec<String> {
        let mut lines = self.field.draw(&cx.paint, true, width);
        // The field itself shows no error while it is empty.
        if let Some(error) = self.field.error().filter(|_| self.field.text().is_empty()) {
            lines.push(String::new());
            lines.push(cx.paint.error(&format!("✕ {error}")));
        }
        if let Some(help) = self.help {
            lines.push(String::new());
            lines.extend(cx.paint.paragraph(Tone::Muted, help, width));
        }
        lines
    }

    fn hints(&self, _cx: &Cx) -> Vec<Hint> {
        vec![("enter", "save"), ("esc", "cancel")]
    }

    fn key(&mut self, cx: &mut Cx, input: &KeyInput) -> Step {
        if cx.keys.is_cancel(input) {
            return Step::Pop;
        }
        if !pressed(input, "enter") {
            self.field.key(input);
            return Step::Stay;
        }
        if !self.field.is_valid() {
            return Step::Stay;
        }
        (self.submit)(self.field.text(), cx)
    }
}
