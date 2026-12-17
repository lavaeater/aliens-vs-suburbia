//! A level's words, as the campaign editor edits them: the intro crawl
//! (`<level>_crawl_intro.ron`, a `CrawlSpec`) and the objective line on the HUD (the
//! `ObjectiveText` fact its story file sets, `("ObjectiveText", Text("..."))`).
//!
//! It also holds the level's stories as data ([`StoryList`], edited in `story_edit.rs`).
//!
//! The crawl file is written whole. The story file only when its stories were edited:
//! when only the objective changed, its string is swapped in place, so the rest of the
//! story keeps its layout and comments. An edited story list rewrites the file (keeping
//! the comment lines at its top); [`IntroDoc::comments_inside`] warns that others go.

use std::path::{Path, PathBuf};

use lava_ui_builder::crawl::CrawlSpec;

use super::story_edit::StoryList;
use crate::assets::paths::disk_path;

const OBJECTIVE: &str = "(\"ObjectiveText\", Text(";

/// A level's intro crawl and objective, with what their files hold.
#[derive(Debug, Clone, PartialEq)]
pub struct IntroDoc {
    pub crawl_path: PathBuf,
    pub crawl: Option<CrawlSpec>,
    crawl_saved: Option<CrawlSpec>,
    pub story_path: PathBuf,
    pub objective: Option<String>,
    objective_saved: Option<String>,
    /// The stories, if the file parses.
    pub stories: Option<StoryList>,
    stories_saved: Option<StoryList>,
    /// The comment lines at the top of the story file, kept when it is rewritten.
    header: String,
    /// The story file has comments below its top, which rewriting it drops.
    pub comments_inside: bool,
}

/// The words, without where they come from: what undo keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct IntroWords {
    pub crawl: Option<CrawlSpec>,
    pub objective: Option<String>,
    pub stories: Option<StoryList>,
}

/// A story file's comment lines at the top, and whether there are comments further down.
pub fn split_comments(story: &str) -> (String, bool) {
    let mut header = String::new();
    let mut lines = story.lines().peekable();
    while let Some(line) = lines.next_if(|l| l.trim_start().starts_with("//")) {
        header.push_str(line);
        header.push('\n');
    }
    let inside = lines.any(|l| {
        let t = l.trim_start();
        t.starts_with("//") || t.contains(" //") || t.contains("/*")
    });
    (header, inside)
}

/// The objective in a story file's text: the first `ObjectiveText` string.
pub fn objective_in(story: &str) -> Option<String> {
    let start = story.find(OBJECTIVE)? + OBJECTIVE.len();
    let rest = story.get(start..)?;
    let end = string_end(rest)?;
    ron::from_str::<String>(rest.get(..end)?).ok()
}

/// The byte length of the RON string literal `text` starts with (quotes included).
fn string_end(text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    if chars.next()?.1 != '"' {
        return None;
    }
    let mut escaped = false;
    for (i, c) in chars {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some(i + 1),
            _ => escaped = false,
        }
    }
    None
}

/// `story` with its first objective string replaced by `objective`. `None` when the story
/// sets no objective.
pub fn with_objective(story: &str, objective: &str) -> Option<String> {
    let start = story.find(OBJECTIVE)? + OBJECTIVE.len();
    let end = start + string_end(story.get(start..)?)?;
    let literal = ron::to_string(&objective.to_string()).ok()?;
    Some(format!(
        "{}{literal}{}",
        story.get(..start)?,
        story.get(end..)?
    ))
}

/// A crawl as a file: a header, then the spec.
pub fn crawl_file(stem: &str, crawl: &CrawlSpec) -> Result<String, String> {
    let body = ron::ser::to_string_pretty(crawl, ron::ser::PrettyConfig::new())
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "// {stem}'s intro crawl, written by the campaign editor. Fields: see\n\
         // assets/campaigns/main/level_01/level_01_crawl_intro.ron. Latin letters (å ä ö) are fine; no emoji.\n{body}\n"
    ))
}

impl IntroDoc {
    /// The intro of the level whose map is `map_path` and whose story is `stories`
    /// (content paths). `None` without a story.
    pub fn load(map_path: &str, stories: &str) -> Option<Self> {
        if stories.is_empty() {
            return None;
        }
        let map = disk_path(map_path);
        let stem = map.file_stem()?.to_string_lossy().into_owned();
        let crawl_path = map.parent()?.join(format!("{stem}_crawl_intro.ron"));
        let crawl = std::fs::read_to_string(&crawl_path)
            .ok()
            .and_then(|t| ron::from_str::<CrawlSpec>(&t).ok());
        let story_path = disk_path(stories);
        let text = std::fs::read_to_string(&story_path).unwrap_or_default();
        let objective = objective_in(&text);
        let stories = turbofacts::persistence::stories_from_ron(&text)
            .ok()
            .map(StoryList);
        let (header, comments_inside) = split_comments(&text);
        Some(Self {
            crawl_path,
            crawl_saved: crawl.clone(),
            crawl,
            story_path,
            objective_saved: objective.clone(),
            objective,
            stories_saved: stories.clone(),
            stories,
            header,
            comments_inside,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.crawl != self.crawl_saved
            || self.objective != self.objective_saved
            || self.stories != self.stories_saved
    }

    pub fn words(&self) -> IntroWords {
        IntroWords {
            crawl: self.crawl.clone(),
            objective: self.objective.clone(),
            stories: self.stories.clone(),
        }
    }

    pub fn set_words(&mut self, words: IntroWords) {
        self.crawl = words.crawl;
        self.objective = words.objective;
        self.stories = words.stories;
    }

    /// The objective line, kept in step with the stories that start with it.
    pub fn set_objective(&mut self, objective: String) {
        if let Some(stories) = self.stories.as_mut() {
            stories.set_objective(&objective);
        }
        self.objective = Some(objective);
    }

    /// Edit the stories; the objective follows them.
    pub fn edit_stories(&mut self, edit: impl FnOnce(&mut StoryList)) {
        if let Some(stories) = self.stories.as_mut() {
            edit(stories);
            self.objective = stories.objective();
        }
    }

    /// Whether the stories changed in more than their starting objective (which a swap
    /// in the file's text can write).
    fn stories_rewritten(&self) -> bool {
        let (Some(now), Some(saved)) = (&self.stories, &self.stories_saved) else {
            return false;
        };
        let mut only_objective = saved.clone();
        if let Some(objective) = &self.objective {
            only_objective.set_objective(objective);
        }
        &only_objective != now
    }

    /// Write what changed. How many files were written.
    pub fn save(&mut self) -> Result<usize, String> {
        let mut written = 0;
        if self.crawl != self.crawl_saved
            && let Some(crawl) = &self.crawl
        {
            let stem = self
                .crawl_path
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            write(&self.crawl_path, &crawl_file(&stem, crawl)?)?;
            self.crawl_saved = self.crawl.clone();
            written += 1;
        }
        if self.stories_rewritten()
            && let Some(stories) = &self.stories
        {
            let body = turbofacts::persistence::stories_to_ron(&stories.0)
                .map_err(|e| e.to_string())?;
            write(&self.story_path, &format!("{}{body}\n", self.header))?;
            self.stories_saved = self.stories.clone();
            self.objective_saved = self.objective.clone();
            self.comments_inside = false;
            written += 1;
        } else if self.objective != self.objective_saved
            && let Some(objective) = &self.objective
        {
            let story = std::fs::read_to_string(&self.story_path)
                .map_err(|e| format!("{}: {e}", self.story_path.display()))?;
            let text = with_objective(&story, objective)
                .ok_or_else(|| format!("{} sets no ObjectiveText", self.story_path.display()))?;
            write(&self.story_path, &text)?;
            self.objective_saved = self.objective.clone();
            self.stories_saved = self.stories.clone();
            written += 1;
        }
        Ok(written)
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORY: &str = r#"// a comment that has to survive
[
    (
        name: "x intro",
        repeat: false,
        init_facts: [
            ("ObjectiveText", Text("Hold the \"hill\"")),
        ],
        rules: [
            (name: "started", criteria: [BoolIs(key: "LevelStarted", expected: true)]),
        ],
        consequences: [Emit(effect: "crawl:x_crawl_intro")],
    ),
]
"#;

    #[test]
    fn the_objective_is_read_and_swapped_in_place() {
        assert_eq!(objective_in(STORY).as_deref(), Some("Hold the \"hill\""));
        let new = with_objective(STORY, "Keep them out").unwrap();
        assert_eq!(objective_in(&new).as_deref(), Some("Keep them out"));
        assert!(new.starts_with("// a comment that has to survive"));
        assert_eq!(new.lines().count(), STORY.lines().count());
        assert!(turbofacts::persistence::stories_from_ron::<crate::facts::StoryAction>(&new).is_ok());
        assert!(objective_in("[]").is_none());
        assert!(with_objective("[]", "x").is_none());
    }

    #[test]
    fn the_header_is_kept_and_comments_further_down_are_noticed() {
        let (header, inside) = split_comments(STORY);
        assert_eq!(header, "// a comment that has to survive\n");
        assert!(!inside);
        let (_, inside) = split_comments("// top\n[\n    // a note\n]\n");
        assert!(inside);
    }

    #[test]
    fn an_objective_edit_alone_is_a_swap_a_story_edit_a_rewrite() {
        let dir = std::env::temp_dir().join(format!("intro-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x_story.ron");
        let with_note = STORY.replace("        repeat: false,", "        // keep me\n        repeat: false,");
        std::fs::write(&path, &with_note).unwrap();
        let stories = turbofacts::persistence::stories_from_ron(&with_note).ok().map(StoryList);
        let (header, comments_inside) = split_comments(&with_note);
        let mut intro = IntroDoc {
            crawl_path: dir.join("x_crawl_intro.ron"),
            crawl: None,
            crawl_saved: None,
            story_path: path.clone(),
            objective: objective_in(&with_note),
            objective_saved: objective_in(&with_note),
            stories_saved: stories.clone(),
            stories,
            header,
            comments_inside,
        };
        assert!(intro.comments_inside);
        intro.set_objective("Hold".into());
        assert!(intro.is_dirty());
        intro.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("// keep me") && text.contains("Text(\"Hold\")"), "{text}");
        assert!(!intro.is_dirty());

        intro.edit_stories(|list| list.0.push(super::super::story_edit::new_story("More")));
        intro.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("// a comment that has to survive\n"), "{text}");
        assert!(!text.contains("// keep me"));
        let back = turbofacts::persistence::stories_from_ron::<crate::facts::StoryAction>(&text).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(objective_in(&text).as_deref(), Some("Hold"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_crawl_file_reads_back() {
        let crawl = CrawlSpec {
            title: "THE MALL".into(),
            lines: vec!["one".into(), String::new(), "two".into()],
            ..CrawlSpec::default()
        };
        let text = crawl_file("gis_09_crawl_intro", &crawl).unwrap();
        assert_eq!(ron::from_str::<CrawlSpec>(&text).unwrap(), crawl);
    }

    #[test]
    fn the_shipped_gis_intros_load() {
        let intro = IntroDoc::load(
            "campaigns/gis/gis_02/gis_02.map",
            "campaigns/gis/gis_02/gis_02_story.ron",
        )
        .unwrap();
        assert!(intro.crawl.as_ref().is_some_and(|c| !c.lines.is_empty()));
        assert!(intro.objective.is_some());
        assert!(!intro.is_dirty());
    }
}
