//! The pages of the app. Each one draws the model and edits the draft in it.

pub mod diagnostics;
pub mod mapping;
pub mod pen;
pub mod profiles;
pub mod settings;
pub mod tablet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Tablet,
    Pen,
    Mapping,
    Profiles,
    Settings,
    Diagnostics,
}

impl Page {
    pub const ALL: [Self; 6] = [
        Self::Tablet,
        Self::Pen,
        Self::Mapping,
        Self::Profiles,
        Self::Settings,
        Self::Diagnostics,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tablet => "Tablet",
            Self::Pen => "Pen",
            Self::Mapping => "Mapping",
            Self::Profiles => "Profiles",
            Self::Settings => "Settings",
            Self::Diagnostics => "Diagnostics",
        }
    }

    /// Pages for fine control, shown only with advanced options on.
    pub fn is_advanced(self) -> bool {
        matches!(self, Self::Profiles | Self::Diagnostics)
    }

    /// Whether the page shows pen and raw report events.
    pub fn is_live(self) -> bool {
        matches!(self, Self::Pen | Self::Diagnostics)
    }
}
