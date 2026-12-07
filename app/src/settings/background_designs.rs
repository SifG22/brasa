//! Background designs: images the user cropped to show behind Brasa, each with how strongly it
//! shows and the theme it goes with.

use std::path::PathBuf;

use brasa_core::ui::theme::Image;
use brasa_errors::report_if_error;
use brasaui::assets::asset_cache::AssetSource;
use brasaui::{AppContext, ModelContext, SingletonEntity};
use serde::{Deserialize, Serialize};
use settings::macros::define_settings_group;
use settings::{Setting as _, SupportedPlatforms, SyncToCloud};

use crate::themes::theme::ThemeKind;

/// How strongly a new design's image shows through Brasa's background, out of 100.
pub const DEFAULT_STRENGTH: u8 = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(description = "An image shown behind Brasa, with how it looks.")]
pub struct BackgroundDesign {
    #[schemars(description = "The name shown under the design.")]
    pub name: String,
    #[schemars(description = "The image, already cropped.")]
    pub image: PathBuf,
    #[schemars(
        description = "How strongly the image shows through Brasa's background, from 0 to 100."
    )]
    pub strength: u8,
    #[serde(default)]
    #[schemars(description = "The theme the design goes with.")]
    pub theme: Option<ThemeKind>,
}

impl settings_value::SettingsValue for BackgroundDesign {}

define_settings_group!(BackgroundDesignSettings, settings: [
    designs: BackgroundDesigns {
        type: Vec<BackgroundDesign>,
        default: Vec::new(),
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "appearance.background.designs",
        description: "Images cropped to show behind Brasa, each with how it looks.",
    },
    active_design: ActiveBackgroundDesign {
        type: Option<usize>,
        default: None,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "appearance.background.active_design",
        description: "Which background design shows, counting from 0; unset, none does.",
    },
]);

impl BackgroundDesignSettings {
    /// The design that shows, with its position.
    pub fn active(&self) -> Option<(usize, &BackgroundDesign)> {
        let index = (*self.active_design.value())?;
        self.designs
            .value()
            .get(index)
            .map(|design| (index, design))
    }

    /// Keeps `image` as a new design that goes with `theme`, and shows it.
    pub fn add(&mut self, image: PathBuf, theme: ThemeKind, ctx: &mut ModelContext<Self>) {
        let mut designs = self.designs.value().clone();
        designs.push(BackgroundDesign {
            name: next_design_name(&designs),
            image,
            strength: DEFAULT_STRENGTH,
            theme: Some(theme),
        });
        let index = designs.len() - 1;
        report_if_error!(self.designs.set_value(designs, ctx));
        report_if_error!(self.active_design.set_value(Some(index), ctx));
    }

    /// Shows the design at `index`, or none.
    pub fn activate(&mut self, index: Option<usize>, ctx: &mut ModelContext<Self>) {
        let index = index.filter(|index| *index < self.designs.value().len());
        if *self.active_design.value() != index {
            report_if_error!(self.active_design.set_value(index, ctx));
        }
    }

    /// Forgets the design at `index` and returns it.
    pub fn remove(
        &mut self,
        index: usize,
        ctx: &mut ModelContext<Self>,
    ) -> Option<BackgroundDesign> {
        let mut designs = self.designs.value().clone();
        if index >= designs.len() {
            return None;
        }
        let removed = designs.remove(index);
        let active = match *self.active_design.value() {
            Some(active) if active == index => None,
            Some(active) if active > index => Some(active - 1),
            other => other,
        };
        report_if_error!(self.designs.set_value(designs, ctx));
        report_if_error!(self.active_design.set_value(active, ctx));
        Some(removed)
    }

    pub fn set_active_strength(&mut self, strength: u8, ctx: &mut ModelContext<Self>) {
        self.update_active(ctx, |design| design.strength = strength.min(100));
    }

    /// Makes the design that shows go with `theme`, so it comes back with the theme last used.
    pub fn remember_theme(&mut self, theme: ThemeKind, ctx: &mut ModelContext<Self>) {
        self.update_active(ctx, |design| design.theme = Some(theme));
    }

    fn update_active(
        &mut self,
        ctx: &mut ModelContext<Self>,
        change: impl FnOnce(&mut BackgroundDesign),
    ) {
        let Some(index) = *self.active_design.value() else {
            return;
        };
        let mut designs = self.designs.value().clone();
        let Some(design) = designs.get_mut(index) else {
            return;
        };
        let before = design.clone();
        change(design);
        if *design != before {
            report_if_error!(self.designs.set_value(designs, ctx));
        }
    }
}

/// The first "Design N" that no design is called yet.
fn next_design_name(designs: &[BackgroundDesign]) -> String {
    (1..)
        .map(|number| format!("Design {number}"))
        .find(|name| designs.iter().all(|design| design.name != *name))
        .expect("there are always names left")
}

/// Where cropped background images are kept.
pub fn background_designs_dir() -> PathBuf {
    brasa_core::paths::data_dir().join("backgrounds")
}

/// The image of the design that shows, if its file is still there.
pub fn active_background_image(app: &AppContext) -> Option<Image> {
    let (_, design) = BackgroundDesignSettings::as_ref(app).active()?;
    design.image.is_file().then(|| Image {
        source: AssetSource::LocalFile {
            path: design.image.to_string_lossy().into_owned(),
            content_version: None,
        },
        opacity: design.strength.min(100),
    })
}

#[cfg(test)]
#[path = "background_designs_tests.rs"]
mod tests;
