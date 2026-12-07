//! Plain-text presentation of the core's read-only screen.
use manyui_core::Screen;

/// Render a screen as text. IDs are visible so a caller can use them explicitly.
pub fn render(screen: &Screen) -> String {
    let mut result = format!("{}\n", screen.title);
    for choice in &screen.choices {
        let availability = if choice.enabled { "" } else { " [unavailable]" };
        result.push_str(&format!(
            "- {} ({}){}\n",
            choice.label, choice.id, availability
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use manyui_core::Choice;

    #[test]
    fn displays_ids_and_disabled_choices() {
        let screen = Screen {
            id: "sample".into(),
            title: "Choose".into(),
            choices: vec![
                Choice {
                    id: "a".into(),
                    label: "First".into(),
                    enabled: true,
                },
                Choice {
                    id: "b".into(),
                    label: "Second".into(),
                    enabled: false,
                },
            ],
        };
        assert_eq!(
            render(&screen),
            "Choose\n- First (a)\n- Second (b) [unavailable]\n"
        );
    }
}
