use crate::assets::asset_definition::{AssetDefinition, ModelType};
use bevy::prelude::Resource;

pub const MAX_PLAYERS: usize = 4;

/// Which physical device a player slot is driven by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputDevice {
    Keyboard,
    /// Index into the connected-gamepad list, in the order Bevy reports them.
    Gamepad(usize),
}

#[derive(Clone, PartialEq, Eq)]
pub enum SlotState {
    Empty,
    Selecting { def_index: usize },
    Confirmed { def_path: String },
}

/// Player characters the setup screen doesn't offer (the character editor's test model).
const NOT_OFFERED: &[&str] = &["amy"];

/// Which row of the setup screen the keyboard's left / right changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SetupRow {
    Campaign,
    Level,
    /// Keyboard player's model.
    #[default]
    Players,
}

impl SetupRow {
    const ORDER: [Self; 3] = [Self::Campaign, Self::Level, Self::Players];

    /// The row above (`-1`) or below (`1`), stopping at the ends.
    pub fn step(self, by: i32) -> Self {
        let at = Self::ORDER.iter().position(|r| *r == self).unwrap_or(0);
        let to = if by < 0 {
            at.saturating_sub(1)
        } else {
            (at + 1).min(Self::ORDER.len() - 1)
        };
        Self::ORDER.get(to).copied().unwrap_or_default()
    }
}

/// The campaign and level to start on (for testing: any level of any campaign).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelPick {
    /// Every campaign (`campaign::campaign_names`).
    pub campaigns: Vec<String>,
    pub campaign: usize,
    /// The picked campaign's level titles.
    pub levels: Vec<String>,
    pub level: usize,
}

impl LevelPick {
    /// Starting from campaign `name` at level `level` (0-based).
    pub fn new(campaigns: Vec<String>, name: &str, level: usize, levels: Vec<String>) -> Self {
        let campaign = campaigns.iter().position(|c| c == name).unwrap_or(0);
        let level = level.min(levels.len().saturating_sub(1));
        Self {
            campaigns,
            campaign,
            levels,
            level,
        }
    }

    pub fn campaign_name(&self) -> &str {
        self.campaigns.get(self.campaign).map_or("", String::as_str)
    }

    /// Another campaign, `by` along (wrapping); its levels from `titles`, from level 1.
    pub fn cycle_campaign(&mut self, by: i32, titles: impl Fn(&str) -> Vec<String>) {
        self.campaign = wrap(self.campaign, by, self.campaigns.len());
        self.levels = titles(self.campaign_name());
        self.level = 0;
    }

    pub fn cycle_level(&mut self, by: i32) {
        self.level = wrap(self.level, by, self.levels.len());
    }

    pub fn campaign_line(&self) -> String {
        if self.campaigns.is_empty() {
            return "(no campaigns)".into();
        }
        format!(
            "{}  ({} of {})",
            self.campaign_name(),
            self.campaign + 1,
            self.campaigns.len()
        )
    }

    pub fn level_line(&self) -> String {
        match self.levels.get(self.level) {
            Some(title) => format!("{}: {title}  (of {})", self.level + 1, self.levels.len()),
            None => "(no levels)".into(),
        }
    }
}

fn wrap(at: usize, by: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let (len, at) = (
        i64::try_from(len).unwrap_or(1),
        i64::try_from(at).unwrap_or(0),
    );
    usize::try_from((at + i64::from(by)).rem_euclid(len)).unwrap_or(0)
}

/// `--setup N`: this many slots are joined when the screen opens.
#[derive(Resource)]
pub struct JoinedAtStart(pub usize);

#[derive(Resource)]
pub struct PlayerSetupState {
    devices: Vec<InputDevice>,
    pub slots: [SlotState; MAX_PLAYERS],
    /// All Player-typed def paths found in assets/defs/.
    pub player_defs: Vec<String>,
    pub pick: LevelPick,
    pub row: SetupRow,
    pub dirty: bool,
}

impl Default for PlayerSetupState {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            slots: std::array::from_fn(|_| SlotState::Empty),
            player_defs: scan_player_defs(),
            pick: LevelPick::default(),
            row: SetupRow::default(),
            dirty: true,
        }
    }
}

impl PlayerSetupState {
    pub fn slot_for(&self, device: InputDevice) -> Option<usize> {
        self.devices.iter().position(|d| *d == device)
    }

    /// Claim the next card in join order, including preselected --setup cards.
    pub fn advance(&mut self, device: InputDevice) -> bool {
        if let Some(slot) = self.slot_for(device) {
            if matches!(self.slots.get(slot), Some(SlotState::Confirmed { .. })) {
                return true;
            }
            self.confirm(slot);
        } else if self.devices.len() < MAX_PLAYERS {
            self.join(self.devices.len());
            self.devices.push(device);
            self.dirty = true;
        }
        false
    }

    /// Starts on the first character nobody else has.
    pub fn join(&mut self, slot: usize) {
        let taken: Vec<&str> = (0..MAX_PLAYERS)
            .filter_map(|s| Some(self.shown(s)?.0))
            .collect();
        let def_index = self
            .player_defs
            .iter()
            .position(|path| !taken.contains(&path.as_str()))
            .unwrap_or(0);
        let Some(state) = self.slots.get_mut(slot) else {
            return;
        };
        if *state == SlotState::Empty {
            *state = SlotState::Selecting { def_index };
            self.dirty = true;
        }
    }

    pub fn confirm(&mut self, slot: usize) {
        let Some(state) = self.slots.get_mut(slot) else {
            return;
        };
        if let SlotState::Selecting { def_index } = *state {
            let path = self.player_defs.get(def_index).cloned().unwrap_or_default();
            *state = SlotState::Confirmed { def_path: path };
            self.dirty = true;
        }
    }

    pub fn cycle_next(&mut self, slot: usize) {
        if self.player_defs.is_empty() {
            return;
        }
        let Some(state) = self.slots.get_mut(slot) else {
            return;
        };
        if let SlotState::Selecting { def_index } = state {
            *def_index = (*def_index + 1) % self.player_defs.len();
            self.dirty = true;
        }
    }

    pub fn cycle_prev(&mut self, slot: usize) {
        if self.player_defs.is_empty() {
            return;
        }
        let Some(state) = self.slots.get_mut(slot) else {
            return;
        };
        if let SlotState::Selecting { def_index } = state {
            let len = self.player_defs.len();
            *def_index = (*def_index + len - 1) % len;
            self.dirty = true;
        }
    }

    pub fn confirmed_paths(&self) -> Vec<String> {
        self.slots
            .iter()
            .filter_map(|s| {
                if let SlotState::Confirmed { def_path } = s {
                    Some(def_path.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    /// Which device drives each confirmed slot, in the same order as `confirmed_paths`.
    pub fn confirmed_devices(&self) -> Vec<InputDevice> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s, SlotState::Confirmed { .. }))
            .filter_map(|(slot, _)| self.devices.get(slot).copied())
            .collect()
    }

    /// The def a slot shows, and whether it is settled.
    pub fn shown(&self, slot: usize) -> Option<(&str, bool)> {
        match self.slots.get(slot)? {
            SlotState::Empty => None,
            SlotState::Selecting { def_index } => {
                Some((self.player_defs.get(*def_index)?.as_str(), false))
            }
            SlotState::Confirmed { def_path } => Some((def_path.as_str(), true)),
        }
    }

    pub fn display_name(&self, slot: usize) -> String {
        let Some(state) = self.slots.get(slot) else {
            return String::new();
        };
        match state {
            SlotState::Empty if !self.devices.contains(&InputDevice::Keyboard) => {
                format!("Player {}\n\nEnter / A to join", slot + 1)
            }
            SlotState::Empty => format!("Player {}\n\nCross / A to join", slot + 1),
            SlotState::Selecting { .. } => format!("Player {}   <  pick  >", slot + 1),
            SlotState::Confirmed { .. } => format!("Player {}   READY", slot + 1),
        }
    }
}

pub fn def_stem(path: &str) -> &str {
    std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
}

/// Returns paths of all defs in assets/defs/ whose ModelType is Player.
pub(crate) fn scan_player_defs() -> Vec<String> {
    let dir = std::path::Path::new("assets/defs");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut paths: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()?.to_str()? != "ron" {
                return None;
            }
            let text = std::fs::read_to_string(&p).ok()?;
            let def: AssetDefinition = ron::from_str(&text).ok()?;
            let offered = !NOT_OFFERED.contains(&p.file_stem()?.to_str()?);
            if offered && matches!(def.model_type, ModelType::Player(_)) {
                Some(p.to_string_lossy().replace('\\', "/"))
            } else {
                None
            }
        })
        .collect();
    paths.sort();
    paths
}

/// Persisted roster written by PlayerSetupState once confirmed, read by spawn_players.
#[derive(Resource, Default)]
pub struct PlayerRoster {
    /// def file paths for each active player slot, in order.
    pub def_paths: Vec<String>,
    /// Input device for each active player slot, parallel to `def_paths`.
    pub devices: Vec<InputDevice>,
    /// A def to spawn *instead of* reading `def_paths[slot]` from disk, parallel to
    /// `def_paths` (missing or `None` = read the file). The character editor puts its
    /// unsaved working copy here, so a respawn shows the edits rather than the file.
    pub def_overrides: Vec<Option<AssetDefinition>>,
}

#[cfg(test)]
mod tests {
    use super::{InputDevice, PlayerSetupState, SlotState};

    fn state_with(slots: [SlotState; 4]) -> PlayerSetupState {
        PlayerSetupState {
            devices: vec![],
            slots,
            player_defs: vec!["a.ron".into()],
            pick: super::LevelPick::default(),
            row: super::SetupRow::default(),
            dirty: false,
        }
    }

    #[test]
    fn every_keyboard_position_and_all_pad_rosters_work() {
        for count in 1..=4 {
            for keyboard in 0..=count {
                let mut state = state_with(std::array::from_fn(|_| SlotState::Empty));
                let mut expected = Vec::new();
                for slot in 0..count {
                    let device = if slot == keyboard {
                        InputDevice::Keyboard
                    } else {
                        InputDevice::Gamepad(3 - slot)
                    };
                    expected.push(device);
                    assert!(!state.advance(device));
                    assert_eq!(state.slot_for(device), Some(slot));
                    assert!(!state.advance(device));
                    assert!(state.advance(device));
                }
                assert_eq!(state.confirmed_devices(), expected);
                assert_eq!(state.confirmed_paths().len(), count);
            }
        }
    }

    #[test]
    fn devices_line_up_with_paths_when_a_slot_is_skipped() {
        // Keyboard sat this one out: the pad that joined on slot 2 is still gamepad #1.
        let confirmed = |p: &str| SlotState::Confirmed { def_path: p.into() };
        let mut state = state_with([
            SlotState::Empty,
            SlotState::Empty,
            confirmed("bob.ron"),
            confirmed("eve.ron"),
        ]);
        state.devices = vec![
            InputDevice::Keyboard,
            InputDevice::Gamepad(0),
            InputDevice::Gamepad(1),
            InputDevice::Gamepad(2),
        ];
        assert_eq!(state.confirmed_paths(), vec!["bob.ron", "eve.ron"]);
        assert_eq!(
            state.confirmed_devices(),
            vec![InputDevice::Gamepad(1), InputDevice::Gamepad(2)]
        );
    }

    #[test]
    fn the_editors_test_model_is_not_offered() {
        let defs = super::scan_player_defs();
        assert!(!defs.is_empty());
        assert!(defs.iter().all(|p| !p.ends_with("/amy.ron")), "{defs:?}");
    }

    #[test]
    fn picking_a_campaign_starts_at_its_first_level_and_levels_wrap() {
        use super::LevelPick;
        let titles = |name: &str| match name {
            "a" => vec!["One".to_string(), "Two".into(), "Three".into()],
            _ => vec!["Only".to_string()],
        };
        let mut pick = LevelPick::new(vec!["a".into(), "b".into()], "a", 2, titles("a"));
        assert_eq!(pick.level_line(), "3: Three  (of 3)");
        pick.cycle_level(1);
        assert_eq!(pick.level, 0, "wraps");
        pick.cycle_campaign(1, titles);
        assert_eq!((pick.campaign_name(), pick.level), ("b", 0));
        pick.cycle_campaign(1, titles);
        assert_eq!(pick.campaign_line(), "a  (1 of 2)");
        let missing = LevelPick::new(vec!["a".into()], "gone", 9, titles("a"));
        assert_eq!((missing.campaign, missing.level), (0, 2));
    }
}
