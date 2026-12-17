//! **Campaign memory**: facts named `Campaign.<something>` outlive their level. A level
//! that is won hands them on to the next (a lost level starts again from what it was given),
//! and the run is saved between levels to [`SAVE_FILE`], so Continue on the menu picks it
//! up at the level it reached, with its coins and its memory.
//!
//! Every level also gets `CampaignLevel` (1-based) and `CampaignContinued` (true when this
//! run was loaded from the save).

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use turbofacts::fact_value::FactValue;
use turbofacts::facts_resource::Facts;
use turbofacts::keys;

use super::{Campaign, CampaignChoice, Intermission};
use crate::general::systems::coin_system::TeamWallet;

/// Where the run in progress is saved, at the project root beside the settings.
pub const SAVE_FILE: &str = "campaign-save.ron";

/// A campaign run between levels.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct CampaignSave {
    /// The campaign's folder name (`CampaignChoice`).
    pub campaign: String,
    /// The level to play next, 0-based.
    pub level: usize,
    pub coins: u32,
    /// The `Campaign.*` facts.
    #[serde(default)]
    pub facts: BTreeMap<String, FactValue>,
}

impl CampaignSave {
    /// The save, if there is one and it reads.
    pub fn read() -> Option<Self> {
        let text = std::fs::read_to_string(SAVE_FILE).ok()?;
        ron::from_str(&text)
            .inspect_err(|e| warn!("{SAVE_FILE}: {e}"))
            .ok()
    }

    /// The save of campaign `name`, if there is one.
    pub fn of(name: &str) -> Option<Self> {
        Self::read().filter(|save| save.campaign == name)
    }

    fn write(&self) {
        let written = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| e.to_string())
            .and_then(|text| std::fs::write(SAVE_FILE, text).map_err(|e| e.to_string()));
        if let Err(e) = written {
            warn!("could not save the campaign to {SAVE_FILE}: {e}");
        }
    }

    fn remove() {
        if std::path::Path::new(SAVE_FILE).exists()
            && let Err(e) = std::fs::remove_file(SAVE_FILE)
        {
            warn!("could not remove {SAVE_FILE}: {e}");
        }
    }
}

/// The facts a level hands on: those with the `Campaign.` prefix that can be saved.
pub fn remembered(facts: &Facts) -> BTreeMap<String, FactValue> {
    facts
        .iter()
        .filter(|(key, value)| key.starts_with(keys::CAMPAIGN_PREFIX) && value.is_persistable())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

impl Campaign {
    /// Give a new level's facts what the campaign remembers, over its stories' own starting
    /// values (silently, like those).
    pub fn seed(&self, facts: &mut Facts) {
        facts.silent(|f| {
            for (key, value) in &self.memory {
                f.apply_value(key, value.clone());
            }
            f.set_int(
                keys::CAMPAIGN_LEVEL,
                i64::try_from(self.current.saturating_add(1)).unwrap_or(i64::MAX),
            );
            f.set_bool(keys::CAMPAIGN_CONTINUED, self.continued);
        });
    }

    /// Pick the run up from `save`.
    pub fn resume(&mut self, save: CampaignSave) {
        self.go_to(save.level.saturating_add(1));
        self.memory = save.facts;
        self.continued = true;
        // The intro belongs to the start of a run.
        self.intro_seen = true;
    }
}

/// Continue was chosen on the menu: the player setup resumes the saved run.
#[derive(Resource)]
pub struct ContinueRun;

/// The card between levels is up: a won level's memory goes on, and the run is saved (or,
/// after the last level, the save goes). A playtest from the campaign editor saves nothing.
pub fn remember_the_level(
    intermission: Res<Intermission>,
    facts: Res<Facts>,
    wallet: Res<TeamWallet>,
    choice: Res<CampaignChoice>,
    from_editor: Option<Res<crate::campaign_editor::play::PlayingFromEditor>>,
    mut campaign: ResMut<Campaign>,
) {
    match *intermission {
        Intermission::Retry => {}
        Intermission::NextLevel => {
            campaign.memory = remembered(&facts);
            if from_editor.is_none() {
                CampaignSave {
                    campaign: choice.0.clone(),
                    level: campaign.current,
                    coins: wallet.coins,
                    facts: campaign.memory.clone(),
                }
                .write();
            }
        }
        Intermission::Victory => {
            if from_editor.is_none() {
                CampaignSave::remove();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::{CampaignFile, CampaignLevel};

    fn three_levels() -> Campaign {
        Campaign {
            file: CampaignFile {
                levels: (1..=3)
                    .map(|n| CampaignLevel {
                        map: format!("l{n}.map"),
                        title: String::new(),
                        tagline: String::new(),
                    })
                    .collect(),
                ..CampaignFile::default()
            },
            ..Campaign::default()
        }
    }

    #[test]
    fn only_campaign_facts_are_remembered() {
        let mut facts = Facts::default();
        facts.set_bool("Campaign.DogSaved", true);
        facts.set_int("Campaign.Favours", 2);
        facts.set_bool("Destroyed.gate", true);
        facts.add_to_text_list("Campaign.List", "not saved");
        let memory = remembered(&facts);
        assert_eq!(
            memory.keys().collect::<Vec<_>>(),
            ["Campaign.DogSaved", "Campaign.Favours"]
        );
    }

    #[test]
    fn a_new_level_starts_with_the_memory_over_its_own_values() {
        let mut campaign = three_levels();
        campaign.current = 1;
        campaign.memory = BTreeMap::from([("Campaign.DogSaved".into(), FactValue::Bool(true))]);
        let mut facts = Facts::default();
        facts.set_bool("Campaign.DogSaved", false);
        campaign.seed(&mut facts);
        assert!(facts.bool("Campaign.DogSaved"));
        assert_eq!(facts.int(keys::CAMPAIGN_LEVEL), 2);
        assert!(!facts.bool(keys::CAMPAIGN_CONTINUED));
    }

    #[test]
    fn a_save_resumes_at_its_level_with_its_memory() {
        let save = CampaignSave {
            campaign: "gis".into(),
            level: 2,
            coins: 40,
            facts: BTreeMap::from([("Campaign.Favours".into(), FactValue::Int(3))]),
        };
        let text = ron::ser::to_string_pretty(&save, ron::ser::PrettyConfig::default()).unwrap();
        assert_eq!(ron::from_str::<CampaignSave>(&text).unwrap(), save);

        let mut campaign = three_levels();
        campaign.resume(save);
        assert_eq!(campaign.current, 2);
        assert!(campaign.continued && campaign.intro_seen);
        let mut facts = Facts::default();
        campaign.seed(&mut facts);
        assert_eq!(facts.int("Campaign.Favours"), 3);
        assert!(facts.bool(keys::CAMPAIGN_CONTINUED));
    }
}
