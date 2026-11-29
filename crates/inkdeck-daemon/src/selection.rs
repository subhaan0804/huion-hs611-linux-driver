//! Decides which profile is in use.

use inkdeck_core::config::Settings;

/// App rules take precedence over the profile chosen by hand. Choosing another profile while a
/// rule applies overrides the rule until a different app gets focus.
#[derive(Debug, Default)]
pub struct Selection {
    focused: Option<String>,
    override_rule: Option<String>,
}

impl Selection {
    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    pub fn focus(&mut self, app_id: String) {
        if self.focused.as_ref() != Some(&app_id) {
            self.override_rule = None;
            self.focused = Some(app_id);
        }
    }

    /// The profile to use, skipping any that do not exist.
    pub fn current<'a>(
        &'a self,
        settings: &'a Settings,
        exists: impl Fn(&str) -> bool,
    ) -> Option<&'a str> {
        let candidates = [
            self.override_rule.as_deref(),
            self.rule(settings, &exists),
            Some(settings.active_profile.as_str()),
        ];
        candidates.into_iter().flatten().find(|id| exists(id))
    }

    /// Chooses a profile by hand. Returns true if the settings changed and need saving.
    pub fn choose(
        &mut self,
        id: &str,
        settings: &mut Settings,
        exists: impl Fn(&str) -> bool,
    ) -> bool {
        if self.rule(settings, &exists).is_some() {
            self.override_rule = Some(id.to_owned());
            return false;
        }
        let changed = settings.active_profile != id;
        settings.active_profile = id.to_owned();
        changed
    }

    fn rule<'a>(&self, settings: &'a Settings, exists: &impl Fn(&str) -> bool) -> Option<&'a str> {
        settings
            .profile_for_app(self.focused.as_deref()?)
            .filter(|id| exists(id))
    }
}

/// The profile that `target` (`next`, `previous` or an ID) refers to. `ids` must be in order.
pub fn resolve<'a>(target: &str, current: &str, ids: &[&'a str]) -> Option<&'a str> {
    let count = ids.len();
    let position = ids.iter().position(|id| *id == current);
    let index = match (target, position) {
        ("next", Some(i)) => (i + 1) % count,
        ("previous", Some(i)) => (i + count - 1) % count,
        ("next" | "previous", None) => 0,
        (id, _) => ids.iter().position(|other| *other == id)?,
    };
    ids.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdeck_core::config::AppRule;

    fn settings() -> Settings {
        let rule = |app: &str, profile: &str| AppRule {
            app_id: app.into(),
            profile: profile.into(),
        };
        Settings {
            app_rules: vec![rule("krita", "paint"), rule("gimp", "missing")],
            ..Settings::default()
        }
    }

    fn exists(id: &str) -> bool {
        id != "missing"
    }

    #[test]
    fn rules_apply_only_while_their_app_has_focus() {
        let (settings, mut selection) = (settings(), Selection::default());
        assert_eq!(selection.current(&settings, exists), Some("default"));
        selection.focus("krita".into());
        assert_eq!(selection.current(&settings, exists), Some("paint"));
        selection.focus("gimp".into());
        assert_eq!(selection.current(&settings, exists), Some("default"));
    }

    #[test]
    fn a_manual_choice_overrides_a_rule_until_focus_changes() {
        let (mut settings, mut selection) = (settings(), Selection::default());
        selection.focus("krita".into());
        assert!(!selection.choose("other", &mut settings, exists));
        selection.focus("krita".into());
        assert_eq!(selection.current(&settings, exists), Some("other"));
        selection.focus("firefox".into());
        assert_eq!(selection.current(&settings, exists), Some("default"));
        assert!(selection.choose("other", &mut settings, exists));
        assert_eq!(selection.current(&settings, exists), Some("other"));
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let ids = ["a", "b", "c"];
        assert_eq!(resolve("next", "c", &ids), Some("a"));
        assert_eq!(resolve("previous", "a", &ids), Some("c"));
        assert_eq!(resolve("next", "deleted", &ids), Some("a"));
        assert_eq!(resolve("b", "a", &ids), Some("b"));
        assert_eq!(resolve("x", "a", &ids), None);
        assert_eq!(resolve("next", "a", &[]), None);
    }
}
