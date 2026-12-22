use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Scope {
    User,
    Machine,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::User => "user",
            Scope::Machine => "machine",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub version: String,
    pub scope: Scope,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Install,
    Update,
    Portable,
    Remove { data: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub task: Task,
    pub scope: Scope,
    pub dir: PathBuf,
    pub desktop: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Report {
    Progress(f32),
    Done,
    Failed(String),
    Declined,
}

pub fn folder_for(picked: PathBuf) -> PathBuf {
    let named = picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("rhylo"));
    if named { picked } else { picked.join("Rhylo") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_folders_get_their_own_subfolder() {
        assert_eq!(folder_for("/apps".into()), PathBuf::from("/apps/Rhylo"));
        assert_eq!(folder_for("/apps/rhylo".into()), PathBuf::from("/apps/rhylo"));
        assert_eq!(folder_for("/".into()), PathBuf::from("/Rhylo"));
    }
}
