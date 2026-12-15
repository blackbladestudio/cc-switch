use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const SKILL: &[u8] = include_bytes!("../skills/image2/SKILL.md");
const META: &[u8] = include_bytes!("../skills/image2/agents/openai.yaml");
const OWNER: &[u8] = b"blackblade/cc-switch/image2\n";

/// Only manage this bundle, never overwrite a third-party skill with the same name.
#[allow(dead_code)]
pub fn install(home: &Path, exe: &[u8]) -> io::Result<PathBuf> {
    install_at(home.join(".agents/skills/image2"), exe)
}

pub fn owned(root: &Path) -> bool {
    let marker = root.join(".cc-switch");
    !root.is_symlink() && !marker.is_symlink() && fs::read(marker).ok().as_deref() == Some(OWNER)
}

pub fn install_at(root: PathBuf, exe: &[u8]) -> io::Result<PathBuf> {
    let marker = root.join(".cc-switch");
    if root.try_exists()? {
        if !owned(&root) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "已存在其他 image2 Skill，保留原目录",
            ));
        }
    } else {
        fs::create_dir_all(root.parent().unwrap())?;
        fs::create_dir(&root)?;
        fs::File::create_new(&marker)?.write_all(OWNER)?;
    }
    for (rel, bytes) in [
        ("scripts/image2.exe", exe),
        ("agents/openai.yaml", META),
        ("SKILL.md", SKILL),
    ] {
        let dest = root.join(rel);
        let parent = dest.parent().unwrap();
        fs::create_dir_all(parent)?;
        if parent.symlink_metadata()?.file_type().is_symlink() || dest.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "安装目录中存在符号链接",
            ));
        }
        if fs::read(&dest).ok().as_deref() == Some(bytes) {
            continue;
        }
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.persist(dest).map_err(|err| err.error)?;
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_update_and_collision() {
        let dir = tempfile::tempdir().unwrap();
        let root = install(dir.path(), b"old").unwrap();
        install(dir.path(), b"new").unwrap();
        assert_eq!(fs::read(root.join("scripts/image2.exe")).unwrap(), b"new");
        assert_eq!(fs::read(root.join("SKILL.md")).unwrap(), SKILL);
        fs::remove_file(root.join(".cc-switch")).unwrap();
        assert!(install(dir.path(), b"other").is_err());
        assert_eq!(fs::read(root.join("scripts/image2.exe")).unwrap(), b"new");
    }
}
